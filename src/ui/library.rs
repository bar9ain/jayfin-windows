//! Lưới item có phân trang (thư viện, thư mục, kết quả tìm kiếm) — port `PagedItems` + `LibraryView`.

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

use crate::jellyfin::{BaseItem, Client, ItemQuery, ItemsResponse};
use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::widgets;
use crate::ui::{Action, Route};

const SORTS: [(&str, &str, &str); 4] = [
    ("A–Z", "SortName", "Ascending"),
    ("Mới thêm", "DateCreated,SortName", "Descending"),
    ("Năm", "ProductionYear,PremiereDate,SortName", "Descending"),
    ("Điểm", "CommunityRating,SortName", "Descending"),
];

const MIN_CARD: f32 = 160.0;
const GAP: f32 = 20.0;

pub struct LibraryScreen {
    pub title: String,
    query: ItemQuery,
    items: Vec<BaseItem>,
    total: Option<i64>,
    pending: Option<Task<ItemsResponse<BaseItem>>>,
    error: Option<String>,
    show_sort: bool,
}

impl LibraryScreen {
    pub fn new(title: String, query: ItemQuery) -> Self {
        let show_sort = query.search_term.is_none();
        Self {
            title,
            query,
            items: Vec::new(),
            total: None,
            pending: None,
            error: None,
            show_sort,
        }
    }

    fn done(&self) -> bool {
        self.total.is_some_and(|t| self.items.len() as i64 >= t)
    }

    fn load_more(&mut self, ctx: &egui::Context, client: &Client) {
        if self.pending.is_some() || self.done() || self.error.is_some() {
            return;
        }
        let mut q = self.query.clone();
        q.start_index = self.items.len() as u32;
        let c = client.clone();
        self.pending = Some(Task::spawn(ctx, move || c.items(&q)));
    }

    fn reset(&mut self) {
        self.items.clear();
        self.total = None;
        self.pending = None;
        self.error = None;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, client: &Client) -> Action {
        match task::take(&mut self.pending) {
            Some(Ok(r)) => {
                let got = r.Items.len();
                self.items.extend(r.Items);
                // Một số máy chủ không trả TotalRecordCount → dừng khi trang thiếu.
                self.total = r
                    .TotalRecordCount
                    .or((got < self.query.limit as usize).then_some(self.items.len() as i64));
            }
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        if self.items.is_empty() && self.total.is_none() {
            self.load_more(ui.ctx(), client);
        }

        let mut action = Action::None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: PAGE_X as i8,
                        right: PAGE_X as i8,
                        top: TOP_BAR_H as i8 + 24,
                        bottom: 40,
                    })
                    .show(ui, |ui| {
                        self.header(ui);
                        ui.add_space(22.0);

                        let avail = ui.available_width();
                        let cols = ((avail + GAP) / (MIN_CARD + GAP)).floor().max(2.0) as usize;
                        let width = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
                        for row in self.items.chunks(cols) {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                for item in row {
                                    if widgets::poster_card(ui, client, item, width) {
                                        action = Action::Push(Route::for_item(item));
                                    }
                                }
                            });
                            ui.add_space(18.0);
                        }

                        if let Some(err) = self.error.clone() {
                            if widgets::empty_state(
                                ui,
                                "Không tải được danh sách",
                                Some(&err),
                                Some("Thử lại"),
                            ) {
                                self.error = None;
                            }
                        } else if self.pending.is_some() {
                            widgets::center_spinner(ui);
                        } else if self.done() && self.items.is_empty() {
                            let msg = if self.query.search_term.is_some() {
                                "Không tìm thấy kết quả"
                            } else {
                                "Thư mục trống"
                            };
                            widgets::empty_state(ui, msg, None, None);
                        } else if !self.done() {
                            // Chạm đáy → tải trang tiếp.
                            let r = ui.allocate_response(vec2(1.0, 1.0), Sense::hover());
                            if ui.is_rect_visible(r.rect) {
                                self.load_more(ui.ctx(), client);
                            }
                        }
                    });
            });
        action
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.title).font(font_bold(30.0)).color(TEXT));
            if let Some(t) = self.total {
                ui.add_space(4.0);
                widgets::chip(ui, &format!("{t}"));
            }
            if !self.show_sort {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Segmented control sắp xếp.
                let frame = egui::Frame::new()
                    .fill(SURFACE)
                    .corner_radius(20)
                    .inner_margin(egui::Margin::same(3));
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        // Layout cha là right_to_left → duyệt ngược để hiển thị đúng thứ tự.
                        for &(label, by, order) in SORTS.iter().rev() {
                            let selected =
                                self.query.sort_by == by && self.query.sort_order == order;
                            if segment(ui, label, selected) && !selected {
                                self.query.sort_by = by.into();
                                self.query.sort_order = order.into();
                                self.reset();
                            }
                        }
                    });
                });
                ui.label(RichText::new("Sắp xếp").size(13.0).color(MUTED));
            });
        });
    }
}

fn segment(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let g = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font_bold(13.0), TEXT));
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0, 30.0), Sense::click());
    let t = widgets::hover_t(ui, &resp);
    if selected {
        ui.painter().rect_filled(rect, 15, SURFACE_3);
    } else if t > 0.0 {
        ui.painter().rect_filled(rect, 15, glass((14.0 * t) as u8));
    }
    let fg = if selected { TEXT } else { MUTED };
    ui.painter()
        .galley_with_override_text_color(rect.center() - g.size() / 2.0, g, fg);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}
