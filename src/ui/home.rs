//! Home: hero carousel + Xem tiếp + một hàng cho mỗi thư viện video
//! (port `HomeModel.swift` + `HomeView.swift` + `HeroCarousel.swift`).

use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Image, Layout, Rect, Sense, UiBuilder, pos2, vec2};

use crate::jellyfin::{BaseItem, Client, ItemQuery};
use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::widgets::{self, Btn, Fit, POSTER_W, WIDE_W};
use crate::ui::{Action, Route};

const VIDEO_COLLECTIONS: [&str; 5] = ["movies", "tvshows", "homevideos", "mixed", "boxsets"];
const HERO_EVERY: Duration = Duration::from_secs(8);
const HERO_FADE: f32 = 0.6;
/// Khoảng từ đáy hero tới hàng nút, chừa chỗ cho tiêu đề hàng bên dưới.
const HERO_BOTTOM: f32 = 52.0;

struct Shelf {
    folder: BaseItem,
    items: Vec<BaseItem>,
}

struct HomeData {
    featured: Vec<BaseItem>,
    resume: Vec<BaseItem>,
    shelves: Vec<Shelf>,
}

struct Hero {
    index: usize,
    prev: Option<usize>,
    changed: Instant,
}

impl Hero {
    fn new() -> Self {
        Self {
            index: 0,
            prev: None,
            changed: Instant::now(),
        }
    }
    fn go(&mut self, i: usize) {
        if i != self.index {
            self.prev = Some(self.index);
            self.index = i;
        }
        self.changed = Instant::now();
    }
    fn fade(&self) -> f32 {
        (self.changed.elapsed().as_secs_f32() / HERO_FADE).min(1.0)
    }
}

pub struct HomeScreen {
    data: Option<HomeData>,
    pending: Option<Task<HomeData>>,
    error: Option<String>,
    hero: Hero,
}

fn load(client: Client) -> Result<HomeData, String> {
    // Tải song song như `async let` bên iOS.
    let c1 = client.clone();
    let featured = std::thread::spawn(move || {
        c1.items(&ItemQuery {
            sort_by: "DateCreated".into(),
            limit: 8,
            ..Default::default()
        })
    });
    let c2 = client.clone();
    let resume = std::thread::spawn(move || c2.resume(20));
    let views = client.views()?;
    let folders: Vec<BaseItem> = views
        .iter()
        .filter(|v| {
            v.CollectionType
                .as_deref()
                .is_none_or(|c| VIDEO_COLLECTIONS.contains(&c))
        })
        .cloned()
        .collect();
    let handles: Vec<_> = folders
        .into_iter()
        .map(|folder| {
            let c = client.clone();
            std::thread::spawn(move || {
                let items = c
                    .items(&ItemQuery {
                        parent_id: Some(folder.Id.clone()),
                        limit: 16,
                        ..Default::default()
                    })
                    .map(|r| r.Items)
                    .unwrap_or_default();
                Shelf { folder, items }
            })
        })
        .collect();
    let shelves = handles
        .into_iter()
        .filter_map(|h| h.join().ok())
        .filter(|s| !s.items.is_empty())
        .collect();
    let featured = featured.join().map_err(|_| "lỗi thread")??.Items;
    let resume = resume.join().ok().and_then(Result::ok).unwrap_or_default();
    Ok(HomeData {
        featured,
        resume,
        shelves,
    })
}

impl HomeScreen {
    pub fn new() -> Self {
        Self {
            data: None,
            pending: None,
            error: None,
            hero: Hero::new(),
        }
    }

    pub fn reload(&mut self, ctx: &egui::Context, client: &Client) {
        let c = client.clone();
        self.pending = Some(Task::spawn(ctx, move || load(c)));
    }

    /// Mục đầu tiên thoả điều kiện, tìm trong hero + các hàng (dùng cho JAYFIN_OPEN).
    pub fn find(&self, pred: impl Fn(&BaseItem) -> bool) -> Option<BaseItem> {
        let d = self.data.as_ref()?;
        d.featured
            .iter()
            .chain(d.shelves.iter().flat_map(|s| s.items.iter()))
            .find(|i| pred(i))
            .cloned()
    }

    pub fn first_library(&self) -> Option<BaseItem> {
        self.data
            .as_ref()?
            .shelves
            .first()
            .map(|s| s.folder.clone())
    }

    pub fn is_loaded(&self) -> bool {
        self.data.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, client: &Client) -> Action {
        if self.data.is_none() && self.pending.is_none() && self.error.is_none() {
            self.reload(ui.ctx(), client);
        }
        match task::take(&mut self.pending) {
            Some(Ok(d)) => {
                if self.hero.index >= d.featured.len() {
                    self.hero = Hero::new();
                }
                self.data = Some(d);
                self.error = None;
            }
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }

        let mut action = Action::None;
        let Some(data) = &self.data else {
            if let Some(err) = self.error.clone() {
                ui.add_space(TOP_BAR_H);
                if widgets::empty_state(ui, "Không tải được nội dung", Some(&err), Some("Thử lại"))
                {
                    self.error = None;
                }
            } else {
                hero_placeholder(ui);
            }
            return action;
        };

        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some(y) = crate::shot::scroll_offset() {
            scroll = scroll.vertical_scroll_offset(y);
        }
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if data.featured.is_empty() {
                ui.add_space(TOP_BAR_H + 16.0);
            } else {
                if self.hero.changed.elapsed() >= HERO_EVERY && !ui.ctx().is_pointer_over_egui() {
                    let n = data.featured.len();
                    self.hero.go((self.hero.index + 1) % n);
                }
                ui.ctx().request_repaint_after(HERO_EVERY);
                if let Some(a) = hero(ui, client, &data.featured, &mut self.hero) {
                    action = a;
                }
            }
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: PAGE_X as i8,
                    right: 0,
                    top: 0,
                    bottom: 32,
                })
                .show(ui, |ui| {
                    if !data.resume.is_empty() {
                        widgets::shelf_header(ui, "resume", "Xem tiếp", false);
                        widgets::shelf(ui, "resume", |ui| {
                            for item in &data.resume {
                                if widgets::wide_card(ui, client, item, WIDE_W, true) {
                                    action = Action::Play {
                                        item: item.clone(),
                                        start_ticks: None,
                                    };
                                }
                            }
                        });
                        ui.add_space(26.0);
                    }
                    for shelf in &data.shelves {
                        if widgets::shelf_header(ui, &shelf.folder.Id, shelf.folder.name(), true) {
                            action = Action::Push(Route::library(&shelf.folder));
                        }
                        // Thư viện series: card ngang 16:9 như Xem tiếp; còn lại: poster dọc.
                        let wide = shelf.folder.CollectionType.as_deref() == Some("tvshows");
                        widgets::shelf(ui, &shelf.folder.Id, |ui| {
                            for item in &shelf.items {
                                let clicked = if wide {
                                    widgets::wide_card(ui, client, item, WIDE_W, true)
                                } else {
                                    widgets::poster_card(ui, client, item, POSTER_W)
                                };
                                if clicked {
                                    action = Action::Push(Route::for_item(item));
                                }
                            }
                        });
                        ui.add_space(26.0);
                    }
                    if data.shelves.is_empty() && data.resume.is_empty() {
                        widgets::empty_state(ui, "Máy chủ chưa có nội dung video", None, None);
                    }
                });
        });
        action
    }
}

fn hero_height(width: f32) -> f32 {
    (width * 0.5).clamp(420.0, 700.0)
}

fn hero_placeholder(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, hero_height(w)), Sense::hover());
    ui.painter().rect_filled(rect, 0, SURFACE);
    widgets::vgradient(ui, rect, &[(0.0, Color32::TRANSPARENT), (1.0, BG)]);
    let mut c = ui.new_child(UiBuilder::new().max_rect(rect));
    c.add_space(rect.height() * 0.45);
    widgets::center_spinner(&mut c);
}

fn hero(ui: &mut egui::Ui, client: &Client, items: &[BaseItem], st: &mut Hero) -> Option<Action> {
    let n = items.len();
    let item = &items[st.index % n];
    let width = ui.available_width();
    let height = hero_height(width);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());

    // Tải trước ảnh của slide kế để lúc chuyển không bị đen.
    let next = &items[(st.index + 1) % n];
    for url in [next.backdrop_url(client, 1920), next.logo_url(client, 900)]
        .into_iter()
        .flatten()
    {
        let _ = widgets::image_ready(ui.ctx(), &url);
    }
    // Chưa tải xong ảnh slide hiện tại → giữ slide trước, chưa bắt đầu fade.
    let current_ready = item
        .backdrop_url(client, 1920)
        .is_none_or(|u| widgets::image_ready(ui.ctx(), &u));
    if !current_ready && st.prev.is_some() {
        st.changed = Instant::now();
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    // Ảnh nền: crossfade từ slide trước.
    let fade = st.fade();
    ui.painter().rect_filled(rect, 0, BG);
    if let (Some(prev), true) = (st.prev, fade < 1.0) {
        let url = items[prev % n].backdrop_url(client, 1920);
        widgets::paint_image_fit(ui, rect, url.as_deref(), 0, Fit::Cover, Color32::WHITE);
        ui.ctx().request_repaint();
    }
    let url = item.backdrop_url(client, 1920);
    let tint = Color32::WHITE.gamma_multiply(fade);
    widgets::paint_image_fit(ui, rect, url.as_deref(), 0, Fit::Cover, tint);
    widgets::backdrop_scrim(ui, rect);

    // Nội dung góc dưới trái.
    let mut action = None;
    let content_w = (width * 0.42).clamp(380.0, 620.0);
    let content = Rect::from_min_max(
        pos2(rect.left() + PAGE_X, rect.top() + TOP_BAR_H + 20.0),
        pos2(
            rect.left() + PAGE_X + content_w,
            rect.bottom() - HERO_BOTTOM,
        ),
    );
    widgets::overlay(
        ui,
        UiBuilder::new()
            .max_rect(content)
            .layout(Layout::bottom_up(Align::Min)),
        |ui| {
            ui.multiply_opacity(fade.max(0.35));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let resumable = item
                    .UserData
                    .as_ref()
                    .and_then(|u| u.PlaybackPositionTicks)
                    .is_some_and(|t| t > 0);
                if !item.is_series() && item.can_play() {
                    let label = if resumable { "Xem tiếp" } else { "Phát" };
                    if widgets::button(ui, Btn::Primary, label, true, true) {
                        action = Some(Action::Play {
                            item: item.clone(),
                            start_ticks: None,
                        });
                    }
                }
                if widgets::button(ui, Btn::Glass, "Chi tiết", false, true) {
                    action = Some(Action::Push(Route::for_item(item)));
                }
            });
            ui.add_space(20.0);
            if let Some(ov) = item.Overview.as_ref().filter(|o| !o.is_empty()) {
                widgets::clamp_label(ui, ov, font(15.0), TEXT_2, 3);
                ui.add_space(12.0);
            }
            widgets::meta_row(ui, item, 14.5);
            ui.add_space(14.0);
            title_or_logo(ui, client, item, vec2(content_w.min(460.0), 150.0), 44.0);
        },
    );

    // Chấm chỉ báo dạng viên thuốc.
    // Ngang hàng với nút Phát / Chi tiết.
    let dot_y = rect.bottom() - HERO_BOTTOM - 23.0;
    let mut x = rect.right() - PAGE_X;
    for i in (0..n).rev() {
        let active = i == st.index;
        let w = if active { 22.0 } else { 7.0 };
        let r = Rect::from_min_size(pos2(x - w, dot_y - 3.5), vec2(w, 7.0));
        x -= w + 7.0;
        let hit = ui.interact(
            r.expand(4.0),
            ui.make_persistent_id(("hero_dot", i)),
            Sense::click(),
        );
        let color = if active {
            RED
        } else if hit.hovered() {
            glass(200)
        } else {
            glass(90)
        };
        ui.painter().rect_filled(r, 4, color);
        if hit.clicked() {
            st.go(i);
        }
    }

    // Mũi tên trái/phải khi hover.
    if n > 1 && ui.rect_contains_pointer(rect) {
        let mid = rect.center().y;
        for (dx, glyph, next) in [
            (16.0, "‹", (st.index + n - 1) % n),
            (-16.0 - 44.0, "›", (st.index + 1) % n),
        ] {
            let x = if dx > 0.0 {
                rect.left() + dx
            } else {
                rect.right() + dx
            };
            let r = Rect::from_min_size(pos2(x, mid - 22.0), vec2(44.0, 44.0));
            let mut c = ui.new_child(UiBuilder::new().max_rect(r));
            if widgets::icon_button(&mut c, glyph, 44.0, true).clicked() {
                st.go(next);
            }
        }
    }

    if action.is_none() && resp.clicked() {
        action = Some(Action::Push(Route::for_item(item)));
    }
    action
}

/// Logo (nếu có) hoặc tên phim chữ lớn.
pub fn title_or_logo(
    ui: &mut egui::Ui,
    client: &Client,
    item: &BaseItem,
    max: egui::Vec2,
    title_size: f32,
) {
    if let Some(logo) = item.logo_url(client, 900) {
        ui.add(Image::new(logo).max_size(max).fit_to_original_size(1.0));
    } else {
        widgets::clamp_label(ui, item.name(), font_bold(title_size), TEXT, 2);
    }
}
