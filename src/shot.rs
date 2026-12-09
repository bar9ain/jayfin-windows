//! Công cụ chụp màn hình khi phát triển (giống các biến `JAYFIN_*` debug của app iOS):
//!   JAYFIN_SCREENSHOT=out.png  chụp cửa sổ sau `JAYFIN_SCREENSHOT_DELAY` giây (mặc định 8) rồi thoát.
//!   JAYFIN_OPEN=detail | series | library | search:<từ> | sources | play   mở thẳng một màn hình sau khi Home tải xong.
//!   JAYFIN_WINDOW=1280x1400  kích thước cửa sổ khi mở.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

pub struct Shot {
    path: PathBuf,
    at: Instant,
    requested: bool,
}

impl Shot {
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("JAYFIN_SCREENSHOT")?.into();
        let delay = std::env::var("JAYFIN_SCREENSHOT_DELAY")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8.0);
        Some(Self {
            path,
            at: Instant::now() + Duration::from_secs_f64(delay),
            requested: false,
        })
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        if !self.requested && Instant::now() >= self.at {
            self.requested = true;
            let path = self.path.clone();
            let c = ctx.clone();
            ctx.request_screenshot(move |img: Arc<egui::ColorImage>| {
                let [w, h] = img.size;
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    let _ = buf.save(&path);
                }
                c.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

/// Đang chạy chế độ chụp màn hình (player giữ control luôn hiện).
pub fn active() -> bool {
    std::env::var_os("JAYFIN_SCREENSHOT").is_some()
}

pub fn open_target() -> Option<String> {
    std::env::var("JAYFIN_OPEN").ok()
}

/// `JAYFIN_SCROLL=<px>`: cuộn Home xuống trước khi chụp.
pub fn scroll_offset() -> Option<f32> {
    std::env::var("JAYFIN_SCROLL").ok()?.parse().ok()
}

pub fn window_size() -> Option<[f32; 2]> {
    let v = std::env::var("JAYFIN_WINDOW").ok()?;
    let (w, h) = v.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}
