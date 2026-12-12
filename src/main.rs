#![windows_subsystem = "windows"]

mod image_loader;
mod jellyfin;
mod link;
mod mpv;
mod player;
mod settings;
mod shot;
mod store;
mod task;
mod theme;
mod ui;
mod updater;

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, Align, Color32, Frame, Key, Layout, Margin, PointerButton, RichText, Sense, Stroke,
    TextEdit, UiBuilder, pos2, vec2,
};

use jellyfin::{Client, ItemQuery};
use player::{PlayRequest, PlayerEvent};
use store::SourceStore;
use theme::*;
use ui::detail::DetailScreen;
use ui::home::HomeScreen;
use ui::library::LibraryScreen;
use ui::player::PlayerAction;
use ui::sources::{SourcesAction, SourcesScreen};
use ui::{Action, Route};

enum Page {
    Library(LibraryScreen),
    Detail(DetailScreen),
}

struct JayfinApp {
    store: SourceStore,
    client: Option<Client>,
    home: HomeScreen,
    stack: Vec<Page>,
    sources: Option<SourcesScreen>,
    search: String,
    hwdec: bool,
    player: Option<ui::player::PlayerView>,
    player_tx: Sender<PlayerEvent>,
    player_rx: Receiver<PlayerEvent>,
    toast: Option<String>,
    shot: Option<shot::Shot>,
    open: Option<String>,
    /// Id thư viện đang mở từ tab trên thanh trên.
    active_tab: Option<String>,
    updater: updater::Updater,
    /// Link phát nhận từ dòng lệnh / bản mở sau (`link.rs`).
    links: Receiver<link::Link>,
}

impl JayfinApp {
    fn new(cc: &eframe::CreationContext<'_>, link: Option<link::Link>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        // Thêm sau → được thử trước loader của egui_extras.
        image_loader::SizedImageLoader::install(&cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        let store = SourceStore::load();
        let client = store.current().and_then(|s| s.client());
        let sources = client.is_none().then(|| SourcesScreen::new(&store));
        let (player_tx, player_rx) = channel();
        updater::cleanup_old();
        let (link_tx, links) = channel();
        if let Some(l) = link {
            let _ = link_tx.send(l);
        }
        link::listen(link_tx, cc.egui_ctx.clone());
        let shot = shot::Shot::from_env();
        let mut updater = updater::Updater::new();
        // Tự kiểm tra khi mở app (bỏ qua bản debug và khi đang chụp màn hình).
        if (!cfg!(debug_assertions) && shot.is_none()) || updater::test_url().is_some() {
            updater.check(&cc.egui_ctx, false);
        }
        Self {
            store,
            client,
            home: HomeScreen::new(),
            stack: Vec::new(),
            sources,
            search: String::new(),
            hwdec: true,
            player: None,
            player_tx,
            player_rx,
            toast: None,
            shot,
            open: shot::open_target(),
            active_tab: None,
            updater,
            links,
        }
    }

    fn switch_source(&mut self) {
        self.client = self.store.current().and_then(|s| s.client());
        self.home = HomeScreen::new();
        self.stack.clear();
        self.sources = if self.client.is_some() {
            None
        } else {
            Some(SourcesScreen::new(&self.store))
        };
    }

    fn push(&mut self, route: Route) {
        self.stack.push(match route {
            Route::Item(item) => Page::Detail(DetailScreen::new(item)),
            Route::Library { title, query } => Page::Library(LibraryScreen::new(title, query)),
        });
    }

    fn play(&mut self, ctx: &egui::Context, item: jellyfin::BaseItem, start_ticks: Option<i64>) {
        self.play_source(ctx, item, start_ticks, None);
    }

    fn play_source(
        &mut self,
        ctx: &egui::Context,
        item: jellyfin::BaseItem,
        start_ticks: Option<i64>,
        media_source_id: Option<String>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        // Drop phiên cũ trước (huỷ render context khi context GL đang current).
        self.player = None;
        match player::start(
            client.clone(),
            PlayRequest {
                item,
                start_ticks,
                media_source_id,
            },
            self.hwdec,
            self.player_tx.clone(),
            ctx,
        ) {
            Ok(p) => self.player = Some(ui::player::PlayerView::new(p, Some(&client), ctx)),
            Err(e) => self.toast = Some(e),
        }
    }

    fn play_link(&mut self, ctx: &egui::Context, link: link::Link) {
        self.player = None;
        match player::start_link(link, self.hwdec, self.player_tx.clone(), ctx) {
            Ok(p) => self.player = Some(ui::player::PlayerView::new(p, None, ctx)),
            Err(e) => self.toast = Some(e),
        }
    }

    fn handle(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::None => {}
            Action::Push(route) => self.push(route),
            Action::Play { item, start_ticks } => self.play(ctx, item, start_ticks),
        }
    }

    /// Thanh trên dạng lớp phủ: nền gradient trong suốt để ảnh hero tràn lên tận mép trên.
    fn top_bar(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("top_bar"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let bar = egui::Rect::from_min_size(screen.min, vec2(screen.width(), TOP_BAR_H));
                ui.set_min_size(bar.size());
                let fade =
                    egui::Rect::from_min_size(screen.min, vec2(screen.width(), TOP_BAR_H + 36.0));
                ui::widgets::vgradient(
                    ui,
                    fade,
                    &[
                        (0.0, BG.gamma_multiply(0.94)),
                        (0.55, BG.gamma_multiply(0.7)),
                        (1.0, Color32::TRANSPARENT),
                    ],
                );
                let inner = bar.shrink2(vec2(PAGE_X - 8.0, 0.0));
                let mut ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                self.top_bar_content(&mut ui);
            });
    }

    fn top_bar_content(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        let in_sources = self.sources.is_some();
        if !self.stack.is_empty() || (in_sources && self.client.is_some()) {
            if ui::widgets::icon_button(ui, "‹", 34.0, true)
                .on_hover_text("Quay lại (Alt+←)")
                .clicked()
            {
                self.back();
            }
            ui.add_space(8.0);
        }
        let logo = ui.add(
            egui::Image::new(egui::include_image!("../assets/jayfin-lockup.svg"))
                .fit_to_exact_size(vec2(100.0, 40.0))
                .sense(Sense::click()),
        );
        if logo.hovered() && self.client.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if logo.clicked() && self.client.is_some() {
            self.go_home();
        }
        let full = self.client.is_some() && !in_sources;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if full {
                self.server_menu(ui);
            }
            if let Some(v) = self.updater.available().map(str::to_owned) {
                if updater::top_bar_pill(ui, &v) {
                    self.updater.open_dialog();
                }
            }
            if full {
                self.search_box(ui);
            }
        });
    }

    fn go_home(&mut self) {
        self.stack.clear();
        self.sources = None;
        self.active_tab = None;
    }

    fn search_box(&mut self, ui: &mut egui::Ui) {
        let width = (ui.available_width() - 20.0).clamp(160.0, 320.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let focused = ui.memory(|m| m.has_focus(egui::Id::unique("search_box")));
        ui.painter()
            .rect_filled(rect, 18, if focused { SURFACE_2 } else { glass(26) });
        if focused {
            ui.painter().rect_stroke(
                rect,
                18,
                Stroke::new(1.0, glass(90)),
                egui::StrokeKind::Inside,
            );
        }
        // Kính lúp vẽ bằng path.
        let c = rect.left_center() + vec2(18.0, -1.0);
        ui.painter().circle_stroke(c, 5.5, Stroke::new(1.6, MUTED));
        ui.painter().line_segment(
            [c + vec2(4.0, 4.0), c + vec2(8.0, 8.0)],
            Stroke::new(1.8, MUTED),
        );
        // Căn giữa dọc: đặt TextEdit (không margin) vào một dòng cao đúng bằng chiều cao chữ, ở giữa pill.
        let row_h = ui.fonts_mut(|f| f.row_height(&font(14.5)));
        let field = egui::Rect::from_min_max(
            pos2(rect.left() + 34.0, rect.center().y - row_h / 2.0),
            pos2(rect.right() - 14.0, rect.center().y + row_h / 2.0),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(field));
        let r = child.add(
            TextEdit::singleline(&mut self.search)
                .id(egui::Id::unique("search_box"))
                .hint_text(RichText::new("Tìm phim, series…").color(MUTED))
                .frame(egui::Frame::NONE)
                .margin(Margin::ZERO)
                .font(font(14.5))
                .desired_width(field.width()),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.submit_search();
        }
        if ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
            r.request_focus();
        }
    }

    fn server_menu(&mut self, ui: &mut egui::Ui) {
        let Some(cur) = self.store.current().cloned() else {
            return;
        };
        let g = ui.fonts_mut(|f| f.layout_no_wrap(cur.name.clone(), font_bold(13.5), TEXT));
        let size = vec2(g.size().x + 30.0 + 34.0, 36.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let t = ui::widgets::hover_t(ui, &resp);
        ui.painter()
            .rect_filled(rect, 18, glass((26.0 + 24.0 * t) as u8));
        let icon =
            egui::Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(20.0, 20.0));
        if let Some(b) = cur.base_url() {
            egui::Image::new(format!("{b}/web/favicon.png"))
                .fit_to_exact_size(icon.size())
                .paint_at(ui, icon);
        }
        ui.painter().galley(
            pos2(icon.right() + 8.0, rect.center().y - g.size().y / 2.0),
            g,
            TEXT,
        );
        // Chevron ▾ vẽ bằng path.
        let cx = rect.right() - 16.0;
        let cy = rect.center().y;
        ui.painter().line(
            vec![
                pos2(cx - 4.0, cy - 2.0),
                pos2(cx, cy + 2.0),
                pos2(cx + 4.0, cy - 2.0),
            ],
            Stroke::new(1.6, TEXT_2),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        egui::Popup::menu(&resp)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_min_width(240.0);
                ui.label(RichText::new("MÁY CHỦ").font(font_bold(11.0)).color(MUTED));
                let list: Vec<_> = self
                    .store
                    .sources
                    .iter()
                    .map(|s| (s.id, s.name.clone()))
                    .collect();
                for (id, n) in list {
                    let selected = id == cur.id;
                    let text = if selected {
                        format!("✓  {n}")
                    } else {
                        format!("    {n}")
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(text).size(14.0))
                                .frame(false)
                                .min_size(vec2(220.0, 30.0)),
                        )
                        .clicked()
                    {
                        self.store.set_current(id);
                        self.switch_source();
                        ui.close();
                    }
                }
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(RichText::new("Quản lý máy chủ…").size(14.0))
                            .frame(false)
                            .min_size(vec2(220.0, 30.0)),
                    )
                    .clicked()
                {
                    self.sources = Some(SourcesScreen::new(&self.store));
                    ui.close();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Tải lại").size(14.0))
                            .frame(false)
                            .min_size(vec2(220.0, 30.0)),
                    )
                    .clicked()
                {
                    if let Some(c) = &self.client {
                        self.home.reload(ui.ctx(), c);
                    }
                    ui.close();
                }
                ui.separator();
                ui.checkbox(
                    &mut self.hwdec,
                    RichText::new("Giải mã video bằng GPU").size(14.0),
                );
                ui.separator();
                let checking = self.updater.is_checking();
                let label = if checking {
                    "Đang kiểm tra cập nhật…"
                } else {
                    "Kiểm tra cập nhật"
                };
                if ui
                    .add_enabled(
                        !checking,
                        egui::Button::new(RichText::new(label).size(14.0))
                            .frame(false)
                            .min_size(vec2(220.0, 30.0)),
                    )
                    .clicked()
                {
                    self.updater.check(ui.ctx(), true);
                    ui.close();
                }
                ui.label(
                    RichText::new(format!("Jayfin v{}", updater::CURRENT))
                        .size(12.0)
                        .color(MUTED),
                );
            });
    }

    fn submit_search(&mut self) {
        let term = self.search.trim().to_string();
        if term.is_empty() {
            return;
        }
        self.push(Route::Library {
            title: format!("Tìm: {term}"),
            query: ItemQuery {
                search_term: Some(term),
                include_item_types: Some("Movie,Series,Episode".into()),
                sort_by: "SortName".into(),
                sort_order: "Ascending".into(),
                limit: 60,
                ..Default::default()
            },
        });
    }

    fn close_player(&mut self, ctx: &egui::Context) {
        if self.player.take().is_some() && ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
    }

    fn back(&mut self) {
        if self.sources.is_some() && self.client.is_some() {
            self.sources = None;
        } else {
            self.stack.pop();
            if self.stack.is_empty() {
                self.active_tab = None;
            }
        }
    }

    /// Thông báo lỗi nổi ở góc dưới.
    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some(msg) = self.toast.clone() else {
            return;
        };
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -28.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(SURFACE_2)
                    .corner_radius(14)
                    .stroke(Stroke::new(1.0, BORDER))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(160),
                    })
                    .inner_margin(Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.set_max_width(560.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&msg).color(TEXT_2).size(14.0))
                                    .wrap(),
                            );
                            ui.add_space(12.0);
                            if ui::widgets::icon_button(ui, "×", 26.0, true).clicked() {
                                self.toast = None;
                            }
                        });
                    });
            });
    }
}

impl eframe::App for JayfinApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(s) = &mut self.shot {
            s.tick(&ctx);
        }
        if self.open.is_some() && self.home.is_loaded() {
            let target = self.open.take().unwrap_or_default();
            let (kind, arg) = target.split_once(':').unwrap_or((target.as_str(), ""));
            match kind {
                "detail" => {
                    if let Some(i) = self.home.find(|i| !i.is_series()) {
                        self.push(Route::Item(i));
                    }
                }
                "series" => {
                    if let Some(i) = self.home.find(|i| i.is_series()) {
                        self.push(Route::Item(i));
                    }
                }
                "play" => {
                    let q = arg.to_lowercase();
                    if let Some(i) = self.home.find(|i| {
                        i.can_play() && !i.is_series() && i.name().to_lowercase().contains(&q)
                    }) {
                        self.play(&ctx, i, None);
                    }
                }
                "library" => {
                    if let Some(f) = self.home.first_library() {
                        self.push(Route::library(&f));
                    }
                }
                "search" => {
                    self.search = arg.to_string();
                    self.submit_search();
                }
                "sources" => self.sources = Some(SourcesScreen::new(&self.store)),
                "add" => {
                    let mut s = SourcesScreen::new(&self.store);
                    s.open_new_form();
                    self.sources = Some(s);
                }
                _ => {}
            }
        }
        // Link từ trình duyệt, hoặc Ctrl+V một link khi không gõ trong ô chữ.
        if let Some(l) = self.links.try_iter().last() {
            self.play_link(&ctx, l);
        }
        if !ctx.egui_wants_keyboard_input() {
            let pasted = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(s) => link::parse(s),
                    _ => None,
                })
            });
            if let Some(l) = pasted {
                self.play_link(&ctx, l);
            }
        }
        // Sự kiện từ player: xem xong → làm mới tiến độ.
        while let Ok(ev) = self.player_rx.try_recv() {
            match ev {
                PlayerEvent::Finished(id) => {
                    if self.player.as_ref().is_some_and(|p| p.id() == id) {
                        self.close_player(&ctx);
                    }
                    if let Some(c) = &self.client {
                        self.home.reload(&ctx, c);
                    }
                    if let Some(Page::Detail(d)) = self.stack.last_mut() {
                        d.refresh();
                    }
                }
                PlayerEvent::Error(e) => self.toast = Some(e),
            }
        }
        match self.updater.poll() {
            updater::Event::None => {}
            updater::Event::Toast(msg) => self.toast = Some(msg),
            updater::Event::Restart => match updater::relaunch() {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.toast = Some(format!("Đã cập nhật xong, hãy mở lại app. ({e})")),
            },
        }
        let back = ctx.input(|i| {
            i.pointer.button_pressed(PointerButton::Extra1)
                || (i.modifiers.alt && i.key_pressed(Key::ArrowLeft))
        });
        if back {
            if self.player.is_some() {
                self.close_player(&ctx);
            } else {
                self.back();
            }
        }

        if let Some(view) = &mut self.player {
            let action = egui::CentralPanel::default()
                .frame(Frame::new().fill(Color32::BLACK))
                .show(ui, |ui| view.ui(ui))
                .inner;
            match action {
                PlayerAction::None => {}
                PlayerAction::Close => self.close_player(&ctx),
                PlayerAction::Play(item) => self.play(&ctx, item, None),
                PlayerAction::SwitchSource {
                    item,
                    source_id,
                    ticks,
                } => self.play_source(&ctx, item, Some(ticks), Some(source_id)),
            }
            self.toast_ui(&ctx);
            return;
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| {
                if let Some(screen) = &mut self.sources {
                    if let SourcesAction::Selected = screen.ui(ui, &mut self.store) {
                        self.switch_source();
                    }
                    return;
                }
                let Some(client) = self.client.clone() else {
                    return;
                };
                let action = match self.stack.last_mut() {
                    Some(Page::Library(l)) => l.ui(ui, &client),
                    Some(Page::Detail(d)) => d.ui(ui, &client),
                    None => self.home.ui(ui, &client),
                };
                self.handle(&ctx, action);
            });

        self.top_bar(&ctx);
        self.toast_ui(&ctx);
        self.updater.dialog_ui(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.player = None;
    }
}

fn main() -> eframe::Result {
    let link = std::env::args()
        .skip(1)
        .find_map(|a| link::parse(&a).map(|l| (a, l)));
    if let Some((raw, _)) = &link
        && link::forward_to_running(raw)
    {
        return Ok(());
    }
    // Bản debug không giành scheme của bản đã cài.
    if !cfg!(debug_assertions) {
        link::register_schemes();
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-192.png"))
        .unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Jayfin")
            .with_icon(icon)
            .with_inner_size(shot::window_size().unwrap_or([1280.0, 800.0]))
            .with_min_inner_size([720.0, 520.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Jayfin",
        options,
        Box::new(|cc| Ok(Box::new(JayfinApp::new(cc, link.map(|l| l.1))))),
    )
}
