//! Quản lý máy chủ: danh sách + form thêm/sửa (port `SourcesView` + `SourceFormView`).

use eframe::egui::{
    self, Align, Frame, Key, Layout, Margin, RichText, Sense, Stroke, TextEdit, vec2,
};
use uuid::Uuid;

use crate::store::{self, Scheme, Source, SourceStore};
use crate::task::{self, Task};
use crate::theme::*;
use crate::ui::widgets::{self, Btn};

const COLUMN_W: f32 = 560.0;

pub enum SourcesAction {
    None,
    /// Đã chọn / thêm máy chủ → về Home.
    Selected,
}

pub struct SourcesScreen {
    form: Option<Form>,
    confirm_delete: Option<Uuid>,
}

struct Form {
    draft: Source,
    port_text: String,
    password: String,
    error: Option<String>,
    pending: Option<Task<Source>>,
    is_new: bool,
}

impl Form {
    fn new(draft: Source, is_new: bool) -> Self {
        let password = if is_new {
            String::new()
        } else {
            draft.password().unwrap_or_default()
        };
        Self {
            port_text: draft.port.to_string(),
            draft,
            password,
            error: None,
            pending: None,
            is_new,
        }
    }
}

fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .corner_radius(14)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(Margin::same(24))
}

impl SourcesScreen {
    pub fn open_new_form(&mut self) {
        self.form = Some(Form::new(Source::draft(), true));
    }

    pub fn new(store: &SourceStore) -> Self {
        // Chưa có máy chủ nào → mở thẳng form thêm.
        let form = store
            .sources
            .is_empty()
            .then(|| Form::new(Source::draft(), true));
        Self {
            form,
            confirm_delete: None,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, store: &mut SourceStore) -> SourcesAction {
        let mut action = SourcesAction::None;

        if let Some(form) = &mut self.form {
            match task::take(&mut form.pending) {
                Some(Ok(source)) => {
                    let id = source.id;
                    store.upsert(source);
                    store.set_current(id);
                    self.form = None;
                    return SourcesAction::Selected;
                }
                Some(Err(e)) => form.error = Some(e),
                None => {}
            }
        }

        let first_run = store.sources.is_empty();
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                // Margin của egui là i8 → căn giữa bằng rect tự tính thay vì inner_margin lớn.
                let full = ui.available_rect_before_wrap();
                let w = COLUMN_W.min(full.width() - PAGE_X * 2.0);
                let left = full.left() + ((full.width() - w) / 2.0).max(PAGE_X);
                let col = egui::Rect::from_min_size(
                    egui::pos2(left, full.top() + TOP_BAR_H + 32.0),
                    vec2(w, f32::INFINITY),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(col)
                        .layout(Layout::top_down(Align::Min)),
                );
                (|ui: &mut egui::Ui| {
                    ui.set_width(w);
                    if let Some(form) = &mut self.form {
                        if form_ui(ui, form, first_run) {
                            self.form = None;
                        }
                        return;
                    }
                    ui.label(RichText::new("Máy chủ").font(font_bold(30.0)).color(TEXT));
                    ui.label(
                        RichText::new("Chọn máy chủ Jellyfin để duyệt và xem phim.")
                            .size(14.0)
                            .color(MUTED),
                    );
                    ui.add_space(22.0);

                    let current = store.current().map(|s| s.id);
                    let mut select: Option<Uuid> = None;
                    let mut edit: Option<Source> = None;
                    for s in &store.sources {
                        match source_row(
                            ui,
                            s,
                            Some(s.id) == current,
                            self.confirm_delete == Some(s.id),
                        ) {
                            RowAction::Open => select = Some(s.id),
                            RowAction::Edit => edit = Some(s.clone()),
                            RowAction::AskDelete => self.confirm_delete = Some(s.id),
                            RowAction::CancelDelete => self.confirm_delete = None,
                            RowAction::Delete => {
                                self.confirm_delete = None;
                                store.delete(s.id);
                                break;
                            }
                            RowAction::None => {}
                        }
                        ui.add_space(10.0);
                    }
                    ui.add_space(10.0);
                    if widgets::button(ui, Btn::Glass, "+  Thêm máy chủ", false, true) {
                        self.form = Some(Form::new(Source::draft(), true));
                    }
                    if let Some(id) = select {
                        store.set_current(id);
                        action = SourcesAction::Selected;
                    }
                    if let Some(s) = edit {
                        self.form = Some(Form::new(s, false));
                    }
                })(&mut child);
                let h = child.min_rect().bottom() - full.top() + 40.0;
                ui.allocate_space(vec2(full.width(), h));
            });

        if self.form.as_ref().is_some_and(|f| f.pending.is_some()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        action
    }
}

enum RowAction {
    None,
    Open,
    Edit,
    AskDelete,
    CancelDelete,
    Delete,
}

fn small_button(ui: &mut egui::Ui, label: &str, danger: bool) -> bool {
    let color = if danger { ERROR } else { TEXT_2 };
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(color))
            .fill(glass(14))
            .corner_radius(16)
            .min_size(vec2(0.0, 30.0)),
    )
    .clicked()
}

fn source_row(ui: &mut egui::Ui, s: &Source, current: bool, confirming: bool) -> RowAction {
    let mut out = RowAction::None;
    let resp = Frame::new()
        .fill(SURFACE)
        .corner_radius(14)
        .stroke(Stroke::new(
            if current { 1.5 } else { 1.0 },
            if current { RED } else { BORDER },
        ))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (logo_rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                ui.painter().rect_filled(logo_rect, 10, SURFACE_2);
                if let Some(b) = s.base_url() {
                    egui::Image::new(format!("{b}/web/favicon.png"))
                        .fit_to_exact_size(vec2(30.0, 30.0))
                        .paint_at(ui, logo_rect.shrink(7.0));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&s.name).font(font_bold(16.0)).color(TEXT));
                        if current {
                            ui.label(RichText::new("ĐANG DÙNG").font(font_bold(10.5)).color(RED));
                        }
                    });
                    ui.label(RichText::new(s.display_address()).size(12.5).color(MUTED));
                    ui.label(RichText::new(&s.username).size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if confirming {
                        if small_button(ui, "Xoá", true) {
                            out = RowAction::Delete;
                        }
                        if small_button(ui, "Huỷ", false) {
                            out = RowAction::CancelDelete;
                        }
                        ui.label(RichText::new("Xoá máy chủ này?").size(13.0).color(TEXT_2));
                    } else {
                        if small_button(ui, "Xoá", true) {
                            out = RowAction::AskDelete;
                        }
                        if small_button(ui, "Sửa", false) {
                            out = RowAction::Edit;
                        }
                    }
                });
            });
        })
        .response
        .interact(Sense::click());
    if resp.hovered() && matches!(out, RowAction::None) && !confirming {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() && matches!(out, RowAction::None) && !confirming {
        out = RowAction::Open;
    }
    out
}

fn field_label(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).font(font_bold(12.5)).color(MUTED));
}

fn text<'a>(value: &'a mut String, hint: &str, busy: bool) -> TextEdit<'a> {
    TextEdit::singleline(value)
        .hint_text(RichText::new(hint).color(MUTED.gamma_multiply(0.7)))
        .desired_width(f32::INFINITY)
        .font(font(15.0))
        .margin(Margin::symmetric(14, 11))
        .background_color(BG)
        .interactive(!busy)
}

fn field(
    ui: &mut egui::Ui,
    label: &str,
    add: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    field_label(ui, label);
    ui.add_space(2.0);
    let r = add(ui);
    ui.add_space(14.0);
    r
}

/// Trả `true` khi bấm Huỷ.
fn form_ui(ui: &mut egui::Ui, f: &mut Form, first_run: bool) -> bool {
    let busy = f.pending.is_some();
    let mut cancel = false;
    if first_run {
        ui.vertical_centered(|ui| {
            ui.add(
                egui::Image::new(egui::include_image!("../../assets/jayfin-lockup.svg"))
                    .fit_to_exact_size(vec2(200.0, 80.0)),
            );
            ui.label(
                RichText::new("Kết nối tới máy chủ Jellyfin của bạn")
                    .size(14.5)
                    .color(MUTED),
            );
        });
        ui.add_space(24.0);
    }
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = if f.is_new {
            "Thêm máy chủ"
        } else {
            "Sửa máy chủ"
        };
        ui.label(RichText::new(title).font(font_bold(22.0)).color(TEXT));
        ui.add_space(18.0);

        field_label(ui, "GIAO THỨC");
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let before = f.draft.scheme;
            for (scheme, label) in [(Scheme::Https, "HTTPS"), (Scheme::Http, "HTTP")] {
                let selected = f.draft.scheme == scheme;
                let fill = if selected { TEXT } else { glass(18) };
                let fg = if selected { BG } else { TEXT_2 };
                let b = egui::Button::new(RichText::new(label).font(font_bold(13.0)).color(fg))
                    .fill(fill)
                    .corner_radius(16)
                    .min_size(vec2(72.0, 32.0));
                if ui.add_enabled(!busy, b).clicked() {
                    f.draft.scheme = scheme;
                }
            }
            if before != f.draft.scheme && f.port_text == before.default_port().to_string() {
                f.port_text = f.draft.scheme.default_port().to_string();
            }
        });
        ui.add_space(14.0);

        let host = field(ui, "ĐỊA CHỈ", |ui| {
            ui.add(text(
                &mut f.draft.host,
                "jellyfin.example.com hoặc dán URL",
                busy,
            ))
        });
        if f.is_new && f.draft.host.is_empty() && !busy && f.error.is_none() {
            host.request_focus();
        }
        ui.columns(2, |cols| {
            field(&mut cols[0], "CỔNG", |ui| {
                ui.add(text(&mut f.port_text, "443", busy))
            });
            field(&mut cols[1], "ĐƯỜNG DẪN", |ui| {
                ui.add(text(&mut f.draft.path, "/jellyfin (tuỳ chọn)", busy))
            });
        });
        field(ui, "TÊN HIỂN THỊ", |ui| {
            ui.add(text(&mut f.draft.name, "Lấy từ máy chủ (tuỳ chọn)", busy))
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(14.0);
        field(ui, "TÊN ĐĂNG NHẬP", |ui| {
            ui.add(text(
                &mut f.draft.username,
                "Để trống nếu máy chủ có user công khai",
                busy,
            ))
        });
        let pw = field(ui, "MẬT KHẨU", |ui| {
            ui.add(text(&mut f.password, "", busy).password(true))
        });

        if let Some(err) = &f.error {
            Frame::new()
                .fill(ERROR.gamma_multiply(0.12))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::error_text(ui, err);
                });
            ui.add_space(14.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let enter = pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let label = if busy {
                "Đang kết nối…"
            } else {
                "Kết nối"
            };
            if (widgets::button(ui, Btn::Primary, label, false, !busy) || enter) && !busy {
                submit(ui.ctx(), f);
            }
            if !first_run && !busy && widgets::button(ui, Btn::Glass, "Huỷ", false, true) {
                cancel = true;
            }
            if busy {
                ui.add(egui::Spinner::new().size(18.0).color(RED));
            }
        });
    });
    cancel
}

fn submit(ctx: &egui::Context, f: &mut Form) {
    // Cho phép dán cả URL đầy đủ vào ô địa chỉ.
    if let Ok(u) = url::Url::parse(f.draft.host.trim()) {
        if let Some(h) = u.host_str() {
            f.draft.scheme = if u.scheme() == "http" {
                Scheme::Http
            } else {
                Scheme::Https
            };
            f.port_text = u
                .port_or_known_default()
                .unwrap_or(f.draft.scheme.default_port())
                .to_string();
            let path = u.path().trim_matches('/');
            if !path.is_empty() && !path.starts_with("web") {
                f.draft.path = format!("/{path}");
            }
            f.draft.host = h.to_string();
        }
    }
    let Ok(port) = f.port_text.trim().parse::<u16>() else {
        f.error = Some("Cổng không hợp lệ".into());
        return;
    };
    f.draft.port = port;
    if f.draft.base_url().is_none() {
        f.error = Some("Địa chỉ máy chủ không hợp lệ".into());
        return;
    }
    f.error = None;
    let draft = f.draft.clone();
    let password = f.password.clone();
    f.pending = Some(Task::spawn(ctx, move || store::sign_in(draft, password)));
}
