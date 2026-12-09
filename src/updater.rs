//! Tự cập nhật từ GitHub Releases của repo `REPO` (public).
//!
//! - Kiểm tra: `GET /repos/{REPO}/releases/latest`, so `tag_name` (vX.Y.Z) với phiên bản đang chạy.
//! - Cài: tải asset `jayfin-windows.exe` về `<exe>.new` cạnh exe hiện tại, đổi tên exe đang chạy thành
//!   `<exe>.old` (Windows cho đổi tên file exe đang chạy, chỉ không cho ghi đè), đưa bản mới vào chỗ cũ,
//!   rồi chạy lại app. Lần khởi động sau xoá `<exe>.old`.
//! - `libmpv-2.dll` không đổi theo từng bản nên không tải lại.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eframe::egui::{self, Color32, Frame, Margin, RichText, Stroke, vec2};
use serde::Deserialize;

use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::widgets::{self, Btn};

pub const REPO: &str = "bar9ain/jayfin-windows";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const ASSET: &str = "jayfin-windows.exe";
const USER_AGENT: &str = concat!("Jayfin-Windows/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// "v1.2.3" / "1.2" → [1, 2, 3] / [1, 2, 0]. Bỏ hậu tố kiểu "-beta".
fn parse_version(s: &str) -> Option<[u64; 3]> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split(['-', '+']).next()?;
    let mut out = [0u64; 3];
    for (i, part) in s.split('.').enumerate() {
        if i >= 3 {
            break;
        }
        out[i] = part.parse().ok()?;
    }
    Some(out)
}

fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_version(remote), parse_version(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

/// `Ok(None)` = đang là bản mới nhất (hoặc repo chưa có release nào).
pub fn check() -> Result<Option<Release>, String> {
    // JAYFIN_UPDATE_URL: trỏ tới JSON dạng GitHub release để thử luồng cập nhật khi phát triển.
    let url = test_url()
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"));
    let mut res = agent()
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Không kiểm tra được bản cập nhật: {e}"))?;
    match res.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        403 | 429 => return Err("GitHub đang giới hạn lượt kiểm tra, thử lại sau.".into()),
        s => return Err(format!("Không kiểm tra được bản cập nhật (HTTP {s}).")),
    }
    let rel: GhRelease = res
        .body_mut()
        .read_json()
        .map_err(|e| format!("Phản hồi cập nhật không hợp lệ: {e}"))?;
    if rel.draft || rel.prerelease || !is_newer(&rel.tag_name, CURRENT) {
        return Ok(None);
    }
    let Some(asset) = rel
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(ASSET))
    else {
        return Ok(None);
    };
    Ok(Some(Release {
        version: rel.tag_name.trim_start_matches(['v', 'V']).to_string(),
        notes: rel.body.unwrap_or_default().trim().to_string(),
        url: asset.browser_download_url,
        size: asset.size,
    }))
}

pub fn test_url() -> Option<String> {
    std::env::var("JAYFIN_UPDATE_URL").ok().filter(|s| !s.is_empty())
}

fn sibling(exe: &Path, ext: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

/// Tải bản mới và thay exe. `progress` = số byte đã tải.
pub fn install(rel: &Release, progress: &AtomicU64) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Không xác định được file exe: {e}"))?;
    let new = sibling(&exe, ".new");
    let old = sibling(&exe, ".old");

    let res = agent()
        .get(&rel.url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| format!("Không tải được bản cập nhật: {e}"))?;
    if res.status() != 200 {
        return Err(format!("Không tải được bản cập nhật (HTTP {}).", res.status()));
    }
    let mut file = std::fs::File::create(&new).map_err(|e| {
        format!(
            "Không ghi được vào thư mục của app ({}): {e}. Hãy chép app ra thư mục có quyền ghi.",
            exe.parent().map(|p| p.display().to_string()).unwrap_or_default()
        )
    })?;
    let mut reader = res.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let result = (|| -> Result<(), String> {
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Tải bị gián đoạn: {e}"))?;
            if n == 0 {
                break;
            }
            if total == 0 && !buf.starts_with(b"MZ") {
                return Err("File tải về không phải chương trình Windows.".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Không ghi được file: {e}"))?;
            total += n as u64;
            progress.store(total, Ordering::Relaxed);
        }
        file.flush().map_err(|e| format!("Không ghi được file: {e}"))?;
        if rel.size > 0 && total != rel.size {
            return Err(format!("Tải chưa đủ ({total}/{} byte).", rel.size));
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }

    // Đổi chỗ: exe → .old, .new → exe. Lỗi giữa chừng thì trả lại như cũ.
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Không thay được file exe: {e}")
    })?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("Không thay được file exe: {e}"));
    }
    Ok(())
}

/// Chạy lại exe (đã là bản mới).
pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(&exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Không khởi động lại được: {e}"))
}

/// Xoá `<exe>.old` còn sót từ lần cập nhật trước (thử vài lần vì tiến trình cũ có thể chưa thoát hẳn).
pub fn cleanup_old() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old = sibling(&exe, ".old");
    let new = sibling(&exe, ".new");
    let _ = std::fs::remove_file(new);
    if !old.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..20 {
            if std::fs::remove_file(&old).is_ok() || !old.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

// ───────────────────────────── Trạng thái + UI ─────────────────────────────

enum State {
    Idle,
    Checking { manual: bool },
    Available(Release),
    Downloading { rel: Release, progress: Arc<AtomicU64> },
    Failed { rel: Release, err: String },
}

pub struct Updater {
    state: State,
    check_task: Option<Task<Option<Release>>>,
    install_task: Option<Task<()>>,
    dialog: bool,
    /// Người dùng chọn "Để sau" cho bản này → ẩn hộp thoại tự bật, vẫn giữ nút trên thanh trên.
    dismissed: bool,
}

pub enum Event {
    None,
    /// Thông báo ngắn (kết quả kiểm tra thủ công, lỗi).
    Toast(String),
    /// Đã thay exe → đóng app để bản mới chạy.
    Restart,
}

impl Updater {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            check_task: None,
            install_task: None,
            dialog: false,
            dismissed: false,
        }
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        if matches!(self.state, State::Checking { .. } | State::Downloading { .. }) {
            return;
        }
        if manual {
            if let State::Available(_) | State::Failed { .. } = self.state {
                self.dialog = true;
                return;
            }
        }
        self.state = State::Checking { manual };
        self.check_task = Some(Task::spawn(ctx, check));
    }

    pub fn is_checking(&self) -> bool {
        matches!(self.state, State::Checking { .. })
    }

    /// Phiên bản mới đang chờ (cho nút trên thanh trên).
    pub fn available(&self) -> Option<&str> {
        match &self.state {
            State::Available(r) | State::Failed { rel: r, .. } | State::Downloading { rel: r, .. } => {
                Some(&r.version)
            }
            _ => None,
        }
    }

    pub fn open_dialog(&mut self) {
        self.dialog = true;
    }

    pub fn poll(&mut self) -> Event {
        if let Some(r) = task::take(&mut self.check_task) {
            let manual = matches!(self.state, State::Checking { manual: true });
            match r {
                Ok(Some(rel)) => {
                    self.state = State::Available(rel);
                    self.dialog = manual || !self.dismissed;
                }
                Ok(None) => {
                    self.state = State::Idle;
                    if manual {
                        return Event::Toast(format!("Bạn đang dùng bản mới nhất (v{CURRENT})."));
                    }
                }
                Err(e) => {
                    self.state = State::Idle;
                    if manual {
                        return Event::Toast(e);
                    }
                }
            }
        }
        if let Some(r) = task::take(&mut self.install_task) {
            let rel = match std::mem::replace(&mut self.state, State::Idle) {
                State::Downloading { rel, .. } => rel,
                other => {
                    self.state = other;
                    return Event::None;
                }
            };
            match r {
                Ok(()) => return Event::Restart,
                Err(err) => {
                    self.state = State::Failed { rel, err };
                    self.dialog = true;
                }
            }
        }
        Event::None
    }

    fn start_install(&mut self, ctx: &egui::Context, rel: Release) {
        let progress = Arc::new(AtomicU64::new(0));
        let p = progress.clone();
        let r = rel.clone();
        let ctx2 = ctx.clone();
        self.install_task = Some(Task::spawn(ctx, move || {
            // Vẽ lại định kỳ để thanh tiến độ chạy.
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let s = stop.clone();
            std::thread::spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    ctx2.request_repaint();
                    std::thread::sleep(Duration::from_millis(150));
                }
            });
            let out = install(&r, &p);
            stop.store(true, Ordering::Relaxed);
            out
        }));
        self.state = State::Downloading { rel, progress };
    }

    /// Hộp thoại cập nhật (modal).
    pub fn dialog_ui(&mut self, ctx: &egui::Context) {
        if !self.dialog {
            return;
        }
        let (rel, err, progress) = match &self.state {
            State::Available(r) => (r.clone(), None, None),
            State::Failed { rel, err } => (rel.clone(), Some(err.clone()), None),
            State::Downloading { rel, progress } => {
                (rel.clone(), None, Some(progress.load(Ordering::Relaxed)))
            }
            _ => {
                self.dialog = false;
                return;
            }
        };
        let busy = progress.is_some();
        let mut install = false;
        let mut later = false;

        let modal = egui::Modal::new(egui::Id::unique("update_dialog"))
            .backdrop_color(Color32::from_black_alpha(170))
            .frame(
                Frame::new()
                    .fill(SURFACE)
                    .corner_radius(18)
                    .stroke(Stroke::new(1.0, BORDER))
                    .inner_margin(Margin::same(28)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(
                    RichText::new("Có phiên bản mới")
                        .font(font_bold(22.0))
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format!("Jayfin v{}  ·  bạn đang dùng v{CURRENT}", rel.version))
                        .size(14.0)
                        .color(MUTED),
                );
                ui.add_space(12.0);
                if !rel.notes.is_empty() {
                    Frame::new()
                        .fill(BG)
                        .corner_radius(RADIUS)
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&rel.notes).size(14.0).color(TEXT_2),
                                        )
                                        .wrap(),
                                    );
                                });
                        });
                    ui.add_space(12.0);
                }
                if let Some(done) = progress {
                    let frac = if rel.size > 0 {
                        (done as f32 / rel.size as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    progress_bar(ui, frac);
                    ui.label(
                        RichText::new(format!(
                            "Đang tải… {:.1} / {:.1} MB",
                            done as f64 / 1_048_576.0,
                            rel.size as f64 / 1_048_576.0
                        ))
                        .size(13.0)
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                } else if let Some(e) = &err {
                    widgets::error_text(ui, e);
                    ui.add_space(8.0);
                } else {
                    ui.label(
                        RichText::new("App sẽ tải bản mới rồi tự khởi động lại.")
                            .size(13.0)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let label = if err.is_some() { "Thử lại" } else { "Cập nhật ngay" };
                    if widgets::button(ui, Btn::Primary, label, false, !busy) {
                        install = true;
                    }
                    if widgets::button(ui, Btn::Glass, "Để sau", false, !busy) {
                        later = true;
                    }
                });
            });
        if !busy && modal.should_close() {
            later = true;
        }
        if install {
            self.start_install(ctx, rel);
        } else if later {
            self.dialog = false;
            self.dismissed = true;
            if let State::Failed { rel, .. } = std::mem::replace(&mut self.state, State::Idle) {
                self.state = State::Available(rel);
            }
        }
    }
}

fn progress_bar(ui: &mut egui::Ui, frac: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3, SURFACE_3);
    let mut fill = rect;
    fill.set_width(rect.width() * frac);
    ui.painter().rect_filled(fill, 3, RED);
}

/// Nút nhỏ trên thanh trên: chấm đỏ + "Cập nhật vX".
pub fn top_bar_pill(ui: &mut egui::Ui, version: &str) -> bool {
    let text = format!("Cập nhật v{version}");
    let g = ui.fonts_mut(|f| f.layout_no_wrap(text, font_bold(13.0), TEXT));
    let size = vec2(g.size().x + 40.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = widgets::hover_t(ui, &resp);
    ui.painter()
        .rect_filled(rect, 18, RED.gamma_multiply(0.18 + 0.14 * t));
    ui.painter()
        .rect_stroke(rect, 18, Stroke::new(1.0, RED.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    ui.painter()
        .circle_filled(rect.left_center() + vec2(17.0, 0.0), 4.0, RED);
    ui.painter().galley(
        egui::pos2(rect.left() + 28.0, rect.center().y - g.size().y / 2.0),
        g,
        TEXT,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text("Có phiên bản mới của Jayfin").clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.0"));
    }

    /// Thử tải + thay exe thật (thay chính file test đang chạy). Cần JAYFIN_UPDATE_URL trỏ tới server cục bộ:
    /// `cargo test --release updater -- --ignored`
    #[test]
    #[ignore]
    fn install_end_to_end() {
        let rel = check().expect("check").expect("phải có bản mới");
        let progress = AtomicU64::new(0);
        install(&rel, &progress).expect("install");
        let exe = std::env::current_exe().unwrap();
        assert_eq!(std::fs::metadata(&exe).unwrap().len(), rel.size);
        assert_eq!(progress.load(Ordering::Relaxed), rel.size);
        assert!(sibling(&exe, ".old").exists());
        assert!(!sibling(&exe, ".new").exists());
    }
}
