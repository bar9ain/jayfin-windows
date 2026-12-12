//! Màn hình phát (port `PlayerView.swift`): video mpv phủ toàn cửa sổ, control vẽ đè lên —
//! thanh trên (quay lại, tiêu đề, phụ đề / audio / tốc độ), cụm giữa (tua 10s, phát/dừng,
//! tập trước/sau), thanh tua và thẻ định dạng / độ tuổi ở dưới. Control tự ẩn sau 3 giây.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Key, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    UiBuilder, pos2, vec2,
};

use crate::jellyfin::{BaseItem, Client};
use crate::player::{Player, Track, VideoInfo};
use crate::settings::{self, SubtitleStyle};
use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::widgets::{hover_t, vgradient};

const HIDE_AFTER: Duration = Duration::from_secs(3);
const SEEK_STEP: f64 = 10.0;
const PAD: f32 = 28.0;

pub enum PlayerAction {
    None,
    Close,
    Play(BaseItem),
    /// Phát lại mục hiện tại từ nguồn khác, tại vị trí `ticks`.
    SwitchSource {
        item: BaseItem,
        source_id: String,
        ticks: i64,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Subs,
    Audio,
    Speed,
    Source,
}

pub struct PlayerView {
    player: Player,
    last_activity: Instant,
    last_pointer: Option<Pos2>,
    /// Vị trí đang kéo trên thanh tua (giây).
    scrub: Option<f64>,
    /// Vị trí vừa tua tới — hiển thị cho tới khi mpv bắt kịp.
    seek_target: Option<(f64, Instant)>,
    show_remaining: bool,
    neighbors: Option<Task<(Option<BaseItem>, Option<BaseItem>)>>,
    prev: Option<BaseItem>,
    next: Option<BaseItem>,
    rating: Option<String>,
    rating_task: Option<Task<Option<String>>>,
    info: VideoInfo,
    tracks: Vec<Track>,
    polled_at: Option<Instant>,
    hud: Option<(String, Instant)>,
    menu: Option<Menu>,
    submenu: bool,
    /// Vùng nút icon trên thanh trên ở frame này (bấm ngoài menu + ngoài nút → đóng menu).
    menu_buttons: Vec<Rect>,
    subs_panel: bool,
    style: SubtitleStyle,
    /// Tốc độ khung hình đã chọn (phát nhanh/chậm theo fps), `None` = gốc.
    frame_rate: Option<f64>,
    /// Vừa mở menu → cuộn tới track đang chọn (một lần).
    scroll_to_selected: bool,
}

impl PlayerView {
    pub fn new(player: Player, client: Option<&Client>, ctx: &egui::Context) -> Self {
        let item = player.item.clone();
        let neighbors = match (client, &item.SeriesId, &item.SeasonId) {
            (Some(client), Some(series), Some(season)) if item.is_episode() => {
                let (c, series, season, id) = (
                    client.clone(),
                    series.clone(),
                    season.clone(),
                    item.Id.clone(),
                );
                Some(Task::spawn(ctx, move || {
                    let eps = c.episodes(&series, &season)?;
                    let i = eps.iter().position(|e| e.Id == id);
                    Ok(match i {
                        Some(i) => (
                            i.checked_sub(1).and_then(|p| eps.get(p).cloned()),
                            eps.get(i + 1).cloned(),
                        ),
                        None => (None, None),
                    })
                }))
            }
            _ => None,
        };
        let rating = item.OfficialRating.clone().filter(|r| !r.is_empty());
        let rating_task = match (client, &rating, &item.SeriesId) {
            (Some(client), None, Some(series)) if item.is_episode() => {
                let (c, series) = (client.clone(), series.clone());
                Some(Task::spawn(ctx, move || {
                    Ok(c.item(&series)?.OfficialRating.filter(|r| !r.is_empty()))
                }))
            }
            _ => None,
        };
        Self {
            player,
            last_activity: Instant::now(),
            last_pointer: None,
            scrub: None,
            seek_target: None,
            show_remaining: false,
            neighbors,
            prev: None,
            next: None,
            rating,
            rating_task,
            info: VideoInfo::default(),
            tracks: Vec::new(),
            polled_at: None,
            hud: None,
            menu: None,
            submenu: false,
            menu_buttons: Vec::new(),
            subs_panel: false,
            style: SubtitleStyle::load(),
            frame_rate: None,
            scroll_to_selected: true,
        }
        .with_debug_menu()
    }

    /// `JAYFIN_PLAYER_MENU=subs|audio|speed|source|style` (thêm `+` để mở menu con) — chỉ để chụp màn hình.
    fn with_debug_menu(mut self) -> Self {
        let Ok(v) = std::env::var("JAYFIN_PLAYER_MENU") else {
            return self;
        };
        self.submenu = v.ends_with('+');
        self.menu = match v.trim_end_matches('+') {
            "subs" => Some(Menu::Subs),
            "audio" => Some(Menu::Audio),
            "speed" => Some(Menu::Speed),
            "source" => Some(Menu::Source),
            _ => None,
        };
        self.subs_panel = v == "style";
        self
    }

    pub fn id(&self) -> u64 {
        self.player.id
    }

    fn poke(&mut self) {
        self.last_activity = Instant::now();
    }

    fn flash(&mut self, msg: impl Into<String>) {
        self.hud = Some((msg.into(), Instant::now()));
        self.poke();
    }

    fn title(&self) -> (String, Option<String>) {
        let item = &self.player.item;
        if item.is_episode() {
            let sub = [item.episode_label(), item.Name.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            (
                item.SeriesName
                    .clone()
                    .unwrap_or_else(|| item.name().into()),
                Some(sub).filter(|s| !s.is_empty()),
            )
        } else {
            (
                item.name().into(),
                item.ProductionYear.map(|y| y.to_string()),
            )
        }
    }

    fn seek_by(&mut self, d: f64) {
        let base = self.shown_position();
        self.player.seek_by(d);
        if let Some(dur) = self.player.duration() {
            self.seek_target = Some(((base + d).clamp(0.0, dur), Instant::now()));
        }
    }

    fn seek_to(&mut self, t: f64) {
        self.player.seek_to(t);
        self.seek_target = Some((t, Instant::now()));
    }

    fn shown_position(&mut self) -> f64 {
        if let Some(s) = self.scrub {
            return s;
        }
        let pos = self.player.position();
        if let Some((t, at)) = self.seek_target {
            let caught_up = pos.is_some_and(|p| (p - t).abs() < 1.5);
            if !caught_up && at.elapsed() < Duration::from_millis(1500) {
                return t;
            }
            self.seek_target = None;
        }
        pos.unwrap_or(0.0)
    }

    fn toggle_fullscreen(ctx: &egui::Context) {
        let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
    }

    pub fn ui(&mut self, ui: &mut Ui) -> PlayerAction {
        let ctx = ui.ctx().clone();
        let rect = ctx.content_rect();
        let mut action = PlayerAction::None;

        if let Some(Ok((p, n))) = task::take(&mut self.neighbors) {
            self.prev = p;
            self.next = n;
        }
        if let Some(Ok(r)) = task::take(&mut self.rating_task) {
            self.rating = r;
        }
        if self
            .polled_at
            .is_none_or(|t| t.elapsed() > Duration::from_millis(1000))
        {
            self.info = self.player.video_info();
            self.tracks = self.player.tracks();
            self.polled_at = Some(Instant::now());
        }

        ui.painter().add(self.player.video_shape(rect));
        let menu_was_open = self.menu.is_some() || self.subs_panel;

        // Nền: click = phát/dừng, double-click = toàn màn hình.
        let bg = ui.interact(rect, ui.scope_id().with("player_bg"), Sense::click());
        if bg.double_clicked() {
            Self::toggle_fullscreen(&ctx);
            // Click đầu của double-click đã đổi pause → đổi lại.
            self.player.toggle_pause();
        } else if bg.clicked() && self.subs_panel {
            self.subs_panel = false;
        } else if bg.clicked() && !menu_was_open {
            self.player.toggle_pause();
            self.poke();
        }

        // Hoạt động chuột → hiện control.
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        if pointer != self.last_pointer {
            if self.last_pointer.is_some() {
                self.poke();
            }
            self.last_pointer = pointer;
        }

        action = self.keyboard(&ctx).unwrap_or(action);

        let paused = self.player.paused();
        let menu_open = self.menu.is_some() || self.subs_panel;
        let idle = self.last_activity.elapsed();
        let visible = !self.subs_panel
            && (crate::shot::active()
                || paused
                || menu_open
                || self.scrub.is_some()
                || idle < HIDE_AFTER);
        let cursor_hidden = !visible && !self.subs_panel;
        if cursor_hidden {
            if pointer.is_some_and(|p| rect.contains(p)) {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        } else if !paused && !menu_open {
            ctx.request_repaint_after(HIDE_AFTER.saturating_sub(idle) + Duration::from_millis(30));
        }
        let alpha = ctx.animate_bool_with_time(ui.scope_id().with("controls"), visible, 0.2);

        let buffering = self.player.buffering() && !paused;
        if buffering {
            let c = rect.center();
            let r = Rect::from_center_size(c, vec2(56.0, 56.0));
            ui.put(r, egui::Spinner::new().size(48.0).color(TEXT));
        }

        if alpha > 0.0 {
            let mut c = ui.new_child(UiBuilder::new().max_rect(rect));
            c.set_opacity(alpha);
            if let Some(a) = self.controls(&mut c, rect, paused, buffering) {
                action = a;
            }
            if let Some(a) = self.menus(&ctx) {
                action = a;
            }
        } else {
            self.menu = None;
        }
        if self.subs_panel {
            self.subtitle_panel(&ctx, rect);
        }
        self.hud_ui(ui, rect);
        action
    }

    fn keyboard(&mut self, ctx: &egui::Context) -> Option<PlayerAction> {
        if ctx.memory(|m| m.focused().is_some()) {
            return None;
        }
        let (space, k, left, right, up, down, f, m, esc, alt) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::K),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::F) || i.key_pressed(Key::F11),
                i.key_pressed(Key::M),
                i.key_pressed(Key::Escape),
                i.modifiers.alt,
            )
        });
        if alt {
            return None;
        }
        if space || k {
            self.player.toggle_pause();
            self.poke();
        }
        if left {
            self.seek_by(-SEEK_STEP);
            self.flash(format!("−{}s", SEEK_STEP as i32));
        }
        if right {
            self.seek_by(SEEK_STEP);
            self.flash(format!("+{}s", SEEK_STEP as i32));
        }
        if up || down {
            let v = self.player.volume() + if up { 5.0 } else { -5.0 };
            self.player.set_volume(v);
            self.flash(format!("Âm lượng {}%", v.clamp(0.0, 300.0).round()));
        }
        if m {
            self.player.toggle_mute();
            let msg = if self.player.muted() {
                "Tắt tiếng"
            } else {
                "Bật tiếng"
            };
            self.flash(msg);
        }
        if f {
            Self::toggle_fullscreen(ctx);
        }
        if esc && (self.menu.is_some() || self.subs_panel) {
            self.menu = None;
            self.subs_panel = false;
            return None;
        }
        if esc {
            if ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            } else {
                return Some(PlayerAction::Close);
            }
        }
        None
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        paused: bool,
        buffering: bool,
    ) -> Option<PlayerAction> {
        let mut action = None;
        let black = |a: f32| Color32::from_black_alpha((255.0 * a) as u8);
        vgradient(
            ui,
            Rect::from_min_size(rect.min, vec2(rect.width(), 150.0)),
            &[(0.0, black(0.7)), (1.0, Color32::TRANSPARENT)],
        );
        vgradient(
            ui,
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 190.0), rect.max),
            &[(0.0, Color32::TRANSPARENT), (1.0, black(0.8))],
        );

        // --- Thanh trên
        let top_y = rect.top() + 42.0;
        let back = Rect::from_center_size(pos2(rect.left() + 48.0, top_y), vec2(40.0, 40.0));
        let r = icon_hit(ui, back, "back");
        draw_chevron_left(ui.painter(), back.center(), 7.5, TEXT);
        if r.clicked() {
            action = Some(PlayerAction::Close);
        }
        let (title, sub) = self.title();
        let tx = back.right() + 18.0;
        let max_w = rect.width() - (tx - rect.left()) - 220.0;
        let title_y = if sub.is_some() { top_y - 9.0 } else { top_y };
        text_clipped(ui, pos2(tx, title_y), &title, font_bold(17.0), TEXT, max_w);
        if let Some(s) = sub {
            text_clipped(
                ui,
                pos2(tx, top_y + 11.0),
                &s,
                font(13.0),
                glass(180),
                max_w,
            );
        }

        // Thứ tự như iOS: phụ đề, âm thanh, nguồn (khi có >1), tốc độ.
        let multi_source = self
            .player
            .session
            .lock()
            .is_ok_and(|s| s.sources.len() > 1);
        let mut menus = vec![Menu::Subs, Menu::Audio];
        if multi_source {
            menus.push(Menu::Source);
        }
        menus.push(Menu::Speed);
        self.menu_buttons.clear();
        let n = menus.len() as f32;
        for (i, m) in menus.into_iter().enumerate() {
            let cx = rect.right() - 50.0 - (n - 1.0 - i as f32) * 50.0;
            let r = Rect::from_center_size(pos2(cx, top_y), vec2(40.0, 40.0));
            let name = match m {
                Menu::Subs => "Phụ đề",
                Menu::Audio => "Âm thanh",
                Menu::Source => "Nguồn phát",
                Menu::Speed => "Tốc độ phát",
            };
            let open = self.menu == Some(m);
            if open {
                ui.painter().circle_filled(r.center(), 20.0, glass(36));
            }
            let resp = icon_hit(ui, r, name);
            let p = ui.painter();
            match m {
                Menu::Subs => draw_subtitles_icon(p, r.center(), TEXT),
                Menu::Audio => draw_waveform_icon(p, r.center(), TEXT),
                Menu::Source => draw_sources_icon(p, r.center(), TEXT),
                Menu::Speed => draw_gauge_icon(p, r.center(), TEXT),
            }
            let resp = if open { resp } else { resp.on_hover_text(name) };
            if resp.clicked() {
                self.menu = if open { None } else { Some(m) };
                self.scroll_to_selected = true;
                self.submenu = false;
                self.polled_at = None;
                self.poke();
            }
            self.menu_buttons.push(r);
        }

        // --- Cụm giữa
        let c = rect.center();
        let gap = 136.0;
        if !buffering {
            let pr = Rect::from_center_size(c, vec2(72.0, 72.0));
            if icon_hit(ui, pr, "play").clicked() {
                self.player.toggle_pause();
                self.poke();
            }
            if paused {
                draw_play(ui.painter(), c, 26.0, TEXT);
            } else {
                draw_pause(ui.painter(), c, 24.0, TEXT);
            }
        }
        let rw = Rect::from_center_size(c - vec2(gap, 0.0), vec2(56.0, 56.0));
        if icon_hit(ui, rw, "rew").clicked() {
            self.seek_by(-SEEK_STEP);
            self.poke();
        }
        draw_skip_icon(ui.painter(), rw.center(), false, TEXT);
        let fw = Rect::from_center_size(c + vec2(gap, 0.0), vec2(56.0, 56.0));
        if icon_hit(ui, fw, "fwd").clicked() {
            self.seek_by(SEEK_STEP);
            self.poke();
        }
        draw_skip_icon(ui.painter(), fw.center(), true, TEXT);
        if self.player.item.is_episode() {
            for (forward, target, dx) in [
                (false, self.prev.clone(), -gap * 2.0),
                (true, self.next.clone(), gap * 2.0),
            ] {
                let er = Rect::from_center_size(c + vec2(dx, 0.0), vec2(52.0, 52.0));
                let enabled = target.is_some();
                let color = if enabled {
                    TEXT
                } else {
                    TEXT.gamma_multiply(0.35)
                };
                let resp = if enabled {
                    icon_hit(ui, er, if forward { "next_ep" } else { "prev_ep" })
                } else {
                    ui.interact(er, ui.scope_id().with(("ep", forward)), Sense::hover())
                };
                draw_episode_skip(ui.painter(), er.center(), forward, color);
                if let Some(t) = target {
                    let label = [t.episode_label(), t.Name.clone()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let resp = resp.on_hover_text(format!(
                        "{} {label}",
                        if forward {
                            "Tập sau:"
                        } else {
                            "Tập trước:"
                        }
                    ));
                    if resp.clicked() {
                        action = Some(PlayerAction::Play(t));
                    }
                }
            }
        }

        // --- Thanh tua
        self.seek_row(ui, rect);

        // --- Thẻ định dạng + độ tuổi
        let info_y = rect.bottom() - 34.0;
        let mut ix = rect.left() + PAD;
        let res = if self.info.width >= 6400 || self.info.height >= 4000 {
            Some(("8K", Color32::from_rgb(255, 159, 10)))
        } else if self.info.width >= 3200 || self.info.height >= 2000 {
            Some(("4K", Color32::from_rgb(255, 214, 10)))
        } else {
            None
        };
        if let Some((t, col)) = res {
            ix = info_tag(ui, pos2(ix, info_y), t, col, Align2::LEFT_CENTER).right() + 6.0;
        }
        if self.info.hdr {
            ix = info_tag(
                ui,
                pos2(ix, info_y),
                "HDR",
                Color32::from_rgb(100, 210, 255),
                Align2::LEFT_CENTER,
            )
            .right()
                + 6.0;
        }
        let format = [
            self.info.codec.as_deref().map(codec_name),
            self.info.fps.map(fps_label),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        if !format.is_empty() {
            ui.painter().text(
                pos2(ix, info_y),
                Align2::LEFT_CENTER,
                format,
                font_bold(14.0),
                glass(185),
            );
        }
        if let Some(rating) = &self.rating {
            info_tag(
                ui,
                pos2(rect.right() - PAD, info_y),
                rating,
                TEXT,
                Align2::RIGHT_CENTER,
            );
        }
        action
    }

    fn seek_row(&mut self, ui: &mut Ui, rect: Rect) {
        let y = rect.bottom() - 72.0;
        let dur = self.player.duration().unwrap_or(0.0).max(0.0);
        let pos = self.shown_position();
        let tf = font(13.5);
        let label_w = ui
            .fonts_mut(|f| f.layout_no_wrap("-00:00:00".into(), tf.clone(), TEXT))
            .size()
            .x;
        let left = rect.left() + PAD;
        let right = rect.right() - PAD;
        ui.painter().text(
            pos2(left, y),
            Align2::LEFT_CENTER,
            clock(pos),
            tf.clone(),
            glass(220),
        );
        let total = if self.show_remaining {
            format!("-{}", clock((dur - pos).max(0.0)))
        } else {
            clock(dur)
        };
        let tr = Rect::from_min_max(pos2(right - label_w, y - 10.0), pos2(right, y + 10.0));
        let tresp = ui.interact(tr, ui.scope_id().with("total"), Sense::click());
        if tresp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if tresp.clicked() {
            self.show_remaining = !self.show_remaining;
        }
        ui.painter()
            .text(pos2(right, y), Align2::RIGHT_CENTER, total, tf, glass(220));

        let bar = Rect::from_min_max(
            pos2(left + label_w + 18.0, y - 14.0),
            pos2(right - label_w - 18.0, y + 14.0),
        );
        let resp = ui.interact(bar, ui.scope_id().with("seekbar"), Sense::click_and_drag());
        let t = hover_t(ui, &resp);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let frac_at = |p: Pos2| ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64;
        if dur > 0.0 {
            if (resp.dragged() || resp.is_pointer_button_down_on())
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.scrub = Some(frac_at(p) * dur);
                self.poke();
            }
            if (resp.drag_stopped() || resp.clicked())
                && let Some(s) = self.scrub.take()
            {
                self.seek_to(s);
            }
        }
        let shown = self.scrub.unwrap_or(pos);
        let frac = if dur > 0.0 {
            (shown / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let h = if self.scrub.is_some() {
            8.0
        } else {
            4.0 + 2.0 * t
        };
        let track = Rect::from_center_size(bar.center(), vec2(bar.width(), h));
        ui.painter().rect_filled(track, h / 2.0, glass(75));
        let fill = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * frac, track.bottom()),
        );
        ui.painter().rect_filled(fill, h / 2.0, RED);
        if t > 0.0 || self.scrub.is_some() {
            let k = if self.scrub.is_some() { 1.0 } else { t };
            ui.painter()
                .circle_filled(pos2(fill.right(), track.center().y), 7.0 * k, TEXT);
        }
        // Thời điểm dưới con trỏ.
        if dur > 0.0
            && let Some(p) = resp
                .hover_pos()
                .or(self.scrub.and(resp.interact_pointer_pos()))
        {
            let at = self.scrub.unwrap_or(frac_at(p) * dur);
            let g = ui.fonts_mut(|f| f.layout_no_wrap(clock(at), font_bold(13.0), TEXT));
            let bx = p.x.clamp(bar.left() + 30.0, bar.right() - 30.0);
            let b = Rect::from_center_size(pos2(bx, y - 30.0), g.size() + vec2(16.0, 8.0));
            ui.painter()
                .rect_filled(b, 6, Color32::from_black_alpha(200));
            ui.painter().galley(b.center() - g.size() / 2.0, g, TEXT);
        }
    }

    /// Menu thả xuống dưới icon đang mở (+ menu con bên trái). Bấm ra ngoài để đóng.
    fn menus(&mut self, ctx: &egui::Context) -> Option<PlayerAction> {
        let menu = self.menu?;
        let idx = match menu {
            Menu::Subs => 0,
            Menu::Audio => 1,
            Menu::Source => 2,
            Menu::Speed => self.menu_buttons.len().saturating_sub(1),
        };
        let anchor = *self.menu_buttons.get(idx)?;
        let pos = pos2(anchor.right() + 10.0, anchor.bottom() + 10.0);
        let mut action = None;
        let mut nav_row: Option<Rect> = None;
        let mut close = false;

        let main = menu_area(
            ctx,
            "player_menu",
            pos,
            Align2::RIGHT_TOP,
            290.0,
            |ui| match menu {
                Menu::Subs => {
                    menu_header(ui, "Phụ đề");
                    let subs: Vec<Track> = self
                        .tracks
                        .iter()
                        .filter(|t| t.kind == "sub")
                        .cloned()
                        .collect();
                    if menu_check_row(ui, "Tắt", "", !subs.iter().any(|t| t.selected)).clicked() {
                        self.player.select_track("sub", None);
                        self.polled_at = None;
                    }
                    for t in &subs {
                        let r = menu_check_row(ui, &t.label, &t.detail, t.selected);
                        if t.selected && self.scroll_to_selected {
                            r.scroll_to_me(Some(egui::Align::Center));
                            self.scroll_to_selected = false;
                        }
                        if r.clicked() {
                            self.player.select_track("sub", Some(t.id));
                            self.polled_at = None;
                        }
                    }
                    menu_separator(ui);
                    if menu_nav_row(ui, draw_aa_icon, "Kiểu phụ đề", "", false, false).clicked()
                    {
                        self.subs_panel = true;
                        close = true;
                    }
                }
                Menu::Audio => {
                    menu_header(ui, "Âm thanh");
                    let audios: Vec<Track> = self
                        .tracks
                        .iter()
                        .filter(|t| t.kind == "audio")
                        .cloned()
                        .collect();
                    if audios.is_empty() {
                        menu_check_row(ui, "Không có track âm thanh", "", false);
                    }
                    for t in &audios {
                        let r = menu_check_row(ui, &t.label, &t.detail, t.selected);
                        if t.selected && self.scroll_to_selected {
                            r.scroll_to_me(Some(egui::Align::Center));
                            self.scroll_to_selected = false;
                        }
                        if r.clicked() {
                            self.player.select_track("audio", Some(t.id));
                            self.polled_at = None;
                        }
                    }
                    menu_separator(ui);
                    let vol = self.player.volume().round();
                    let r = menu_nav_row(
                        ui,
                        draw_speaker_icon,
                        &format!("Tăng âm: {vol}%"),
                        "",
                        self.submenu,
                        true,
                    );
                    if r.clicked() || r.hovered() {
                        self.submenu = true;
                    }
                    nav_row = Some(r.rect);
                }
                Menu::Speed => {
                    menu_header(ui, "Tốc độ phát");
                    let cur = self.player.speed();
                    for s in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                        let checked = self.frame_rate.is_none() && (cur - s).abs() < 0.001;
                        if menu_check_row(ui, &format!("{s}×"), "", checked).clicked() {
                            self.frame_rate = None;
                            self.player.set_speed(s);
                        }
                    }
                    if let Some(src) = self.info.fps {
                        menu_separator(ui);
                        let shown = fps_label(self.frame_rate.unwrap_or(src));
                        let r = menu_nav_row(
                            ui,
                            draw_film_icon,
                            "Tốc độ khung hình",
                            &shown,
                            self.submenu,
                            true,
                        );
                        if r.clicked() || r.hovered() {
                            self.submenu = true;
                        }
                        nav_row = Some(r.rect);
                    }
                }
                Menu::Source => {
                    menu_header(ui, "Nguồn phát");
                    let (sources, cur) = match self.player.session.lock() {
                        Ok(s) => (s.sources.clone(), s.source_id.clone()),
                        Err(_) => (Vec::new(), None),
                    };
                    for (i, s) in sources.iter().enumerate() {
                        let name = s
                            .Name
                            .clone()
                            .filter(|n| !n.is_empty())
                            .unwrap_or(format!("Nguồn {}", i + 1));
                        let container = s
                            .Container
                            .as_deref()
                            .and_then(|c| c.split(',').next())
                            .unwrap_or("")
                            .to_uppercase();
                        let selected = cur.as_ref() == Some(&s.Id);
                        if menu_check_row(ui, &name, &container, selected).clicked() && !selected {
                            let pos = self.player.position().unwrap_or(0.0);
                            action = Some(PlayerAction::SwitchSource {
                                item: self.player.item.clone(),
                                source_id: s.Id.clone(),
                                ticks: (pos * 10_000_000.0) as i64,
                            });
                            close = true;
                        }
                    }
                }
            },
        );

        let mut sub_rect = None;
        if self.submenu
            && let Some(row) = nav_row
        {
            let at = pos2(main.left() - 8.0, row.center().y);
            sub_rect = Some(menu_area(
                ctx,
                "player_submenu",
                at,
                Align2::RIGHT_CENTER,
                170.0,
                |ui| match menu {
                    Menu::Audio => {
                        let vol = self.player.volume().round();
                        for v in [100.0, 125.0, 150.0, 175.0, 200.0, 250.0, 300.0] {
                            if menu_check_row(ui, &format!("{v}%"), "", (vol - v).abs() < 0.5)
                                .clicked()
                            {
                                self.player.set_volume(v);
                            }
                        }
                    }
                    Menu::Speed => {
                        let src = self.info.fps.unwrap_or(24.0);
                        let cur = self.frame_rate.unwrap_or(src);
                        for fps in [23.976, 24.0, 25.0, 29.97, 30.0] {
                            let k = fps / src;
                            let detail = if (k - 1.0).abs() < 0.005 {
                                "Gốc".to_string()
                            } else {
                                format!("{k:.2}×")
                            };
                            if menu_check_row(
                                ui,
                                &fps_label(fps),
                                &detail,
                                (cur - fps).abs() < 0.001,
                            )
                            .clicked()
                            {
                                self.frame_rate = ((fps - src).abs() >= 0.001).then_some(fps);
                                self.player.set_speed(fps / src);
                            }
                        }
                    }
                    _ => {}
                },
            ));
        }
        // Rời hàng mở menu con và không vào menu con → đóng menu con.
        if self.submenu
            && let (Some(row), Some(p)) = (nav_row, ctx.input(|i| i.pointer.hover_pos()))
        {
            let in_sub = sub_rect.is_some_and(|r| r.expand(8.0).contains(p));
            if main.contains(p) && !row.contains(p) && !in_sub {
                self.submenu = false;
            }
        }

        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !main.contains(p)
                        && !sub_rect.is_some_and(|r| r.contains(p))
                        && !self.menu_buttons.iter().any(|b| b.contains(p))
                })
        });
        if close || clicked_outside {
            self.menu = None;
            self.submenu = false;
        }
        if !matches!(menu, Menu::Subs | Menu::Audio) {
            self.scroll_to_selected = false;
        }
        self.poke();
        action
    }

    /// Bảng chỉnh kiểu phụ đề bên phải (port `SubtitleStyleEditor.swift`), áp dụng ngay lên video.
    fn subtitle_panel(&mut self, ctx: &egui::Context, rect: Rect) {
        let width = 380.0_f32.min(rect.width() * 0.5);
        let panel = Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max);
        let mut style = self.style.clone();
        let mut close = false;
        egui::Area::new(egui::Id::unique("subtitle_panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(panel.min)
            .show(ctx, |ui| {
                ui.set_min_size(panel.size());
                ui.set_max_size(panel.size());
                ui.painter().rect_filled(
                    panel,
                    0,
                    Color32::from_rgba_unmultiplied(18, 18, 22, 244),
                );
                ui.painter().line_segment(
                    [panel.left_top(), panel.left_bottom()],
                    Stroke::new(1.0, glass(24)),
                );
                let inner = panel.shrink2(vec2(22.0, 0.0));
                let mut ui = ui.new_child(UiBuilder::new().max_rect(inner));
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Kiểu phụ đề")
                            .font(font_bold(19.0))
                            .color(TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::ui::widgets::icon_button(ui, "×", 30.0, true).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(14.0);
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(&mut ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        subtitle_preview(ui, &style);
                        ui.add_space(14.0);

                        panel_section(ui, "CHỮ");
                        font_row(ui, &mut style.font);
                        slider_row(ui, "Cỡ chữ", &mut style.size, 24.0..=80.0, 0);
                        toggle_row(ui, "Chữ đậm", &mut style.bold);
                        color_row(ui, "Màu chữ", &mut style.text_color);
                        slider_row(ui, "Vị trí (cách đáy)", &mut style.margin_y, 0.0..=150.0, 0);

                        panel_section(ui, "VIỀN & BÓNG");
                        ui.add_enabled_ui(!style.box_bg, |ui| {
                            slider_row(ui, "Viền", &mut style.border_size, 0.0..=6.0, 1);
                            color_row(ui, "Màu viền", &mut style.border_color);
                            slider_row(ui, "Bóng", &mut style.shadow_offset, 0.0..=5.0, 1);
                            color_row(ui, "Màu bóng", &mut style.shadow_color);
                        });

                        panel_section(ui, "NỀN");
                        toggle_row(ui, "Nền sau chữ", &mut style.box_bg);
                        ui.add_enabled_ui(style.box_bg, |ui| {
                            color_row(ui, "Màu nền", &mut style.box_color);
                        });

                        ui.add_space(18.0);
                        if crate::ui::widgets::text_link(ui, "Khôi phục mặc định") {
                            style = SubtitleStyle::default();
                        }
                        ui.add_space(24.0);
                    });
            });
        if style != self.style {
            self.player.apply_style(&style);
            style.save();
            self.style = style;
        }
        if close {
            self.subs_panel = false;
        }
    }

    fn hud_ui(&mut self, ui: &mut Ui, rect: Rect) {
        let Some((msg, at)) = &self.hud else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 1.2 {
            self.hud = None;
            return;
        }
        let a = ((1.2 - age) / 0.3).clamp(0.0, 1.0);
        let g = ui.fonts_mut(|f| f.layout_no_wrap(msg.clone(), font_bold(16.0), TEXT));
        let b = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 110.0),
            g.size() + vec2(32.0, 16.0),
        );
        ui.painter()
            .rect_filled(b, 12, Color32::from_black_alpha((170.0 * a) as u8));
        ui.painter()
            .galley(b.center() - g.size() / 2.0, g, TEXT.gamma_multiply(a));
        ui.ctx().request_repaint();
    }
}

// ---------------------------------------------------------------- helpers

/// Vùng bấm tròn cho icon; nền glass khi hover.
fn icon_hit(ui: &mut Ui, rect: Rect, id: &str) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("player_btn", id)), Sense::click());
    let t = hover_t(ui, &resp);
    if t > 0.0 {
        ui.painter()
            .circle_filled(rect.center(), rect.width() / 2.0, glass((30.0 * t) as u8));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn text_clipped(ui: &Ui, pos: Pos2, text: &str, font: egui::FontId, color: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(40.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter()
        .galley(pos2(pos.x, pos.y - g.size().y / 2.0), g, color);
}

/// Chip chữ đậm nghiêng (4K / HDR / độ tuổi), như `InfoTag` bên iOS.
fn info_tag(ui: &Ui, anchor: Pos2, text: &str, color: Color32, align: Align2) -> Rect {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font_bold(17.0),
            color,
            italics: true,
            ..Default::default()
        },
    );
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let size = g.size() + vec2(12.0, 2.0);
    let r = align.anchor_size(anchor, size);
    ui.painter()
        .rect_filled(r, 4, Color32::from_black_alpha(115));
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    r
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as i64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn codec_name(c: &str) -> String {
    match c.to_lowercase().as_str() {
        "h264" | "avc" => "H.264".into(),
        "hevc" | "h265" => "HEVC".into(),
        "mpeg2video" => "MPEG-2".into(),
        other => other.to_uppercase(),
    }
}

/// "24 fps", "23.976 fps" (tối đa 3 chữ số thập phân, bỏ số 0 thừa).
fn fps_label(fps: f64) -> String {
    let s = format!("{fps:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} fps")
}

// ---------------------------------------------------------------- icon vẽ bằng path

fn draw_chevron_left(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    p.line(
        vec![
            c + vec2(s * 0.5, -s),
            c + vec2(-s * 0.5, 0.0),
            c + vec2(s * 0.5, s),
        ],
        Stroke::new(2.6, color),
    );
}

fn draw_play(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + vec2(s * 0.15, 0.0);
    let pts = vec![
        c + vec2(-s * 0.75, -s),
        c + vec2(-s * 0.75, s),
        c + vec2(s * 0.95, 0.0),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::new(3.0, color)));
}

fn draw_pause(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    for dx in [-s * 0.42, s * 0.42] {
        let r = Rect::from_center_size(c + vec2(dx, 0.0), vec2(s * 0.42, s * 1.9));
        p.rect_filled(r, 3, color);
    }
}

/// Vòng tròn có mũi tên + số "10" (gobackward.10 / goforward.10).
fn draw_skip_icon(p: &egui::Painter, c: Pos2, forward: bool, color: Color32) {
    let r = 15.0;
    let stroke = Stroke::new(2.0, color);
    // Cung ~300°, chừa khe ở đỉnh nơi đặt mũi tên.
    let dir = if forward { 1.0 } else { -1.0 };
    let start = -std::f32::consts::FRAC_PI_2 + dir * 0.35;
    let n = 40;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = start + dir * (i as f32 / n as f32) * (std::f32::consts::TAU - 0.9);
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    p.line(pts, stroke);
    // Mũi tên ở đầu cung (đỉnh), chỉ theo chiều quay.
    let tip = c + vec2(dir * 4.0, -r);
    let back = -dir;
    p.add(Shape::convex_polygon(
        vec![
            tip + vec2(dir * 3.0, 0.0),
            tip + vec2(back * 4.0, -4.5),
            tip + vec2(back * 4.0, 4.5),
        ],
        color,
        Stroke::NONE,
    ));
    p.text(
        c + vec2(0.0, 1.0),
        Align2::CENTER_CENTER,
        "10",
        font_bold(12.5),
        color,
    );
}

/// ⏮ / ⏭: tam giác + vạch.
fn draw_episode_skip(p: &egui::Painter, c: Pos2, forward: bool, color: Color32) {
    let d = if forward { 1.0 } else { -1.0 };
    let s = 11.0;
    p.add(Shape::convex_polygon(
        vec![
            c + vec2(-d * s * 0.8, -s),
            c + vec2(d * s * 0.7, 0.0),
            c + vec2(-d * s * 0.8, s),
        ],
        color,
        Stroke::NONE,
    ));
    let bar = Rect::from_center_size(c + vec2(d * s * 0.95, 0.0), vec2(3.5, s * 2.0));
    p.rect_filled(bar, 1, color);
}

/// Bong bóng hội thoại có 2 dòng chữ.
fn draw_subtitles_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let r = Rect::from_center_size(c + vec2(0.0, -1.5), vec2(22.0, 16.0));
    p.rect_stroke(r, 4, stroke, egui::StrokeKind::Middle);
    p.line(
        vec![
            pos2(r.left() + 5.0, r.bottom()),
            pos2(r.left() + 5.0, r.bottom() + 4.5),
            pos2(r.left() + 10.0, r.bottom()),
        ],
        stroke,
    );
    let l = Stroke::new(1.8, color);
    p.line_segment(
        [
            pos2(r.left() + 5.0, r.center().y - 2.5),
            pos2(r.right() - 5.0, r.center().y - 2.5),
        ],
        l,
    );
    p.line_segment(
        [
            pos2(r.left() + 5.0, r.center().y + 2.5),
            pos2(r.right() - 9.0, r.center().y + 2.5),
        ],
        l,
    );
}

/// Dạng sóng âm: các vạch dọc cao thấp.
fn draw_waveform_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let hs = [6.0, 12.0, 18.0, 22.0, 18.0, 12.0, 6.0];
    for (i, h) in hs.iter().enumerate() {
        let x = c.x + (i as f32 - 3.0) * 3.6;
        p.line_segment(
            [pos2(x, c.y - h / 2.0), pos2(x, c.y + h / 2.0)],
            Stroke::new(1.8, color),
        );
    }
}

/// Đồng hồ tốc độ: cung + kim.
fn draw_gauge_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = 10.5;
    let stroke = Stroke::new(1.8, color);
    p.circle_stroke(c, r, stroke);
    for i in 0..5 {
        let a = std::f32::consts::PI * (0.85 + 0.325 * i as f32);
        let d = vec2(a.cos(), a.sin());
        p.line_segment(
            [c + d * (r - 3.5), c + d * (r - 1.5)],
            Stroke::new(1.5, color),
        );
    }
    let a = -std::f32::consts::FRAC_PI_4;
    p.line_segment(
        [c, c + vec2(a.cos(), a.sin()) * (r - 3.0)],
        Stroke::new(2.0, color),
    );
    p.circle_filled(c, 2.0, color);
}

/// Nguồn phát: hai khung chồng nhau.
fn draw_sources_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let front = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(18.0, 15.0));
    p.rect_stroke(front, 3, stroke, egui::StrokeKind::Middle);
    p.line_segment(
        [
            pos2(front.left() + 2.5, front.top() - 3.5),
            pos2(front.right() - 2.5, front.top() - 3.5),
        ],
        stroke,
    );
    p.line_segment(
        [
            pos2(front.left() + 5.0, front.top() - 7.0),
            pos2(front.right() - 5.0, front.top() - 7.0),
        ],
        stroke,
    );
}

fn draw_aa_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    p.text(c, Align2::CENTER_CENTER, "Aa", font_bold(14.0), color);
}

fn draw_speaker_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let c = c - vec2(3.0, 0.0);
    p.add(Shape::convex_polygon(
        vec![
            c + vec2(-6.0, -3.0),
            c + vec2(-2.0, -3.0),
            c + vec2(3.0, -7.0),
            c + vec2(3.0, 7.0),
            c + vec2(-2.0, 3.0),
            c + vec2(-6.0, 3.0),
        ],
        color,
        Stroke::NONE,
    ));
    for r in [5.5_f32, 9.0] {
        let pts: Vec<Pos2> = (0..=12)
            .map(|i| {
                let a = -0.8 + 1.6 * i as f32 / 12.0;
                c + vec2(3.0 + a.cos() * r, a.sin() * r)
            })
            .collect();
        p.line(pts, Stroke::new(1.5, color));
    }
}

fn draw_film_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, vec2(18.0, 14.0));
    p.rect_stroke(r, 2, Stroke::new(1.6, color), egui::StrokeKind::Middle);
    for x in [r.left() + 4.0, r.right() - 4.0] {
        p.line_segment(
            [pos2(x, r.top()), pos2(x, r.bottom())],
            Stroke::new(1.4, color),
        );
    }
    p.line_segment(
        [pos2(r.left(), c.y), pos2(r.left() + 4.0, c.y)],
        Stroke::new(1.4, color),
    );
    p.line_segment(
        [pos2(r.right() - 4.0, c.y), pos2(r.right(), c.y)],
        Stroke::new(1.4, color),
    );
}

// ---------------------------------------------------------------- menu

/// Khung menu nổi kiểu kính tối, trả vùng đã vẽ.
fn menu_area(
    ctx: &egui::Context,
    id: &'static str,
    pos: Pos2,
    pivot: Align2,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    let screen = ctx.content_rect();
    // Menu dài (nhiều phụ đề) → cuộn trong khung, không tràn khỏi màn hình.
    let max_h = if pivot.y() == egui::Align::Min {
        screen.bottom() - pos.y - 24.0
    } else {
        screen.height() - 48.0
    }
    .max(160.0);
    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(30, 30, 34, 242))
                .corner_radius(14)
                .stroke(Stroke::new(1.0, glass(26)))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(150),
                })
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.set_width(width);
                    // Chiều cao nội dung frame trước (frame đầu chưa biết → mở tối đa).
                    let key = egui::Id::unique(id).with("content_h");
                    let limit = max_h - 12.0;
                    let h = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(limit).min(limit);
                    let out = egui::ScrollArea::vertical()
                        .max_height(limit)
                        .min_scrolled_height(h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            add(ui);
                        });
                    let content = out.content_size.y;
                    ui.data_mut(|d| d.insert_temp(key, content));
                    if (content.min(limit) - h).abs() > 0.5 {
                        ui.ctx().request_repaint();
                    }
                });
        })
        .response
        .rect
}

fn menu_header(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 12.0, r.center().y + 1.0),
        Align2::LEFT_CENTER,
        text,
        font_bold(12.5),
        MUTED,
    );
}

fn menu_separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        (r.left() + 10.0)..=(r.right() - 10.0),
        r.center().y,
        Stroke::new(1.0, glass(28)),
    );
}

fn draw_check(p: &egui::Painter, c: Pos2, color: Color32) {
    p.line(
        vec![
            c + vec2(-5.0, 0.0),
            c + vec2(-1.5, 3.8),
            c + vec2(5.5, -4.5),
        ],
        Stroke::new(2.0, color),
    );
}

/// Hàng có dấu ✓ đỏ khi chọn, tiêu đề và dòng phụ (codec…).
fn menu_check_row(ui: &mut Ui, title: &str, detail: &str, checked: bool) -> Response {
    let h = if detail.is_empty() { 34.0 } else { 48.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let t = hover_t(ui, &resp);
    if t > 0.0 {
        ui.painter().rect_filled(r, 8, glass((18.0 * t) as u8));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if checked {
        draw_check(ui.painter(), pos2(r.left() + 18.0, r.center().y), RED);
    }
    let x = r.left() + 36.0;
    let max_w = r.right() - x - 10.0;
    if detail.is_empty() {
        text_clipped(ui, pos2(x, r.center().y), title, font(15.0), TEXT, max_w);
    } else {
        text_clipped(
            ui,
            pos2(x, r.center().y - 8.0),
            title,
            font(15.0),
            TEXT,
            max_w,
        );
        text_clipped(
            ui,
            pos2(x, r.center().y + 11.0),
            detail,
            font(12.0),
            MUTED,
            max_w,
        );
    }
    resp
}

/// Hàng có icon + chevron › (mở menu con hoặc bảng); nền đỏ khi đang mở.
fn menu_nav_row(
    ui: &mut Ui,
    icon: fn(&egui::Painter, Pos2, Color32),
    title: &str,
    detail: &str,
    active: bool,
    chevron: bool,
) -> Response {
    let h = if detail.is_empty() { 38.0 } else { 48.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let t = hover_t(ui, &resp);
    if active {
        ui.painter().rect_filled(r, 8, RED.gamma_multiply(0.85));
    } else if t > 0.0 {
        ui.painter().rect_filled(r, 8, glass((18.0 * t) as u8));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    icon(
        ui.painter(),
        pos2(r.left() + 19.0, r.center().y),
        if active { TEXT } else { RED },
    );
    let x = r.left() + 40.0;
    let max_w = r.right() - x - 30.0;
    if detail.is_empty() {
        text_clipped(
            ui,
            pos2(x, r.center().y),
            title,
            font_bold(15.0),
            TEXT,
            max_w,
        );
    } else {
        text_clipped(
            ui,
            pos2(x, r.center().y - 8.0),
            title,
            font_bold(15.0),
            TEXT,
            max_w,
        );
        text_clipped(
            ui,
            pos2(x, r.center().y + 11.0),
            detail,
            font(12.0),
            glass(200),
            max_w,
        );
    }
    if chevron {
        let c = pos2(r.right() - 16.0, r.center().y);
        ui.painter().line(
            vec![
                c + vec2(-2.5, -5.0),
                c + vec2(2.5, 0.0),
                c + vec2(-2.5, 5.0),
            ],
            Stroke::new(2.0, TEXT),
        );
    }
    resp
}

// ---------------------------------------------------------------- bảng kiểu phụ đề

fn subtitle_preview(ui: &mut Ui, s: &SubtitleStyle) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
    let mut clip = ui.painter().clone();
    clip.set_clip_rect(r);
    clip.rect_filled(r, 10, Color32::from_gray(40));
    vgradient(
        ui,
        r,
        &[(0.0, Color32::from_gray(96)), (1.0, Color32::from_gray(14))],
    );
    let text = "Xin chào! Hello subtitles";
    let size = (s.size * 0.42) as f32;
    let fid = if s.bold { font_bold(size) } else { font(size) };
    let color = settings::parse_color(&s.text_color);
    let g = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), fid.clone(), color));
    let at = pos2(
        r.center().x - g.size().x / 2.0,
        r.bottom() - 14.0 - (s.margin_y as f32) * 0.25 - g.size().y,
    );
    if s.box_bg {
        clip.rect_filled(
            Rect::from_min_size(at - vec2(6.0, 1.0), g.size() + vec2(12.0, 2.0)),
            2,
            settings::parse_color(&s.box_color),
        );
    } else {
        let shadow = s.shadow_offset as f32 * 0.8;
        if shadow > 0.0 {
            let sc = settings::parse_color(&s.shadow_color);
            clip.text(
                at + vec2(shadow, shadow),
                Align2::LEFT_TOP,
                text,
                fid.clone(),
                sc,
            );
        }
        let b = s.border_size as f32 * 0.45;
        if b > 0.0 {
            let bc = settings::parse_color(&s.border_color);
            for i in 0..12 {
                let a = std::f32::consts::TAU * i as f32 / 12.0;
                clip.text(
                    at + vec2(a.cos(), a.sin()) * b,
                    Align2::LEFT_TOP,
                    text,
                    fid.clone(),
                    bc,
                );
            }
        }
    }
    clip.galley(at, g, color);
}

fn panel_section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(
        egui::RichText::new(title)
            .font(font_bold(12.0))
            .color(MUTED),
    );
    ui.add_space(2.0);
}

fn row_label(ui: &Ui, r: Rect, text: &str) {
    ui.painter().text(
        pos2(r.left(), r.center().y),
        Align2::LEFT_CENTER,
        text,
        font(14.5),
        if ui.is_enabled() { TEXT } else { MUTED },
    );
}

fn slider_row(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    decimals: usize,
) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    row_label(ui, r, label);
    ui.painter().text(
        pos2(r.right(), r.center().y),
        Align2::RIGHT_CENTER,
        format!("{:.*}", decimals, *v),
        font(14.0),
        MUTED,
    );
    let (bar, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click_and_drag());
    let track = Rect::from_center_size(bar.center(), vec2(w - 16.0, 4.0));
    let (lo, hi) = (*range.start(), *range.end());
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
    {
        let f = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
        let step = 10f64.powi(-(decimals as i32));
        *v = ((lo + f * (hi - lo)) / step).round() * step;
    }
    if resp.hovered() && ui.is_enabled() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let f = ((*v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let accent = if ui.is_enabled() { RED } else { MUTED };
    ui.painter().rect_filled(track, 2, glass(50));
    ui.painter().rect_filled(
        Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * f, track.bottom()),
        ),
        2,
        accent,
    );
    let knob = pos2(track.left() + track.width() * f, track.center().y);
    ui.painter()
        .circle_filled(knob, 9.0, if ui.is_enabled() { TEXT } else { MUTED });
    ui.add_space(4.0);
}

fn toggle_row(ui: &mut Ui, label: &str, v: &mut bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    row_label(ui, r, label);
    if resp.clicked() {
        *v = !*v;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("on"), *v, 0.15);
    let sw = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(40.0, 22.0));
    ui.painter()
        .rect_filled(sw, 11, glass(40).lerp_to_gamma(RED, t));
    let x = egui::lerp(sw.left() + 11.0..=sw.right() - 11.0, t);
    ui.painter()
        .circle_filled(pos2(x, sw.center().y), 8.5, TEXT);
}

fn color_row(ui: &mut Ui, label: &str, hex: &mut String) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    row_label(ui, r, label);
    let mut c = settings::parse_color(hex);
    let btn = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(44.0, 22.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(btn));
    child.spacing_mut().interact_size = btn.size();
    let resp = egui::color_picker::color_edit_button_srgba(
        &mut child,
        &mut c,
        egui::color_picker::Alpha::OnlyBlend,
    );
    // Color32 premultiplied → khứ hồi hex lệch nhẹ; chỉ ghi khi người dùng đổi.
    if resp.changed() {
        *hex = settings::color_hex(c);
    }
}

fn font_row(ui: &mut Ui, font_name: &mut String) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    row_label(ui, r, "Phông chữ");
    let shown = if font_name.is_empty() {
        "Mặc định"
    } else {
        font_name.as_str()
    }
    .to_string();
    let area = Rect::from_min_max(
        pos2(r.right() - 180.0, r.top() + 3.0),
        pos2(r.right(), r.bottom() - 3.0),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    egui::ComboBox::from_id_salt("sub_font")
        .selected_text(shown)
        .width(180.0)
        .show_ui(&mut child, |ui| {
            for f in settings::FONTS {
                let label = if f.is_empty() { "Mặc định" } else { f };
                ui.selectable_value(font_name, f.to_string(), label);
            }
        });
}
