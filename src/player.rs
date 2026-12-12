//! Phiên phát (port rút gọn của `PlayerSession.swift` + `MPVPlayer.swift`):
//! lấy PlaybackInfo, mở stream direct-play trong mpv, gắn phụ đề/audio ngoài,
//! báo tiến độ về Jellyfin (Playing / Progress / Stopped).
//!
//! Video vẽ ngay trong cửa sổ app qua render API OpenGL của mpv (`vo=libmpv`);
//! control egui (`ui/player.rs`) vẽ đè lên.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::jellyfin::{BaseItem, Client, MediaSourceInfo, PlaybackReport, ReportKind};
use crate::link::Link;
use crate::mpv::{self, Mpv, RenderContext};

const TICKS_PER_SEC: f64 = 10_000_000.0;
const PROGRESS_EVERY: Duration = Duration::from_secs(10);

pub enum PlayerEvent {
    /// Phiên `id` đã kết thúc (hết phim, lỗi, hoặc đã đóng) — UI nên tải lại tiến độ.
    Finished(u64),
    Error(String),
}

pub struct PlayRequest {
    pub item: BaseItem,
    /// `None` = tiếp tục từ vị trí đã lưu trên máy chủ.
    pub start_ticks: Option<i64>,
    /// Nguồn phát cụ thể (đổi nguồn giữa chừng); `None` = nguồn đầu tiên.
    pub media_source_id: Option<String>,
}

/// Thông tin phiên thread nền ghi lại sau PlaybackInfo.
#[derive(Default)]
pub struct Session {
    pub sources: Vec<MediaSourceInfo>,
    pub source_id: Option<String>,
}

/// Một track audio/phụ đề trong `track-list` của mpv.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub label: String,
    /// Dòng phụ: codec, kênh âm thanh.
    pub detail: String,
    pub selected: bool,
}

/// Thông tin video đang phát (thẻ dưới thanh tua).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoInfo {
    pub codec: Option<String>,
    pub fps: Option<f64>,
    pub width: i64,
    pub height: i64,
    pub hdr: bool,
}

/// Phiên phát đang mở. Phải được drop trên thread UI (context GL current) —
/// `Drop` huỷ render context rồi tắt mpv.
pub struct Player {
    pub id: u64,
    pub item: BaseItem,
    mpv: Arc<Mpv>,
    render: Arc<Mutex<Option<RenderContext>>>,
    pub session: Arc<Mutex<Session>>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Mở phiên phát. Gọi từ `App::ui` (context GL của cửa sổ đang current).
pub fn start(
    client: Client,
    req: PlayRequest,
    hwdec: bool,
    events: Sender<PlayerEvent>,
    ctx: &egui::Context,
) -> Result<Player, String> {
    let item = req.item.clone();
    open(item, hwdec, events, ctx, move |mpv, session, ctx| {
        run(&client, &req, mpv, session, ctx)
    })
}

/// Phát link ngoài (EDL / video http), không gắn với máy chủ nên không báo tiến độ.
pub fn start_link(
    link: Link,
    hwdec: bool,
    events: Sender<PlayerEvent>,
    ctx: &egui::Context,
) -> Result<Player, String> {
    let item = BaseItem {
        Name: Some(link.title.clone()),
        ..Default::default()
    };
    open(item, hwdec, events, ctx, move |mpv, _, _| {
        for (k, v) in &link.options {
            let _ = mpv.set_property(k, v);
        }
        play_loop(mpv, &link.url, 0.0, |_| {})
    })
}

/// Tạo mpv + render context rồi chạy `job` ở thread nền.
fn open(
    item: BaseItem,
    hwdec: bool,
    events: Sender<PlayerEvent>,
    ctx: &egui::Context,
    job: impl FnOnce(&Mpv, &Mutex<Session>, &egui::Context) -> Result<(), String> + Send + 'static,
) -> Result<Player, String> {
    mpv::available()?;
    let ua = format!("Jayfin/{} (Windows)", crate::jellyfin::VERSION);
    let mpv = Arc::new(Mpv::new(&[
        ("vo", "libmpv"),
        ("osc", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("keep-open", "no"),
        ("idle", "yes"),
        ("hwdec", if hwdec { "auto-safe" } else { "no" }),
        ("ytdl", "no"),
        ("user-agent", &ua),
        ("cache", "yes"),
        ("demuxer-max-bytes", "150MiB"),
        ("demuxer-max-back-bytes", "50MiB"),
        ("subs-fallback", "yes"),
        ("sub-auto", "no"),
        ("volume-max", "300"),
        ("terminal", "no"),
    ])?);
    // Dev: `JAYFIN_MPV_LOG=<file>` ghi log mpv.
    if let Ok(p) = std::env::var("JAYFIN_MPV_LOG") {
        let _ = mpv.set_property("log-file", &p);
    }
    for (k, v) in crate::settings::SubtitleStyle::load().mpv_options() {
        let _ = mpv.set_property(k, &v);
    }
    let render = RenderContext::new(mpv.clone(), ctx.clone())?;
    let session = Arc::new(Mutex::new(Session::default()));

    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let player = Player {
        id,
        item,
        mpv: mpv.clone(),
        render: Arc::new(Mutex::new(Some(render))),
        session: session.clone(),
    };
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if let Err(e) = job(&mpv, &session, &ctx) {
            let _ = events.send(PlayerEvent::Error(e));
        }
        let _ = events.send(PlayerEvent::Finished(id));
        ctx.request_repaint();
    });
    Ok(player)
}

impl Player {
    /// Shape vẽ video phủ toàn cửa sổ (mpv tự letterbox). Thêm trước mọi control.
    pub fn video_shape(&self, rect: egui::Rect) -> egui::Shape {
        let render = self.render.clone();
        let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            use eframe::glow::HasContext as _;
            let Ok(guard) = render.lock() else { return };
            let Some(r) = guard.as_ref() else { return };
            let [w, h] = info.screen_size_px;
            let gl = painter.gl();
            // SAFETY: đang trong paint callback của egui_glow, context current.
            unsafe {
                gl.disable(eframe::glow::SCISSOR_TEST);
                gl.disable(eframe::glow::BLEND);
            }
            r.render(0, w as i32, h as i32, true);
            unsafe {
                gl.bind_framebuffer(eframe::glow::FRAMEBUFFER, None);
                gl.pixel_store_i32(eframe::glow::UNPACK_ROW_LENGTH, 0);
                gl.pixel_store_i32(eframe::glow::UNPACK_ALIGNMENT, 4);
            }
        });
        egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(cb),
        })
    }

    pub fn position(&self) -> Option<f64> {
        self.mpv.get_f64("time-pos")
    }

    pub fn duration(&self) -> Option<f64> {
        self.mpv
            .get_f64("duration")
            .or_else(|| self.item.RunTimeTicks.map(|t| t as f64 / TICKS_PER_SEC))
    }

    pub fn paused(&self) -> bool {
        self.mpv.get_flag("pause")
    }

    /// Đang chờ mạng / chưa có khung hình đầu.
    pub fn buffering(&self) -> bool {
        self.mpv.get_flag("paused-for-cache")
            || self.mpv.get_flag("seeking")
            || self.mpv.get_property("time-pos").is_none()
    }

    pub fn toggle_pause(&self) {
        let _ = self.mpv.command(&["cycle", "pause"]);
    }

    pub fn seek_by(&self, secs: f64) {
        let _ = self.mpv.command(&["seek", &secs.to_string(), "relative"]);
    }

    pub fn seek_to(&self, secs: f64) {
        let _ = self
            .mpv
            .command(&["seek", &secs.max(0.0).to_string(), "absolute"]);
    }

    pub fn volume(&self) -> f64 {
        self.mpv.get_f64("volume").unwrap_or(100.0)
    }

    pub fn set_volume(&self, v: f64) {
        let _ = self
            .mpv
            .set_property("volume", &format!("{}", v.clamp(0.0, 300.0).round()));
        let _ = self.mpv.set_property("mute", "no");
    }

    pub fn muted(&self) -> bool {
        self.mpv.get_flag("mute")
    }

    pub fn toggle_mute(&self) {
        let _ = self.mpv.command(&["cycle", "mute"]);
    }

    pub fn speed(&self) -> f64 {
        self.mpv.get_f64("speed").unwrap_or(1.0)
    }

    pub fn set_speed(&self, s: f64) {
        let _ = self.mpv.set_property("speed", &s.to_string());
    }

    pub fn apply_style(&self, style: &crate::settings::SubtitleStyle) {
        for (k, v) in style.mpv_options() {
            let _ = self.mpv.set_property(k, &v);
        }
    }

    /// `kind` = "sub" | "audio"; `None` tắt (chỉ có nghĩa với phụ đề).
    pub fn select_track(&self, kind: &str, id: Option<i64>) {
        let prop = if kind == "sub" { "sid" } else { "aid" };
        let v = id.map_or("no".to_string(), |i| i.to_string());
        let _ = self.mpv.set_property(prop, &v);
    }

    pub fn tracks(&self) -> Vec<Track> {
        let m = &self.mpv;
        let n = m.get_f64("track-list/count").unwrap_or(0.0) as usize;
        (0..n)
            .filter_map(|i| {
                let p = |k: &str| {
                    m.get_property(&format!("track-list/{i}/{k}"))
                        .filter(|s| !s.is_empty())
                };
                let kind = p("type")?;
                if kind != "audio" && kind != "sub" {
                    return None;
                }
                let id = p("id")?.parse().ok()?;
                let lang = p("lang").map(|l| l.to_uppercase());
                let label = match (p("title"), lang) {
                    (Some(t), Some(l)) if t.to_uppercase().contains(&l) => t,
                    (Some(t), Some(l)) => format!("{t} · {l}"),
                    (Some(t), None) => t,
                    (None, Some(l)) => l,
                    (None, None) => format!("Track {id}"),
                };
                let mut detail = vec![];
                // Track EDL `!delay_open` chưa mở thì codec là "null".
                if let Some(c) = p("codec").filter(|c| c != "null") {
                    detail.push(codec_label(&c));
                }
                if kind == "audio"
                    && let Some(ch) = p("demux-channel-count").and_then(|c| c.parse::<i64>().ok())
                {
                    detail.push(match ch {
                        1 => "Mono".into(),
                        2 => "Stereo".into(),
                        6 => "5.1".into(),
                        8 => "7.1".into(),
                        n => format!("{n} kênh"),
                    });
                }
                if p("default").as_deref() == Some("yes") && kind == "audio" {
                    detail.push("Mặc định".into());
                }
                Some(Track {
                    id,
                    kind,
                    label,
                    detail: detail.join(" · "),
                    selected: p("selected").as_deref() == Some("yes"),
                })
            })
            .collect()
    }

    pub fn video_info(&self) -> VideoInfo {
        let m = &self.mpv;
        VideoInfo {
            codec: m.get_property("video-format").filter(|s| !s.is_empty()),
            fps: m
                .get_f64("container-fps")
                .or_else(|| m.get_f64("estimated-vf-fps"))
                .filter(|f| *f > 0.0),
            width: m.get_f64("video-params/w").unwrap_or(0.0) as i64,
            height: m.get_f64("video-params/h").unwrap_or(0.0) as i64,
            hdr: matches!(
                m.get_property("video-params/gamma").as_deref(),
                Some("pq" | "hlg")
            ),
        }
    }

    /// Huỷ render context (cần context GL current) rồi tắt mpv.
    fn close(&self) {
        if let Ok(mut r) = self.render.lock() {
            r.take();
        }
        let _ = self.mpv.command(&["quit"]);
        self.mpv.wakeup();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.close();
    }
}

fn codec_label(c: &str) -> String {
    match c.to_lowercase().as_str() {
        "subrip" | "srt" => "SRT".into(),
        "hdmv_pgs_subtitle" | "pgssub" => "PGS".into(),
        "dvd_subtitle" | "dvdsub" => "VOBSUB".into(),
        "mov_text" => "TX3G".into(),
        "eac3" => "E-AC3".into(),
        "truehd" => "TrueHD".into(),
        other => other.to_uppercase(),
    }
}

fn run(
    client: &Client,
    req: &PlayRequest,
    mpv: &Mpv,
    session: &Mutex<Session>,
    ctx: &egui::Context,
) -> Result<(), String> {
    let item = &req.item;
    let info = client.playback_info(&item.Id)?;
    let source = info
        .MediaSources
        .iter()
        .find(|s| Some(&s.Id) == req.media_source_id.as_ref())
        .or(info.MediaSources.first())
        .cloned()
        .ok_or("Không có nguồn phát cho mục này")?;
    if let Ok(mut s) = session.lock() {
        s.sources = info.MediaSources.clone();
        s.source_id = Some(source.Id.clone());
    }
    ctx.request_repaint();
    let url = client.stream_url(&item.Id, &source, info.PlaySessionId.as_deref());

    let start_ticks = req
        .start_ticks
        .or_else(|| item.UserData.as_ref().and_then(|u| u.PlaybackPositionTicks))
        .filter(|t| *t > 0)
        .unwrap_or(0);
    let runtime = source.RunTimeTicks.or(item.RunTimeTicks);
    let report = |pos: f64, paused: bool| PlaybackReport {
        ItemId: item.Id.clone(),
        MediaSourceId: source.Id.clone(),
        PlaySessionId: info.PlaySessionId.clone(),
        PositionTicks: (pos * TICKS_PER_SEC) as i64,
        RunTimeTicks: runtime,
        IsPaused: paused,
        CanSeek: true,
        PlayMethod: "DirectPlay",
    };

    let start = start_ticks as f64 / TICKS_PER_SEC;
    play_loop(mpv, &url, start, |step| match step {
        Step::Loaded => attach_external_tracks(client, &source, mpv),
        Step::Started(pos) => client.report(ReportKind::Start, &report(pos, false)),
        Step::Progress(pos, paused) => client.report(ReportKind::Progress, &report(pos, paused)),
        Step::Stopped(pos) => client.report(ReportKind::Stopped, &report(pos, false)),
    })
}

/// Mốc của phiên phát (vị trí tính bằng giây).
enum Step {
    /// File vừa mở (kể cả khi mở lại sau lỗi).
    Loaded,
    Started(f64),
    Progress(f64, bool),
    Stopped(f64),
}

/// Mở `url` và xử lý sự kiện mpv tới khi phát xong / đóng.
fn play_loop(mpv: &Mpv, url: &str, start: f64, mut on: impl FnMut(Step)) -> Result<(), String> {
    mpv.request_log_messages("warn");
    mpv.command(&["loadfile", url, "replace", "-1", &format!("start={start}")])?;

    let mut started = false;
    let mut last_pos = start;
    let mut last_report = Instant::now();
    let mut retries = 0;
    // Vài cảnh báo/lỗi gần nhất của mpv, kèm vào thông báo khi phát thất bại.
    let mut recent: Vec<String> = Vec::new();
    let mut failure = None;
    loop {
        match mpv.next_event(1.0) {
            mpv::Event::Other(mpv::EVENT_FILE_LOADED) => {
                on(Step::Loaded);
                if !started {
                    started = true;
                    on(Step::Started(last_pos));
                    last_report = Instant::now();
                }
            }
            mpv::Event::Log(line) => {
                recent.push(redact(&line));
                if recent.len() > 4 {
                    recent.remove(0);
                }
            }
            // Lỗi mạng / máy chủ chập chờn: mở lại tại vị trí đang xem (tối đa 2 lần).
            mpv::Event::EndFile(mpv::END_FILE_ERROR, err) if retries < 2 => {
                retries += 1;
                std::thread::sleep(Duration::from_millis(800));
                let start = format!("start={last_pos}");
                if mpv.command(&["loadfile", url, "replace", "-1", &start]).is_err() {
                    failure = err;
                    break;
                }
            }
            mpv::Event::EndFile(mpv::END_FILE_ERROR, err) => {
                failure = Some(err.unwrap_or_else(|| "lỗi không rõ".into()));
                break;
            }
            mpv::Event::EndFile(..) | mpv::Event::Other(mpv::EVENT_SHUTDOWN) => break,
            _ => {}
        }
        if let Some(p) = mpv.get_f64("time-pos") {
            last_pos = p;
        }
        if started && last_report.elapsed() >= PROGRESS_EVERY {
            on(Step::Progress(last_pos, mpv.get_flag("pause")));
            last_report = Instant::now();
        }
    }
    if started {
        on(Step::Stopped(last_pos));
    }
    if let Some(err) = failure {
        let detail = recent
            .last()
            // Link EDL rất dài: cắt bớt để vừa khung thông báo.
            .map(|l| format!("\n{}", l.chars().take(200).collect::<String>()))
            .unwrap_or_default();
        return Err(format!("Không phát được: {err}{detail}"));
    }
    Ok(())
}

/// Bỏ token khỏi URL trong log trước khi hiện cho người dùng.
fn redact(s: &str) -> String {
    match s.find("api_key=") {
        Some(i) => {
            let end = s[i..].find(['&', ' ']).map_or(s.len(), |j| i + j);
            format!("{}api_key=…{}", &s[..i], &s[end..])
        }
        None => s.to_string(),
    }
}

/// Phụ đề / audio ngoài mà máy chủ liệt kê (mpv không tự thấy vì là stream HTTP).
/// Như iOS: bật phụ đề ngoài mặc định, không có thì bật phụ đề ngoài đầu tiên.
fn attach_external_tracks(client: &Client, source: &MediaSourceInfo, mpv: &Mpv) {
    let external: Vec<_> = source
        .MediaStreams
        .iter()
        .flatten()
        .filter(|s| s.IsExternal == Some(true) && s.DeliveryUrl.is_some())
        .collect();
    let subs = || {
        external
            .iter()
            .filter(|s| s.Type.as_deref() == Some("Subtitle"))
    };
    let default_sub = subs()
        .find(|s| s.IsDefault == Some(true))
        .or_else(|| subs().next())
        .map(|s| s.Index);
    for s in &external {
        let Some(path) = &s.DeliveryUrl else { continue };
        let url = client.delivery_url(path);
        // Title gốc (vd. "thuyeminhonline") gọn hơn DisplayTitle ("… - Vietnamese - WEBVTT - External").
        let title = s
            .Title
            .clone()
            .filter(|t| !t.is_empty())
            .or(s.DisplayTitle.clone())
            .unwrap_or_default();
        let lang = s.Language.clone().unwrap_or_default();
        let (cmd, flag) = match s.Type.as_deref() {
            Some("Subtitle") if Some(s.Index) == default_sub => ("sub-add", "select"),
            Some("Subtitle") => ("sub-add", "auto"),
            Some("Audio") => ("audio-add", "auto"),
            _ => continue,
        };
        let _ = mpv.command(&[cmd, &url, flag, &title, &lang]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn redact_token() {
        assert_eq!(
            super::redact("[curl] https://x/a?api_key=SECRET&b=1 failed"),
            "[curl] https://x/a?api_key=…&b=1 failed"
        );
        assert_eq!(super::redact("api_key=S"), "api_key=…");
    }
}
