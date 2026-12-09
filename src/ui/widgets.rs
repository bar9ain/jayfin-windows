//! Thành phần dùng chung: ảnh, gradient, card poster / card ngang, nút, tiêu đề hàng, hàng cuộn ngang.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Galley, Image, Layout, Mesh, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, text::LayoutJob, vec2,
};
use std::sync::Arc;

use crate::jellyfin::{BaseItem, Client};
use crate::theme::*;

pub const POSTER_W: f32 = 168.0;
pub const WIDE_W: f32 = 320.0;

// ---------------------------------------------------------------- Vẽ cơ bản

/// Cách đặt ảnh vào khung, giữ nguyên tỉ lệ (không bao giờ kéo méo).
#[derive(Clone, Copy, PartialEq)]
pub enum Fit {
    #[allow(dead_code)]
    /// Thu nhỏ để thấy trọn ảnh, phần thừa là nền placeholder (poster, thumbnail).
    Contain,
    /// Phủ kín khung, cắt bớt phần thừa ở giữa (ảnh nền lớn).
    Cover,
}

/// Kích thước gốc của ảnh nếu đã tải xong (đồng thời kích hoạt việc tải).
fn image_size(ctx: &egui::Context, url: &str) -> Option<Vec2> {
    match ctx.try_load_texture(url, egui::TextureOptions::default(), egui::SizeHint::default()) {
        Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
        _ => None,
    }
}

/// Ảnh trong rect theo `fit`, nền placeholder, bo góc. `tint` dùng cho crossfade.
pub fn paint_image_fit(ui: &egui::Ui, rect: Rect, url: Option<&str>, radius: u8, fit: Fit, tint: Color32) {
    let Some(url) = url else { return };
    let Some(size) = image_size(ui.ctx(), url).filter(|s| s.x > 0.0 && s.y > 0.0) else { return };
    let img = Image::new(url).corner_radius(radius).tint(tint);
    let (img_ratio, box_ratio) = (size.x / size.y, rect.width() / rect.height());
    match fit {
        Fit::Contain => {
            let s = if img_ratio > box_ratio {
                vec2(rect.width(), rect.width() / img_ratio)
            } else {
                vec2(rect.height() * img_ratio, rect.height())
            };
            img.fit_to_exact_size(s).paint_at(ui, Rect::from_center_size(rect.center(), s));
        }
        Fit::Cover => {
            // Cắt giữa bằng UV.
            let uv = if img_ratio > box_ratio {
                let w = box_ratio / img_ratio;
                Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
            } else {
                let h = img_ratio / box_ratio;
                Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
            };
            img.uv(uv).fit_to_exact_size(rect.size()).maintain_aspect_ratio(false).paint_at(ui, rect);
        }
    }
}

/// Nền placeholder + ảnh theo `fit`.
pub fn paint_image(ui: &egui::Ui, rect: Rect, url: Option<&str>, radius: u8, fit: Fit) {
    ui.painter().rect_filled(rect, radius, SURFACE);
    paint_image_fit(ui, rect, url, radius, fit, Color32::WHITE);
}

/// Gradient dọc nhiều điểm dừng: `stops` = [(vị trí 0..1, màu)].
pub fn vgradient(ui: &egui::Ui, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (t, c)) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * t;
        mesh.colored_vertex(pos2(rect.left(), y), *c);
        mesh.colored_vertex(pos2(rect.right(), y), *c);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Gradient ngang nhiều điểm dừng.
pub fn hgradient(ui: &egui::Ui, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (t, c)) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * t;
        mesh.colored_vertex(pos2(x, rect.top()), *c);
        mesh.colored_vertex(pos2(x, rect.bottom()), *c);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Lớp phủ chuẩn cho ảnh lớn (hero / detail): tối dần sang trái và xuống dưới.
pub fn backdrop_scrim(ui: &egui::Ui, rect: Rect) {
    let a = |x: f32| BG.gamma_multiply(x);
    vgradient(
        ui,
        rect,
        &[
            (0.0, a(0.6)),
            (0.18, a(0.0)),
            (0.55, a(0.0)),
            (0.85, a(0.8)),
            (1.0, BG),
        ],
    );
    hgradient(
        ui,
        rect,
        &[
            (0.0, a(0.92)),
            (0.35, a(0.65)),
            (0.65, a(0.0)),
            (1.0, a(0.0)),
        ],
    );
}

/// Galley văn bản có ngắt dòng và giới hạn số dòng (thêm "…").
pub fn clamp_galley(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job =
        LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    ui.fonts_mut(|f| f.layout_job(job))
}

pub fn clamp_label(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: Color32, rows: usize) {
    let width = ui.available_width();
    let galley = clamp_galley(ui, text, font, color, width, rows);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// Dòng meta: ★ điểm · năm · [T18] · thời lượng · số mùa.
pub fn meta_row(ui: &mut egui::Ui, item: &BaseItem, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if let Some(r) = item.CommunityRating.filter(|r| *r > 0.0) {
            ui.label(
                RichText::new(format!("★ {r:.1}"))
                    .font(font_bold(size))
                    .color(STAR),
            );
        } else if let Some(c) = item.CriticRating.filter(|c| *c > 0.0) {
            ui.label(
                RichText::new(format!("{}%", c as i64))
                    .font(font_bold(size))
                    .color(STAR),
            );
        }
        if let Some(y) = item.ProductionYear {
            ui.label(RichText::new(y.to_string()).size(size).color(TEXT_2));
        }
        if let Some(o) = item.OfficialRating.as_ref().filter(|o| !o.is_empty()) {
            badge(ui, o, size - 2.0);
        }
        if let Some(t) = item.RunTimeTicks.filter(|t| *t > 0) {
            ui.label(RichText::new(duration(t)).size(size).color(TEXT_2));
        }
        if item.is_series() {
            if let Some(n) = item.ChildCount.filter(|n| *n > 0) {
                ui.label(RichText::new(format!("{n} mùa")).size(size).color(TEXT_2));
            }
        }
    });
}

pub fn duration(ticks: i64) -> String {
    let mins = ticks / 600_000_000;
    if mins >= 60 {
        format!("{}g {}p", mins / 60, mins % 60)
    } else {
        format!("{mins} phút")
    }
}

/// Nhãn viền mảnh (phân loại tuổi…).
pub fn badge(ui: &mut egui::Ui, text: &str, size: f32) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, glass(120)))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(font_bold(size)).color(TEXT_2));
        });
}

/// Nhãn dạng viên thuốc (thể loại).
pub fn chip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(glass(24))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(egui::Margin::symmetric(11, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).color(TEXT_2));
        });
}

// ---------------------------------------------------------------- Card

pub fn hover_t(ui: &egui::Ui, resp: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12)
}

fn card_chrome(ui: &egui::Ui, rect: Rect, t: f32) {
    if t > 0.0 {
        ui.painter().rect_stroke(
            rect,
            RADIUS,
            Stroke::new(2.0, TEXT.gamma_multiply(t * 0.9)),
            StrokeKind::Outside,
        );
    }
}

fn shadow_under(ui: &egui::Ui, rect: Rect, t: f32) {
    if t <= 0.0 {
        return;
    }
    let shadow = egui::Shadow {
        offset: [0, 10],
        blur: 26,
        spread: 0,
        color: Color32::from_black_alpha((180.0 * t) as u8),
    };
    ui.painter().add(shadow.as_shape(rect, RADIUS));
}

fn progress_bar(ui: &egui::Ui, rect: Rect, progress: f32) {
    let bar = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.bottom() - 11.0),
        vec2(rect.width() - 20.0, 4.0),
    );
    ui.painter().rect_filled(bar, 2, glass(70));
    let mut done = bar;
    done.set_width((bar.width() * progress).max(4.0));
    ui.painter().rect_filled(done, 2, RED);
}

fn played_badge(ui: &egui::Ui, rect: Rect) {
    let c = rect.right_top() + vec2(-16.0, 16.0);
    ui.painter().circle_filled(c, 10.0, RED);
    // Dấu ✓ vẽ bằng path.
    let s = 4.5;
    ui.painter().line(
        vec![
            c + vec2(-s, 0.0),
            c + vec2(-s * 0.25, s * 0.75),
            c + vec2(s, -s * 0.7),
        ],
        Stroke::new(2.0, Color32::WHITE),
    );
}

fn caption(ui: &mut egui::Ui, width: f32, title: &str, sub: Option<String>) {
    let g = clamp_galley(ui, title, font_bold(14.0), TEXT, width, 1);
    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, TEXT);
    let sub = sub.filter(|s| !s.is_empty()).unwrap_or_else(|| " ".into());
    let g = clamp_galley(ui, &sub, font(12.5), MUTED, width, 1);
    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, MUTED);
}

/// Card poster dọc 2:3. Trả `true` khi click.
pub fn poster_card(ui: &mut egui::Ui, client: &Client, item: &BaseItem, width: f32) -> bool {
    let height = width * 1.5;
    ui.allocate_ui_with_layout(
        vec2(width, height + 48.0),
        Layout::top_down(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            let t = hover_t(ui, &resp);
            let rect = rect.translate(vec2(0.0, -4.0 * t));
            shadow_under(ui, rect, t);
            let url = item.poster_url(client, (width * 2.0) as u32);
            paint_image(ui, rect, url.as_deref(), RADIUS, Fit::Cover);
            if url.is_none() {
                let g = clamp_galley(ui, item.name(), font_bold(14.0), MUTED, width - 24.0, 4);
                ui.painter()
                    .galley(rect.center() - g.size() / 2.0, g, MUTED);
            }
            if let Some(p) = item.progress() {
                vgradient(
                    ui,
                    rect,
                    &[
                        (0.72, Color32::TRANSPARENT),
                        (1.0, Color32::from_black_alpha(170)),
                    ],
                );
                progress_bar(ui, rect, p);
            }
            if item.UserData.as_ref().and_then(|u| u.Played) == Some(true) {
                played_badge(ui, rect);
            }
            card_chrome(ui, rect, t);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.add_space(8.0);
            let sub = if item.is_folder_like() {
                item.ChildCount.map(|c| format!("{c} mục"))
            } else {
                item.ProductionYear
                    .map(|y| y.to_string())
                    .or_else(|| item.episode_label())
            };
            caption(ui, width, item.name(), sub);
            resp.clicked()
        },
    )
    .inner
}

fn wide_image_url(client: &Client, item: &BaseItem, w: u32) -> Option<String> {
    if item.is_episode() {
        item.ImageTags
            .as_ref()
            .and_then(|tags| tags.get("Primary"))
            .map(|tag| client.image_url(&item.Id, "Primary", Some(tag), Some(w)))
            .or_else(|| item.backdrop_url(client, w))
    } else {
        item.backdrop_url(client, w)
    }
}

/// Card ngang 16:9 (Xem tiếp, tập phim). Trả `true` khi click.
pub fn wide_card(
    ui: &mut egui::Ui,
    client: &Client,
    item: &BaseItem,
    width: f32,
    with_caption: bool,
) -> bool {
    let height = width * 9.0 / 16.0;
    let total = if with_caption { height + 50.0 } else { height };
    ui.allocate_ui_with_layout(vec2(width, total), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let t = hover_t(ui, &resp);
        let rect = rect.translate(vec2(0.0, -3.0 * t));
        shadow_under(ui, rect, t);
        let url = wide_image_url(client, item, (width * 2.0) as u32);
        paint_image(ui, rect, url.as_deref(), RADIUS, Fit::Cover);
        vgradient(
            ui,
            rect,
            &[
                (0.5, Color32::TRANSPARENT),
                (1.0, Color32::from_black_alpha(200)),
            ],
        );

        // Logo nhỏ góc dưới trái cho phim (như ResumeCard bên iOS).
        if !item.is_episode() {
            // Chỉ vẽ khi logo đã tải được (logo lỗi/404 → bỏ qua thay vì hiện dấu ⚠).
            if let Some(logo) = item.logo_url(client, 400) {
                if let Some(img) = image_size(ui.ctx(), &logo).filter(|s| s.x > 0.0 && s.y > 0.0) {
                    // Co vào khung tối đa, giữ tỉ lệ; neo góc dưới trái.
                    let max = vec2(width * 0.42, height * 0.3);
                    let s = (max.x / img.x).min(max.y / img.y);
                    let size = img * s;
                    let lr =
                        Rect::from_min_size(rect.left_bottom() + vec2(14.0, -size.y - 22.0), size);
                    Image::new(logo).paint_at(ui, lr);
                }
            }
        }
        if let Some(p) = item.progress() {
            progress_bar(ui, rect, p);
        }
        if item.UserData.as_ref().and_then(|u| u.Played) == Some(true) {
            played_badge(ui, rect);
        }
        if t > 0.0 {
            ui.painter()
                .rect_filled(rect, RADIUS, Color32::from_black_alpha((60.0 * t) as u8));
            // Series mở trang chi tiết, không phát ngay → không vẽ ▶.
            if !item.is_series() {
                play_glyph(ui, rect.center(), 24.0, t);
            }
        }
        card_chrome(ui, rect, t);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if with_caption {
            ui.add_space(8.0);
            let left = remaining(item);
            let (title, sub) = if item.is_episode() {
                let ep = [item.episode_label(), item.Name.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                (item.SeriesName.clone().unwrap_or_default(), ep)
            } else {
                (
                    item.name().to_string(),
                    item.ProductionYear
                        .map(|y| y.to_string())
                        .unwrap_or_default(),
                )
            };
            let sub = match left {
                Some(l) if !sub.is_empty() => format!("{sub} · {l}"),
                Some(l) => l,
                None => sub,
            };
            caption(ui, width, &title, Some(sub));
        }
        resp.clicked()
    })
    .inner
}

/// "còn 42 phút" từ vị trí đang xem.
pub fn remaining(item: &BaseItem) -> Option<String> {
    let total = item.RunTimeTicks?;
    let pos = item
        .UserData
        .as_ref()?
        .PlaybackPositionTicks
        .filter(|p| *p > 0)?;
    let mins = ((total - pos).max(0) / 600_000_000).max(1);
    Some(if mins >= 60 {
        format!("còn {}g {}p", mins / 60, mins % 60)
    } else {
        format!("còn {mins} phút")
    })
}

/// Vòng tròn mờ với tam giác ▶ vẽ bằng path.
pub fn play_glyph(ui: &egui::Ui, c: egui::Pos2, r: f32, alpha: f32) {
    ui.painter()
        .circle_filled(c, r, Color32::from_black_alpha((140.0 * alpha) as u8));
    ui.painter()
        .circle_stroke(c, r, Stroke::new(1.5, TEXT.gamma_multiply(alpha)));
    play_triangle(
        ui.painter(),
        c + vec2(1.5, 0.0),
        r * 0.38,
        TEXT.gamma_multiply(alpha),
    );
}

pub fn play_triangle(p: &egui::Painter, c: egui::Pos2, s: f32, color: Color32) {
    let pts = vec![
        c + vec2(-s * 0.6, -s),
        c + vec2(-s * 0.6, s),
        c + vec2(s, 0.0),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

// ---------------------------------------------------------------- Nút

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Primary,
    Glass,
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Nút lớn bo tròn hoàn toàn. `play` = vẽ ▶ trước nhãn.
pub fn button(ui: &mut egui::Ui, kind: Btn, label: &str, play: bool, enabled: bool) -> bool {
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font_bold(15.0), TEXT));
    let icon_w = if play { 22.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_w + 48.0, 46.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let t = if enabled { hover_t(ui, &resp) } else { 0.0 };
    let (mut fill, fg) = match (kind, enabled) {
        (_, false) => (SURFACE_2, MUTED),
        (Btn::Primary, _) => (lerp(RED, RED_HOVER, t), Color32::WHITE),
        (Btn::Glass, _) => (glass((38.0 + 30.0 * t) as u8), TEXT),
    };
    if enabled && kind == Btn::Primary && resp.is_pointer_button_down_on() {
        fill = RED_PRESSED;
    }
    ui.painter().rect_filled(rect, 23, fill);
    let mut x = rect.left() + 24.0;
    if play {
        play_triangle(ui.painter(), pos2(x + 6.0, rect.center().y), 7.0, fg);
        x += icon_w;
    }
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley_with_override_text_color(pos2(x, y), galley, fg);
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Nút tròn nhỏ chứa một ký tự (‹ › …).
pub fn icon_button(ui: &mut egui::Ui, glyph: &str, size: f32, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let t = if enabled { hover_t(ui, &resp) } else { 0.0 };
    let bg = if enabled {
        glass((22.0 + 36.0 * t) as u8)
    } else {
        glass(10)
    };
    ui.painter().circle_filled(rect.center(), size / 2.0, bg);
    let color = if enabled {
        TEXT
    } else {
        MUTED.gamma_multiply(0.5)
    };
    ui.painter().text(
        rect.center() + vec2(0.0, -1.5),
        Align2::CENTER_CENTER,
        glyph,
        font_bold(size * 0.62),
        color,
    );
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Link chữ nhỏ (Xem tất cả).
pub fn text_link(ui: &mut egui::Ui, label: &str) -> bool {
    let resp = ui.add(
        egui::Label::new(RichText::new(label).size(13.5).color(MUTED))
            .sense(Sense::click())
            .selectable(false),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().hline(
            resp.rect.x_range(),
            resp.rect.bottom(),
            Stroke::new(1.0, MUTED),
        );
    }
    resp.clicked()
}

// ---------------------------------------------------------------- Hàng cuộn ngang

/// Tiêu đề hàng + nút ‹ › + "Xem tất cả" (tuỳ chọn). Gọi ngay trước `shelf` cùng `id`.
/// Trả `true` khi bấm "Xem tất cả".
pub fn shelf_header(ui: &mut egui::Ui, id: &str, title: &str, see_all: bool) -> bool {
    let mut clicked = false;
    let key = egui::Id::unique(("shelf", id));
    let (left_ok, right_ok) = ui.data(|d| {
        d.get_temp::<(bool, bool)>(key.with("can"))
            .unwrap_or((false, false))
    });
    ui.horizontal(|ui| {
        ui.set_width(ui.available_width() - PAGE_X);
        let title_resp = ui.add(
            egui::Label::new(RichText::new(title).font(font_bold(20.0)).color(TEXT))
                .sense(if see_all {
                    Sense::click()
                } else {
                    Sense::hover()
                })
                .selectable(false),
        );
        if see_all && title_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        clicked |= title_resp.clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let step = ui.ctx().content_rect().width() * 0.7;
            if left_ok || right_ok {
                if icon_button(ui, "›", 30.0, right_ok).clicked() {
                    ui.data_mut(|d| d.insert_temp(key.with("delta"), -step));
                }
                if icon_button(ui, "‹", 30.0, left_ok).clicked() {
                    ui.data_mut(|d| d.insert_temp(key.with("delta"), step));
                }
                ui.add_space(8.0);
            }
            if see_all {
                clicked |= text_link(ui, "Xem tất cả");
            }
        });
    });
    clicked
}

/// Hàng cuộn ngang không thanh cuộn; cuộn bằng nút ở header, Shift+lăn chuột hoặc kéo touchpad.
pub fn shelf(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let key = egui::Id::unique(("shelf", id));
    let delta: Option<f32> = ui.data_mut(|d| d.remove_temp(key.with("delta")));
    let out = egui::ScrollArea::horizontal()
        .id_salt(key)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            if let Some(dx) = delta {
                ui.scroll_with_delta_animation(
                    vec2(dx, 0.0),
                    egui::style::ScrollAnimation::duration(0.35),
                );
            }
            // Chừa chỗ phía trên để card nhấc lên khi hover không bị cắt.
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                add(ui);
                ui.add_space(PAGE_X - 16.0);
            });
        });
    let x = out.state.clamped_offset().x;
    let max = (out.content_size.x - out.inner_rect.width()).max(0.0);
    ui.data_mut(|d| d.insert_temp(key.with("can"), (x > 1.0, x < max - 1.0)));
}

// ---------------------------------------------------------------- Khác

pub fn error_text(ui: &mut egui::Ui, err: &str) {
    ui.label(RichText::new(err).color(ERROR).size(13.5));
}

pub fn center_spinner(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(80.0);
        ui.add(egui::Spinner::new().size(28.0).color(RED));
    });
}

/// Trạng thái trống / lỗi giữa trang. Trả `true` khi bấm nút.
pub fn empty_state(
    ui: &mut egui::Ui,
    title: &str,
    detail: Option<&str>,
    button_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(110.0);
        ui.label(RichText::new(title).font(font_bold(18.0)).color(TEXT));
        if let Some(d) = detail {
            ui.add_space(4.0);
            ui.label(RichText::new(d).size(13.5).color(MUTED));
        }
        if let Some(b) = button_label {
            ui.add_space(18.0);
            clicked = button(ui, Btn::Glass, b, false, true);
        }
    });
    clicked
}

/// Bắt đầu tải (nếu chưa) và cho biết ảnh ở `url` đã sẵn sàng để vẽ chưa.
pub fn image_ready(ctx: &egui::Context, url: &str) -> bool {
    matches!(
        ctx.try_load_texture(
            url,
            egui::TextureOptions::default(),
            egui::SizeHint::default()
        ),
        Ok(egui::load::TexturePoll::Ready { .. })
    )
}

/// Vẽ nội dung trong một rect cố định (đè lên ảnh) mà **không** chiếm chỗ trong layout cha.
/// `scope_builder` thì có cấp phát vào layout cha, làm nội dung phía sau bị kéo lên.
pub fn overlay<R>(ui: &mut egui::Ui, builder: egui::UiBuilder, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mut child = ui.new_child(builder);
    add(&mut child)
}
