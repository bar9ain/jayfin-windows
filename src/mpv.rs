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
pub const EVENT_LOG_MESSAGE: c_int = 2;
/// `mpv_end_file_reason`: lỗi (không mở / không giải mã được).
pub const END_FILE_ERROR: c_int = 4;

#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct RawLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
}

/// Sự kiện đã đọc xong dữ liệu cần dùng.
pub enum Event {
    None,
    Other(c_int),
    /// `reason`, thông báo lỗi (khi reason = ERROR).
    EndFile(c_int, Option<String>),
    Log(String),
}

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
    request_log_messages: unsafe extern "C" fn(Handle, *const c_char) -> c_int,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    set_property_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    render_create: unsafe extern "C" fn(*mut *mut c_void, Handle, *mut RenderParam) -> c_int,
    render_render: unsafe extern "C" fn(*mut c_void, *mut RenderParam) -> c_int,
    render_update: unsafe extern "C" fn(*mut c_void) -> u64,
    render_set_update_callback:
        unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render_free: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct OpenGlInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

const RENDER_PARAM_INVALID: c_int = 0;
const RENDER_PARAM_API_TYPE: c_int = 1;
const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_PARAM_OPENGL_FBO: c_int = 3;
const RENDER_PARAM_FLIP_Y: c_int = 4;
const RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;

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
                request_log_messages: sym!("mpv_request_log_messages"),
                error_string: sym!("mpv_error_string"),
                set_property_string: sym!("mpv_set_property_string"),
                render_create: sym!("mpv_render_context_create"),
                render_render: sym!("mpv_render_context_render"),
                render_update: sym!("mpv_render_context_update"),
                render_set_update_callback: sym!("mpv_render_context_set_update_callback"),
                render_free: sym!("mpv_render_context_free"),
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

    pub fn get_flag(&self, name: &str) -> bool {
        self.get_property(name).as_deref() == Some("yes")
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<(), String> {
        // SAFETY: hai chuỗi C sống tới hết lời gọi.
        self.check(unsafe {
            (self.api.set_property_string)(self.handle, cstr(name).as_ptr(), cstr(value).as_ptr())
        })
    }

    /// Như `wait_event` nhưng đọc kèm dữ liệu END_FILE / LOG_MESSAGE.
    pub fn next_event(&self, timeout: f64) -> Event {
        // SAFETY: con trỏ event và data thuộc về mpv, hợp lệ tới lần wait_event kế tiếp.
        unsafe {
            let ev = &*(self.api.wait_event)(self.handle, timeout);
            match ev.event_id {
                0 => Event::None,
                EVENT_END_FILE if !ev.data.is_null() => {
                    let d = &*(ev.data as *const RawEndFile);
                    let err = (d.reason == END_FILE_ERROR).then(|| {
                        CStr::from_ptr((self.api.error_string)(d.error)).to_string_lossy().into_owned()
                    });
                    Event::EndFile(d.reason, err)
                }
                EVENT_LOG_MESSAGE if !ev.data.is_null() => {
                    let d = &*(ev.data as *const RawLogMessage);
                    let s = |p: *const c_char| {
                        if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
                    };
                    Event::Log(format!("[{}] {}", s(d.prefix), s(d.text).trim_end()))
                }
                id => Event::Other(id),
            }
        }
    }

    /// Nhận log từ mức `level` trở lên qua `next_event`.
    pub fn request_log_messages(&self, level: &str) {
        unsafe { (self.api.request_log_messages)(self.handle, cstr(level).as_ptr()) };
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

// ---------------------------------------------------------------- Render API (OpenGL)

/// `wglGetProcAddress`, rồi `GetProcAddress(opengl32)` cho hàm GL 1.1.
unsafe extern "C" fn gl_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    type WglGetProc = unsafe extern "system" fn(*const c_char) -> *mut c_void;
    static GL: OnceLock<Option<Library>> = OnceLock::new();
    let Some(lib) = GL.get_or_init(|| unsafe { Library::new("opengl32.dll").ok() }) else {
        return std::ptr::null_mut();
    };
    unsafe {
        if let Ok(wgl) = lib.get::<WglGetProc>(b"wglGetProcAddress\0") {
            let p = wgl(name);
            if !matches!(p as isize, -1 | 0 | 1 | 2 | 3) {
                return p;
            }
        }
        let bytes = CStr::from_ptr(name).to_bytes_with_nul();
        lib.get::<*mut c_void>(bytes)
            .map(|s| *s)
            .unwrap_or(std::ptr::null_mut())
    }
}

unsafe extern "C" fn on_render_update(ctx: *mut c_void) {
    // SAFETY: con trỏ tới egui::Context trong Box của RenderContext, sống tới khi render_free.
    unsafe { (*(ctx as *const eframe::egui::Context)).request_repaint() }
}

/// `mpv_render_context` OpenGL (cần `vo=libmpv`). Phải tạo, vẽ và huỷ trên thread GL
/// khi context của cửa sổ đang current (trong `App::ui` hoặc paint callback của egui_glow).
pub struct RenderContext {
    api: &'static Api,
    ctx: *mut c_void,
    repaint: *mut eframe::egui::Context,
    /// Giữ lõi mpv sống tới khi render context được huỷ.
    _mpv: std::sync::Arc<Mpv>,
}

// SAFETY: chỉ dùng trên thread UI; Send/Sync để nằm trong paint callback của egui.
unsafe impl Send for RenderContext {}
unsafe impl Sync for RenderContext {}

impl RenderContext {
    pub fn new(mpv: std::sync::Arc<Mpv>, repaint: eframe::egui::Context) -> Result<Self, String> {
        let api = mpv.api;
        let mut init = OpenGlInitParams {
            get_proc_address: gl_proc_address,
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut params = [
            RenderParam {
                kind: RENDER_PARAM_API_TYPE,
                data: c"opengl".as_ptr() as *mut c_void,
            },
            RenderParam {
                kind: RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init as *mut OpenGlInitParams).cast(),
            },
            RenderParam {
                kind: RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut ctx = std::ptr::null_mut();
        // SAFETY: params kết thúc bằng INVALID; context GL đang current.
        mpv.check(unsafe { (api.render_create)(&mut ctx, mpv.handle, params.as_mut_ptr()) })
            .map_err(|e| format!("Không khởi tạo được video OpenGL: {e}"))?;
        let repaint = Box::into_raw(Box::new(repaint));
        unsafe { (api.render_set_update_callback)(ctx, Some(on_render_update), repaint.cast()) };
        Ok(Self {
            api,
            ctx,
            repaint,
            _mpv: mpv,
        })
    }

    /// Vẽ khung hình hiện tại vào framebuffer `fbo` kích thước `w`×`h` px.
    pub fn render(&self, fbo: i32, w: i32, h: i32, flip_y: bool) {
        let mut target = OpenGlFbo {
            fbo,
            w,
            h,
            internal_format: 0,
        };
        let mut flip: c_int = flip_y as c_int;
        let mut block: c_int = 0;
        let mut params = [
            RenderParam {
                kind: RENDER_PARAM_OPENGL_FBO,
                data: (&mut target as *mut OpenGlFbo).cast(),
            },
            RenderParam {
                kind: RENDER_PARAM_FLIP_Y,
                data: (&mut flip as *mut c_int).cast(),
            },
            RenderParam {
                kind: RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block as *mut c_int).cast(),
            },
            RenderParam {
                kind: RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: gọi trên thread GL, params sống tới hết lời gọi.
        unsafe {
            (self.api.render_update)(self.ctx);
            (self.api.render_render)(self.ctx, params.as_mut_ptr());
        }
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: sau render_free mpv không gọi callback nữa → giải phóng Context an toàn.
        unsafe {
            (self.api.render_free)(self.ctx);
            drop(Box::from_raw(self.repaint));
        }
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
