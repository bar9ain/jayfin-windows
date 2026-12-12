//! Link phát từ bên ngoài, theo pattern của `vcine/src/lib/iina.ts`:
//! `iina://open?url=<EDL hoặc video>&mpv_<option>=<giá trị>` (nhận thêm `jayfin://open?…` cùng dạng
//! và URL http(s) trần). `url` thường là `<origin>/api/iina?d=…`: playlist EDL của mpv gom
//! video + audio/phụ đề rời, mpv tự đọc.
//!
//! Trang web bất kỳ gọi được link này → chỉ nhận URL http(s) và vài option mpv vô hại.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;
use url::Url;

const PORT: u16 = 47_812;
const MAGIC: &str = "JAYFIN1 ";
/// Dòng lệnh Windows tối đa 32767 ký tự nên link không thể dài hơn.
const MAX_LEN: u64 = 64 * 1024;

/// Option `mpv_*` được nhận. Không mở rộng tuỳ tiện: mpv có option chạy script / ghi file.
const ALLOWED: [&str; 5] = ["vid", "aid", "sid", "alang", "slang"];

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: String,
    pub title: String,
    pub options: Vec<(String, String)>,
}

fn http_url(s: &str) -> Option<Url> {
    Url::parse(s)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

pub fn parse(text: &str) -> Option<Link> {
    let text = text.trim();
    let outer = Url::parse(text).ok()?;
    let mut title = None;
    let mut options = Vec::new();
    let target = match outer.scheme() {
        "iina" | "jayfin" if outer.host_str() == Some("open") => {
            let mut target = None;
            for (k, v) in outer.query_pairs() {
                if k == "url" {
                    target = http_url(&v);
                } else if k == "mpv_force-media-title" {
                    title = Some(v.into_owned()).filter(|t| !t.trim().is_empty());
                } else if let Some(name) = k.strip_prefix("mpv_")
                    && ALLOWED.contains(&name)
                {
                    options.push((name.to_string(), v.into_owned()));
                }
            }
            target?
        }
        _ => http_url(text)?,
    };
    Some(Link {
        title: title.unwrap_or_else(|| target.host_str().unwrap_or("Liên kết").to_string()),
        url: target.into(),
        options,
    })
}

/// Chuyển link sang bản đang chạy; `true` = bản kia đã nhận, bản này nên thoát.
pub fn forward_to_running(raw: &str) -> bool {
    let addr = ([127, 0, 0, 1], PORT).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reply = [0u8; 2];
    let ok = stream
        .write_all(format!("{MAGIC}{}\n", raw.trim()).as_bytes())
        .and_then(|_| stream.read_exact(&mut reply))
        .is_ok()
        && &reply == b"OK";
    if ok {
        focus_running();
    }
    ok
}

/// Nhận link từ các bản mở sau. Cổng đã có bản khác giữ thì thôi.
pub fn listen(tx: Sender<Link>, ctx: egui::Context) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", PORT)) else {
        return;
    };
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let read = BufReader::new((&stream).take(MAX_LEN)).read_line(&mut line);
            let Some(link) = read
                .ok()
                .and_then(|_| parse(line.strip_prefix(MAGIC)?))
            else {
                continue;
            };
            let _ = stream.write_all(b"OK");
            if tx.send(link).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
}

/// Đưa cửa sổ đang chạy lên trước. Làm ở bản vừa được trình duyệt mở vì Windows chỉ cho
/// tiến trình đang có quyền foreground làm việc này.
#[cfg(windows)]
fn focus_running() {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    }
    const SW_RESTORE: i32 = 9;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // "Window Class" là class của winit: tránh trúng cửa sổ Explorer mở thư mục "Jayfin".
    let (class, title) = (wide("Window Class"), wide("Jayfin"));
    // SAFETY: chuỗi UTF-16 kết thúc NUL, sống tới hết lời gọi; hwnd null được kiểm tra.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(not(windows))]
fn focus_running() {}

/// Đăng ký `jayfin://` và `iina://` trong HKCU (không cần admin) trỏ tới exe hiện tại.
/// Làm khi mở app vì bản tự cập nhật không chạy lại trình cài. `iina://` đã thuộc app khác thì để yên.
#[cfg(windows)]
pub fn register_schemes() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    std::thread::spawn(move || {
        let reg = |args: &[&str]| {
            std::process::Command::new("reg")
                .args(args)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
        };
        let command = format!("\"{}\" \"%1\"", exe.display());
        for scheme in ["jayfin", "iina"] {
            let base = format!(r"HKCU\Software\Classes\{scheme}");
            let open = format!(r"{base}\shell\open\command");
            if let Ok(out) = reg(&["query", &open, "/ve"])
                && out.status.success()
            {
                let cur = String::from_utf8_lossy(&out.stdout).to_lowercase();
                let ours = cur.contains("jayfin-windows.exe");
                if cur.contains(&command.to_lowercase()) || (scheme == "iina" && !ours) {
                    continue;
                }
            }
            let _ = reg(&["add", &base, "/ve", "/d", "URL:Jayfin", "/f"]);
            let _ = reg(&["add", &base, "/v", "URL Protocol", "/d", "", "/f"]);
            let _ = reg(&["add", &open, "/ve", "/d", &command, "/f"]);
        }
    });
}

#[cfg(not(windows))]
pub fn register_schemes() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Đúng dạng `buildIinaUrl` sinh ra.
    #[test]
    fn iina_link() {
        let l = parse(
            "iina://open?url=https%3A%2F%2Fv.example%2Fapi%2Fiina%3Fd%3DeyJ2-_x\
             &mpv_force-media-title=C%C3%A1%20Voi%20%2B%20(2026)&mpv_vid=1&mpv_aid=auto\
             &mpv_sid=auto&mpv_alang=&mpv_slang=vi%2Cvie",
        )
        .unwrap();
        assert_eq!(l.url, "https://v.example/api/iina?d=eyJ2-_x");
        assert_eq!(l.title, "Cá Voi + (2026)");
        let opt = |k: &str| l.options.iter().find(|o| o.0 == k).map(|o| o.1.as_str());
        assert_eq!(opt("slang"), Some("vi,vie"));
        assert_eq!(opt("alang"), Some(""));
        assert_eq!(opt("vid"), Some("1"));
    }

    #[test]
    fn rejects_unsafe() {
        assert_eq!(parse("iina://open?url=file%3A%2F%2F%2FC%3A%2Fx.mkv"), None);
        assert_eq!(parse(r"iina://open?url=C%3A%5Cx.mkv"), None);
        assert_eq!(parse("iina://open?mpv_vid=1"), None);
        assert_eq!(parse("cá voi"), None);
        let l = parse("jayfin://open?url=https%3A%2F%2Fa.b%2Fx&mpv_scripts=x.lua&mpv_log-file=y");
        assert!(l.unwrap().options.is_empty());
    }
}
