//! Phiên phát (port rút gọn của `PlayerSession.swift` + `MPVPlayer.swift`):
//! lấy PlaybackInfo, mở stream direct-play trong mpv, gắn phụ đề/audio ngoài,
//! báo tiến độ về Jellyfin (Playing / Progress / Stopped).
//!
//! Giai đoạn đầu: mpv tự mở cửa sổ riêng với OSC mặc định (Space, ←/→, f, j, #…).

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::jellyfin::{BaseItem, Client, PlaybackReport, ReportKind};
use crate::mpv::{self, Mpv};

const TICKS_PER_SEC: f64 = 10_000_000.0;
const PROGRESS_EVERY: Duration = Duration::from_secs(10);

pub enum PlayerEvent {
    /// Đã đóng player (người dùng tắt cửa sổ hoặc hết phim) — UI nên tải lại tiến độ.
    Finished,
    Error(String),
}

/// Giữ để có thể đóng player từ app (vd. khi thoát app).
pub struct PlayerHandle {
    mpv: Arc<Mpv>,
}

impl PlayerHandle {
    pub fn quit(&self) {
        let _ = self.mpv.command(&["quit"]);
        self.mpv.wakeup();
    }
}

pub struct PlayRequest {
    pub item: BaseItem,
    /// `None` = tiếp tục từ vị trí đã lưu trên máy chủ.
    pub start_ticks: Option<i64>,
}

fn title_of(item: &BaseItem) -> String {
    if item.is_episode() {
        let ep = [item.episode_label(), item.Name.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        format!("{} — {ep}", item.SeriesName.as_deref().unwrap_or(""))
    } else {
        match item.ProductionYear {
            Some(y) => format!("{} ({y})", item.name()),
            None => item.name().to_string(),
        }
    }
}

/// Bắt đầu phát trong thread nền. Trả về handle ngay khi mpv khởi tạo xong.
pub fn start(
    client: Client,
    req: PlayRequest,
    hwdec: bool,
    events: Sender<PlayerEvent>,
    ctx: eframe::egui::Context,
) -> Result<PlayerHandle, String> {
    mpv::available()?;
    let title = title_of(&req.item);
    let ua = format!("Jayfin/{} (Windows)", crate::jellyfin::VERSION);
    let mpv = Arc::new(Mpv::new(&[
        ("title", &format!("{title} — Jayfin")),
        ("force-window", "immediate"),
        ("osc", "yes"),
        ("input-default-bindings", "yes"),
        ("input-vo-keyboard", "yes"),
        ("keep-open", "no"),
        ("vo", "gpu-next"),
        ("hwdec", if hwdec { "auto-safe" } else { "no" }),
        ("ytdl", "no"),
        ("user-agent", &ua),
        ("cache", "yes"),
        ("demuxer-max-bytes", "150MiB"),
        ("demuxer-max-back-bytes", "50MiB"),
        ("subs-fallback", "yes"),
        ("sub-auto", "no"),
        ("volume-max", "300"),
        ("autofit", "70%"),
        ("terminal", "no"),
    ])?);

    let handle = PlayerHandle { mpv: mpv.clone() };
    std::thread::spawn(move || {
        if let Err(e) = run(&client, &req, &mpv) {
            let _ = events.send(PlayerEvent::Error(e));
        }
        let _ = events.send(PlayerEvent::Finished);
        ctx.request_repaint();
    });
    Ok(handle)
}

fn run(client: &Client, req: &PlayRequest, mpv: &Mpv) -> Result<(), String> {
    let item = &req.item;
    let info = client.playback_info(&item.Id)?;
    let source = info
        .MediaSources
        .first()
        .cloned()
        .ok_or("Không có nguồn phát cho mục này")?;
    let url = client.stream_url(&item.Id, &source, info.PlaySessionId.as_deref());

    let start_ticks = req
        .start_ticks
        .or_else(|| item.UserData.as_ref().and_then(|u| u.PlaybackPositionTicks))
        .filter(|t| *t > 0)
        .unwrap_or(0);
    let start = format!("start={}", start_ticks as f64 / TICKS_PER_SEC);
    mpv.command(&["loadfile", &url, "replace", "-1", &start])?;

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

    let mut started = false;
    let mut last_pos = start_ticks as f64 / TICKS_PER_SEC;
    let mut last_report = Instant::now();
    loop {
        match mpv.wait_event(1.0) {
            mpv::EVENT_FILE_LOADED if !started => {
                started = true;
                attach_external_tracks(client, &source, mpv);
                client.report(ReportKind::Start, &report(last_pos, false));
                last_report = Instant::now();
            }
            mpv::EVENT_END_FILE | mpv::EVENT_SHUTDOWN => break,
            _ => {}
        }
        if let Some(p) = mpv.get_f64("time-pos") {
            last_pos = p;
        }
        if started && last_report.elapsed() >= PROGRESS_EVERY {
            let paused = mpv.get_property("pause").as_deref() == Some("yes");
            client.report(ReportKind::Progress, &report(last_pos, paused));
            last_report = Instant::now();
        }
    }
    if started {
        client.report(ReportKind::Stopped, &report(last_pos, false));
    }
    Ok(())
}

/// Phụ đề / audio ngoài mà máy chủ liệt kê (mpv không tự thấy vì là stream HTTP).
fn attach_external_tracks(client: &Client, source: &crate::jellyfin::MediaSourceInfo, mpv: &Mpv) {
    for s in source
        .MediaStreams
        .iter()
        .flatten()
        .filter(|s| s.IsExternal == Some(true))
    {
        let Some(path) = &s.DeliveryUrl else { continue };
        let url = client.delivery_url(path);
        let title = s
            .DisplayTitle
            .clone()
            .or(s.Title.clone())
            .unwrap_or_default();
        let lang = s.Language.clone().unwrap_or_default();
        let cmd = match s.Type.as_deref() {
            Some("Subtitle") => "sub-add",
            Some("Audio") => "audio-add",
            _ => continue,
        };
        let flag = if s.IsDefault == Some(true) {
            "select"
        } else {
            "auto"
        };
        let _ = mpv.command(&[cmd, &url, flag, &title, &lang]);
    }
}
