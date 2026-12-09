//! Bộ nạp ảnh HTTP có thu nhỏ.
//!
//! Một số máy chủ (proxy chuyển hướng sang ảnh gốc TMDB) bỏ qua `maxWidth`, trả về ảnh cỡ 10000 px —
//! vượt giới hạn texture GPU (8192) và tốn hàng trăm MB. Loader này giải mã ở thread nền rồi thu nhỏ theo
//! `maxWidth`/`maxHeight` trong URL, và không để cạnh nào vượt `MAX_SIDE`. Được thêm sau loader của
//! `egui_extras` nên được thử trước; SVG / định dạng lạ trả `NotSupported` để loader khác xử lý.

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, ColorImage,
    load::{BytesPoll, ImageLoadResult, ImageLoader, ImagePoll, LoadError, SizeHint},
};
use image::imageops::FilterType;

const MAX_SIDE: u32 = 4096;
const WORKERS: usize = 4;

enum Entry {
    Pending,
    Ready(Result<Arc<ColorImage>, String>),
}

type Cache = Arc<Mutex<HashMap<String, Entry>>>;

struct Job {
    uri: String,
    bytes: Arc<[u8]>,
    ctx: egui::Context,
}

pub struct SizedImageLoader {
    cache: Cache,
    jobs: Mutex<Sender<Job>>,
}

impl SizedImageLoader {
    pub const ID: &'static str = "jayfin::SizedImageLoader";

    pub fn install(ctx: &egui::Context) {
        ctx.add_image_loader(Arc::new(Self::new()));
    }

    fn new() -> Self {
        let cache: Cache = Arc::default();
        let (tx, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..WORKERS {
            let rx = rx.clone();
            let cache = cache.clone();
            std::thread::Builder::new()
                .name(format!("image-decode-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock().map(|r| r.recv()) {
                            Ok(Ok(job)) => job,
                            _ => return,
                        };
                        let result = decode(&job.uri, &job.bytes).map(Arc::new);                        if let Ok(mut c) = cache.lock() {
                            // Bị `forget` trong lúc giải mã → bỏ kết quả.
                            if c.contains_key(&job.uri) {
                                c.insert(job.uri, Entry::Ready(result));
                            }
                        }
                        job.ctx.request_repaint();
                    }
                })
                .expect("spawn image decoder");
        }
        Self {
            cache,
            jobs: Mutex::new(tx),
        }
    }
}

/// Giá trị số của tham số `key` trong query string.
fn query_u32(uri: &str, key: &str) -> Option<u32> {
    let query = uri.split_once('?')?.1;
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        k.eq_ignore_ascii_case(key).then(|| v.parse().ok()).flatten()
    })
}

/// Kích thước đích (giữ tỉ lệ) cho ảnh `w`×`h` với giới hạn trong URL.
fn target_size(uri: &str, w: u32, h: u32) -> (u32, u32) {
    let mut scale = 1.0f64;
    let mut limit = |max: u32, side: u32| {
        if max > 0 && side > max {
            scale = scale.min(max as f64 / side as f64);
        }
    };
    limit(query_u32(uri, "maxWidth").unwrap_or(0), w);
    limit(query_u32(uri, "maxHeight").unwrap_or(0), h);
    limit(MAX_SIDE, w);
    limit(MAX_SIDE, h);
    if scale >= 1.0 {
        return (w, h);
    }
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}

fn decode(uri: &str, bytes: &[u8]) -> Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let (w, h) = target_size(uri, img.width(), img.height());
    let img = if (w, h) != (img.width(), img.height()) {
        img.resize_exact(w, h, FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

fn is_raster(mime: Option<&str>, bytes: &[u8]) -> bool {
    if let Some(m) = mime {
        let m = m.to_ascii_lowercase();
        if m.contains("svg") || m.contains("gif") {
            return false;
        }
    }
    image::guess_format(bytes).is_ok_and(|f| f.reading_enabled() && f != image::ImageFormat::Gif)
}

impl ImageLoader for SizedImageLoader {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(&self, ctx: &egui::Context, uri: &str, _: SizeHint) -> ImageLoadResult {
        if !(uri.starts_with("http://") || uri.starts_with("https://")) {
            return Err(LoadError::NotSupported);
        }
        if let Some(entry) = self.cache.lock().ok().and_then(|c| match c.get(uri) {
            Some(Entry::Pending) => Some(Ok(ImagePoll::Pending { size: None })),
            Some(Entry::Ready(Ok(img))) => Some(Ok(ImagePoll::Ready { image: img.clone() })),
            Some(Entry::Ready(Err(e))) => Some(Err(LoadError::Loading(e.clone()))),
            None => None,
        }) {
            return entry;
        }
        match ctx.try_load_bytes(uri) {
            Ok(BytesPoll::Ready { bytes, mime, .. }) => {
                if !is_raster(mime.as_deref(), &bytes) {
                    return Err(LoadError::NotSupported);
                }
                let bytes: Arc<[u8]> = bytes.to_vec().into();
                if let Ok(mut c) = self.cache.lock() {
                    c.insert(uri.to_string(), Entry::Pending);
                }
                let job = Job {
                    uri: uri.to_string(),
                    bytes,
                    ctx: ctx.clone(),
                };
                if let Ok(tx) = self.jobs.lock() {
                    let _ = tx.send(job);
                }
                Ok(ImagePoll::Pending { size: None })
            }
            Ok(BytesPoll::Pending { size }) => Ok(ImagePoll::Pending { size }),
            Err(e) => Err(e),
        }
    }

    fn forget(&self, uri: &str) {
        if let Ok(mut c) = self.cache.lock() {
            c.remove(uri);
        }
    }

    fn forget_all(&self) {
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }

    fn byte_size(&self) -> usize {
        self.cache.lock().map_or(0, |c| {
            c.values()
                .map(|e| match e {
                    Entry::Ready(Ok(img)) => img.pixels.len() * 4,
                    _ => 0,
                })
                .sum()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let u = "https://x/Items/1/Images/Logo?api_key=a&maxWidth=400&quality=90";
        assert_eq!(target_size(u, 10000, 3056), (400, 122));
        assert_eq!(target_size(u, 300, 100), (300, 100));
        assert_eq!(target_size("https://x/a.png", 10000, 3056), (4096, 1252));
        assert_eq!(target_size("https://x/a?maxHeight=100", 400, 400), (100, 100));
    }
}
