//! Binding tối thiểu tới libmpv (C API), nạp động lúc chạy bằng `libloading`
//! nên build không cần import lib; chỉ cần `libmpv-2.dll` cạnh file exe
//! (hoặc trong thư mục `libmpv\`).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

use libloading::Library;

#[repr(C)]
pub struct RawEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;

type Handle = *mut c_void;

struct Api {
    _lib: Library,
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(Handle),
    set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut RawEvent,
    wakeup: unsafe extern "C" fn(Handle),
    free: unsafe extern "C" fn(*mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

// SAFETY: chỉ chứa con trỏ hàm của thư viện đã nạp, không có trạng thái.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        dirs.push(dir.join("libmpv"));
        // target\debug → thư mục project\libmpv khi chạy `cargo run`.
        if let Some(root) = dir.parent().and_then(|p| p.parent()) {
            dirs.push(root.join("libmpv"));
        }
        dirs.push(dir);
    }
    dirs.push(PathBuf::from("libmpv"));
    let mut out = Vec::new();
    for d in dirs {
        for name in ["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"] {
            out.push(d.join(name));
        }
    }
    out
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let path = candidates()
            .into_iter()
            .find(|p| p.exists())
            .ok_or("Không tìm thấy libmpv-2.dll. Chạy scripts\\fetch-libmpv.ps1 hoặc đặt DLL cạnh Jayfin.exe.")?;
        // SAFETY: nạp DLL libmpv và lấy các symbol có chữ ký khớp với mpv/client.h.
        unsafe {
            let lib = Library::new(&path).map_err(|e| format!("Không nạp được {}: {e}", path.display()))?;
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get(concat!($name, "\0").as_bytes()).map_err(|e| format!("libmpv thiếu {}: {e}", $name))?
                };
            }
            Ok(Api {
                create: sym!("mpv_create"),
                initialize: sym!("mpv_initialize"),
                terminate_destroy: sym!("mpv_terminate_destroy"),
                set_option_string: sym!("mpv_set_option_string"),
                get_property_string: sym!("mpv_get_property_string"),
                command: sym!("mpv_command"),
                wait_event: sym!("mpv_wait_event"),
                wakeup: sym!("mpv_wakeup"),
                free: sym!("mpv_free"),
                error_string: sym!("mpv_error_string"),
                _lib: lib,
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}

pub fn available() -> Result<(), String> {
    api().map(|_| ())
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("không còn NUL")
}

/// Một instance mpv. Huỷ khi drop.
pub struct Mpv {
    api: &'static Api,
    handle: Handle,
}

// SAFETY: client API của libmpv thread-safe.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    /// Tạo mpv, đặt option trước `mpv_initialize`.
    pub fn new(options: &[(&str, &str)]) -> Result<Self, String> {
        let api = api()?;
        // SAFETY: gọi C API theo đúng thứ tự create → set_option → initialize.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create thất bại".into());
        }
        let mpv = Self { api, handle };
        for (k, v) in options {
            mpv.check(unsafe {
                (api.set_option_string)(handle, cstr(k).as_ptr(), cstr(v).as_ptr())
            })
            .map_err(|e| format!("option {k}={v}: {e}"))?;
        }
        mpv.check(unsafe { (api.initialize)(handle) })?;
        Ok(mpv)
    }

    fn check(&self, code: c_int) -> Result<(), String> {
        if code >= 0 {
            return Ok(());
        }
        // SAFETY: mpv_error_string trả chuỗi tĩnh.
        let msg = unsafe { CStr::from_ptr((self.api.error_string)(code)) };
        Err(msg.to_string_lossy().into_owned())
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: mảng NULL-terminated, chuỗi sống tới hết lời gọi.
        self.check(unsafe { (self.api.command)(self.handle, ptrs.as_ptr()) })
    }

    pub fn get_property(&self, name: &str) -> Option<String> {
        // SAFETY: chuỗi trả về phải giải phóng bằng mpv_free.
        unsafe {
            let p = (self.api.get_property_string)(self.handle, cstr(name).as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p.cast());
            Some(s)
        }
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get_property(name)?.parse().ok()
    }

    /// Chờ sự kiện tiếp theo; trả `EVENT_NONE` khi hết timeout.
    pub fn wait_event(&self, timeout: f64) -> c_int {
        // SAFETY: con trỏ event thuộc về mpv, chỉ đọc event_id.
        unsafe { (*(self.api.wait_event)(self.handle, timeout)).event_id }
    }

    pub fn wakeup(&self) {
        unsafe { (self.api.wakeup)(self.handle) }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe { (self.api.terminate_destroy)(self.handle) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cần libmpv\libmpv-2.dll (scripts\fetch-libmpv.ps1).
    #[test]
    fn loads_libmpv() {
        let mpv = Mpv::new(&[("vo", "null"), ("ao", "null"), ("terminal", "no")]).expect("libmpv");
        let version = mpv.get_property("mpv-version").expect("mpv-version");
        assert!(version.starts_with("mpv"), "{version}");
        println!("{version}");
    }
}
