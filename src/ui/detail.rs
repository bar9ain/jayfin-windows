//! Trang chi tiết phim / series (port `ItemDetailModel` + `ItemDetailView`).

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2};

use crate::jellyfin::{BaseItem, Client, MediaSourceInfo};
use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::Action;
use crate::ui::home::title_or_logo;
use crate::ui::widgets::{self, Btn, Fit};

struct SeriesData {
    seasons: Vec<BaseItem>,
    next_up: Option<BaseItem>,
}

pub struct DetailScreen {
    item: BaseItem,
    loaded: bool,
    pending: Option<Task<(BaseItem, Option<SeriesData>)>>,
    error: Option<String>,
    series: Option<SeriesData>,
    season: Option<String>,
    episodes: Vec<BaseItem>,
    episodes_pending: Option<Task<Vec<BaseItem>>>,
}

impl DetailScreen {
    pub fn new(item: BaseItem) -> Self {
        Self {
            item,
            loaded: false,
            pending: None,
            error: None,
            series: None,
            season: None,
            episodes: Vec::new(),
            episodes_pending: None,
        }
    }

    /// Tải lại (sau khi xem xong để cập nhật tiến độ).
    pub fn refresh(&mut self) {
        self.loaded = false;
    }

    fn load(&mut self, ctx: &egui::Context, client: &Client) {
        let c = client.clone();
        let id = self.item.Id.clone();
        let is_series = self.item.is_series();
        self.pending = Some(Task::spawn(ctx, move || {
            let item = c.item(&id)?;
            let series = if is_series || item.is_series() {
                let c2 = c.clone();
                let id2 = id.clone();
                let next = std::thread::spawn(move || c2.next_up(&id2).ok().flatten());
                let seasons = c.seasons(&id)?;
                Some(SeriesData {
                    seasons,
                    next_up: next.join().ok().flatten(),
                })
            } else {
                None
            };
            Ok((item, series))
        }));
        self.loaded = true;
    }

    fn load_episodes(&mut self, ctx: &egui::Context, client: &Client, season_id: String) {
        let c = client.clone();
        let series_id = self.item.Id.clone();
        self.season = Some(season_id.clone());
        self.episodes_pending = Some(Task::spawn(ctx, move || c.episodes(&series_id, &season_id)));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, client: &Client) -> Action {
        if !self.loaded {
            self.load(ui.ctx(), client);
        }
        match task::take(&mut self.pending) {
            Some(Ok((item, series))) => {
                self.item = item;
                if let Some(s) = &series {
                    // Mở mùa của tập "xem tiếp", không thì mùa đầu tiên.
                    let season = self
                        .season
                        .clone()
                        .or_else(|| s.next_up.as_ref().and_then(|e| e.SeasonId.clone()))
                        .or_else(|| s.seasons.first().map(|x| x.Id.clone()));
                    if let Some(season) = season {
                        self.load_episodes(ui.ctx(), client, season);
                    }
                }
                self.series = series;
                self.error = None;
            }
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        match task::take(&mut self.episodes_pending) {
            Some(Ok(eps)) => self.episodes = eps,
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }

        let mut action = Action::None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.header(ui, client, &mut action);
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: PAGE_X as i8,
                        right: PAGE_X as i8,
                        top: 28,
                        bottom: 40,
                    })
                    .show(ui, |ui| {
                        if let Some(err) = &self.error {
                            widgets::error_text(ui, err);
                            ui.add_space(12.0);
                        }
                        if self.pending.is_some() {
                            widgets::center_spinner(ui);
                        } else if self.series.is_some() {
                            self.seasons_ui(ui, client, &mut action);
                        } else {
                            info_ui(ui, &self.item);
                        }
                    });
            });
        action
    }

    fn header(&self, ui: &mut egui::Ui, client: &Client, action: &mut Action) {
        let item = &self.item;
        let width = ui.available_width();
        let height = (width * 0.52).clamp(460.0, 720.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        widgets::paint_image(ui, rect, item.backdrop_url(client, 1920).as_deref(), 0, Fit::Cover);
        widgets::backdrop_scrim(ui, rect);

        let content_w = (width * 0.46).clamp(400.0, 680.0);
        let content = Rect::from_min_max(
            pos2(rect.left() + PAGE_X, rect.top() + TOP_BAR_H + 20.0),
            pos2(rect.left() + PAGE_X + content_w, rect.bottom() - 24.0),
        );
        widgets::overlay(
            ui,
            UiBuilder::new()
                .max_rect(content)
                .layout(Layout::bottom_up(Align::Min)),
            |ui| {
                // Từ dưới lên: nút → overview → thể loại → meta → logo/tiêu đề.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (label, target, start) = self.play_target();
                    let enabled = target.as_ref().is_some_and(|t| t.can_play());
                    if widgets::button(ui, Btn::Primary, &label, true, enabled) {
                        if let Some(t) = target {
                            *action = Action::Play {
                                item: t,
                                start_ticks: start,
                            };
                        }
                    }
                    let resumable = !item.is_series()
                        && item
                            .UserData
                            .as_ref()
                            .and_then(|u| u.PlaybackPositionTicks)
                            .is_some_and(|t| t > 0);
                    if resumable && widgets::button(ui, Btn::Glass, "Xem từ đầu", false, true)
                    {
                        *action = Action::Play {
                            item: item.clone(),
                            start_ticks: Some(0),
                        };
                    }
                    if let Some(left) = (!item.is_series())
                        .then(|| widgets::remaining(item))
                        .flatten()
                    {
                        ui.label(RichText::new(left).size(13.5).color(MUTED));
                    }
                });
                ui.add_space(22.0);
                if let Some(ov) = item.Overview.as_ref().filter(|o| !o.is_empty()) {
                    widgets::clamp_label(ui, ov, font(15.0), TEXT_2, 4);
                    ui.add_space(14.0);
                }
                if let Some(genres) = item.Genres.as_ref().filter(|g| !g.is_empty()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for g in genres.iter().take(5) {
                            widgets::chip(ui, g);
                        }
                    });
                    ui.add_space(12.0);
                }
                widgets::meta_row(ui, item, 14.5);
                ui.add_space(14.0);
                if item.Name.is_some() || item.logo_url(client, 900).is_some() {
                    title_or_logo(ui, client, item, vec2(content_w.min(480.0), 160.0), 46.0);
                }
            },
        );
    }

    /// Nhãn nút Play, item sẽ phát, vị trí bắt đầu (None = tiếp tục).
    fn play_target(&self) -> (String, Option<BaseItem>, Option<i64>) {
        let item = &self.item;
        if let Some(s) = &self.series {
            return match &s.next_up {
                Some(ep) => {
                    let resuming = ep
                        .UserData
                        .as_ref()
                        .and_then(|u| u.PlaybackPositionTicks)
                        .is_some_and(|t| t > 0);
                    let verb = if resuming { "Xem tiếp" } else { "Phát" };
                    let label = match ep.episode_label() {
                        Some(l) => format!("{verb} {l}"),
                        None => verb.to_string(),
                    };
                    (label, Some(ep.clone()), None)
                }
                None => ("Phát".into(), self.episodes.first().cloned(), Some(0)),
            };
        }
        if item.is_series() {
            return ("Phát".into(), None, None);
        }
        let resuming = item
            .UserData
            .as_ref()
            .and_then(|u| u.PlaybackPositionTicks)
            .is_some_and(|t| t > 0);
        (
            if resuming { "Xem tiếp" } else { "Phát" }.into(),
            Some(item.clone()),
            None,
        )
    }

    fn seasons_ui(&mut self, ui: &mut egui::Ui, client: &Client, action: &mut Action) {
        let Some(series) = &self.series else { return };
        let next_id = series.next_up.as_ref().map(|e| e.Id.clone());
        let mut pick: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for s in &series.seasons {
                let selected = self.season.as_deref() == Some(s.Id.as_str());
                if season_pill(ui, s.name(), selected) && !selected {
                    pick = Some(s.Id.clone());
                }
            }
        });
        if let Some(id) = pick {
            self.episodes.clear();
            self.load_episodes(ui.ctx(), client, id);
        }
        ui.add_space(20.0);
        if self.episodes_pending.is_some() {
            widgets::center_spinner(ui);
            return;
        }
        if self.episodes.is_empty() {
            ui.label(RichText::new("Mùa này chưa có tập nào.").color(MUTED));
        }
        for ep in &self.episodes {
            if episode_row(ui, client, ep, next_id.as_deref() == Some(ep.Id.as_str()))
                && ep.can_play()
            {
                *action = Action::Play {
                    item: ep.clone(),
                    start_ticks: None,
                };
            }
            ui.add_space(6.0);
        }
    }
}

fn season_pill(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let g = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font_bold(14.0), TEXT));
    let size = vec2(g.size().x + 32.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let t = widgets::hover_t(ui, &resp);
    let (fill, fg) = if selected {
        (TEXT, BG)
    } else {
        (glass((20.0 + 22.0 * t) as u8), TEXT_2)
    };
    ui.painter().rect_filled(rect, 18, fill);
    ui.painter()
        .galley_with_override_text_color(rect.center() - g.size() / 2.0, g, fg);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Một hàng tập phim: ảnh 16:9 bên trái, thông tin bên phải. Cả hàng bấm được.
fn episode_row(ui: &mut egui::Ui, client: &Client, ep: &BaseItem, is_next: bool) -> bool {
    let width = ui.available_width();
    let thumb_w = 260.0;
    let thumb_h = thumb_w * 9.0 / 16.0;
    let pad = 10.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, thumb_h + pad * 2.0), Sense::click());
    let t = widgets::hover_t(ui, &resp);
    if t > 0.0 || is_next {
        let a = if is_next { 18.0 + 14.0 * t } else { 16.0 * t };
        ui.painter().rect_filled(rect, RADIUS, glass(a as u8));
    }
    let thumb = Rect::from_min_size(rect.min + vec2(pad, pad), vec2(thumb_w, thumb_h));
    let url = ep
        .ImageTags
        .as_ref()
        .and_then(|tags| tags.get("Primary"))
        .map(|tag| client.image_url(&ep.Id, "Primary", Some(tag), Some(560)))
        .or_else(|| ep.backdrop_url(client, 560));
    widgets::paint_image(ui, thumb, url.as_deref(), 8, Fit::Cover);
    if let Some(p) = ep.progress() {
        let bar = Rect::from_min_size(
            pos2(thumb.left() + 8.0, thumb.bottom() - 10.0),
            vec2(thumb.width() - 16.0, 4.0),
        );
        ui.painter().rect_filled(bar, 2, glass(70));
        let mut done = bar;
        done.set_width(bar.width() * p);
        ui.painter().rect_filled(done, 2, RED);
    }
    if t > 0.0 {
        widgets::play_glyph(ui, thumb.center(), 22.0, t);
    }

    let info = Rect::from_min_max(
        pos2(thumb.right() + 20.0, rect.top() + pad + 4.0),
        pos2(rect.right() - pad - 8.0, rect.bottom() - pad),
    );
    let mut c = ui.new_child(
        UiBuilder::new()
            .max_rect(info)
            .layout(Layout::top_down(Align::Min)),
    );
    c.spacing_mut().item_spacing.y = 4.0;
    c.horizontal(|ui| {
        let n = ep.IndexNumber.map(|n| format!("{n}. ")).unwrap_or_default();
        ui.label(
            RichText::new(format!("{n}{}", ep.name()))
                .font(font_bold(16.0))
                .color(TEXT),
        );
        if is_next {
            ui.label(RichText::new("TIẾP THEO").font(font_bold(11.0)).color(RED));
        }
        if ep.UserData.as_ref().and_then(|u| u.Played) == Some(true) {
            ui.label(RichText::new("Đã xem").size(12.0).color(MUTED));
        }
    });
    let mut meta = Vec::new();
    if let Some(t) = ep.RunTimeTicks.filter(|t| *t > 0) {
        meta.push(widgets::duration(t));
    }
    if let Some(d) = ep.PremiereDate.as_ref().and_then(|d| d.get(..10)) {
        let p: Vec<&str> = d.split('-').collect();
        if p.len() == 3 {
            meta.push(format!("{}/{}/{}", p[2], p[1], p[0]));
        }
    }
    if let Some(left) = widgets::remaining(ep) {
        meta.push(left);
    }
    if !meta.is_empty() {
        c.label(RichText::new(meta.join(" · ")).size(13.0).color(MUTED));
    }
    if let Some(ov) = ep.Overview.as_ref().filter(|o| !o.is_empty()) {
        c.add_space(2.0);
        widgets::clamp_label(&mut c, ov, font(13.5), TEXT_2, 3);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Bảng thông tin của phim lẻ: hãng, định dạng, âm thanh, phụ đề.
fn info_ui(ui: &mut egui::Ui, item: &BaseItem) {
    let mut rows: Vec<(&str, String)> = Vec::new();
    if let Some(st) = item.Studios.as_ref().filter(|s| !s.is_empty()) {
        rows.push((
            "Hãng sản xuất",
            st.iter()
                .map(|s| s.Name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    if let Some(o) = item
        .OriginalTitle
        .as_ref()
        .filter(|o| Some(o.as_str()) != item.Name.as_deref())
    {
        rows.push(("Tên gốc", o.clone()));
    }
    if let Some(d) = item.PremiereDate.as_ref().and_then(|d| d.get(..10)) {
        let p: Vec<&str> = d.split('-').collect();
        if p.len() == 3 {
            rows.push(("Khởi chiếu", format!("{}/{}/{}", p[2], p[1], p[0])));
        }
    }
    if let Some(src) = item.MediaSources.as_ref().and_then(|m| m.first()) {
        if let Some(v) = describe_video(src) {
            rows.push(("Video", v));
        }
        let audio = streams(src, "Audio");
        if !audio.is_empty() {
            rows.push(("Âm thanh", audio));
        }
        let subs = streams(src, "Subtitle");
        if !subs.is_empty() {
            rows.push(("Phụ đề", subs));
        }
        if let Some(n) = item
            .MediaSources
            .as_ref()
            .map(|m| m.len())
            .filter(|n| *n > 1)
        {
            rows.push(("Phiên bản", format!("{n} nguồn")));
        }
    }
    if rows.is_empty() {
        return;
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Thông tin").font(font_bold(20.0)).color(TEXT));
    ui.add_space(12.0);
    egui::Frame::new()
        .fill(SURFACE)
        .corner_radius(RADIUS)
        .inner_margin(egui::Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(900.0));
            egui::Grid::new("info")
                .num_columns(2)
                .spacing(vec2(28.0, 10.0))
                .show(ui, |ui| {
                    for (k, v) in rows {
                        ui.label(RichText::new(k).size(13.5).color(MUTED));
                        ui.add(egui::Label::new(RichText::new(v).size(13.5).color(TEXT_2)).wrap());
                        ui.end_row();
                    }
                });
        });
}

fn describe_video(src: &MediaSourceInfo) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(v) = src
        .MediaStreams
        .iter()
        .flatten()
        .find(|s| s.Type.as_deref() == Some("Video"))
    {
        if let Some(t) = v
            .DisplayTitle
            .clone()
            .or(v.Codec.clone().map(|c| c.to_uppercase()))
        {
            parts.push(t);
        }
    }
    if let Some(c) = &src.Container {
        parts.push(c.split(',').next().unwrap_or(c).to_uppercase());
    }
    if let Some(sz) = src.Size.filter(|s| *s > 0) {
        parts.push(format!("{:.1} GB", sz as f64 / 1e9));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn streams(src: &MediaSourceInfo, kind: &str) -> String {
    let names: Vec<String> = src
        .MediaStreams
        .iter()
        .flatten()
        .filter(|s| s.Type.as_deref() == Some(kind))
        .filter_map(|s| s.DisplayTitle.clone().or(s.Language.clone()))
        .collect();
    let shown: Vec<_> = names.iter().take(6).cloned().collect();
    let mut out = shown.join(", ");
    if names.len() > 6 {
        out.push_str(&format!(" +{}", names.len() - 6));
    }
    out
}
