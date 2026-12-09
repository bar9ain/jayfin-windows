//! Màu sắc + font + style. Bảng màu theo `Design/logo/kit/GUIDELINES.md` của Jayfin.
//! App luôn dùng giao diện tối, bất kể Windows đang ở light hay dark mode.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Theme, ThemePreference, Vec2,
};

pub const RED: Color32 = Color32::from_rgb(255, 59, 48); // Jayfin Red #FF3B30
pub const RED_HOVER: Color32 = Color32::from_rgb(255, 90, 74); // #FF5A4A
pub const RED_PRESSED: Color32 = Color32::from_rgb(217, 0, 27); // #D9001B
pub const BG: Color32 = Color32::from_rgb(10, 10, 12);
pub const SURFACE: Color32 = Color32::from_rgb(26, 26, 30);
pub const SURFACE_2: Color32 = Color32::from_rgb(36, 36, 41);
pub const SURFACE_3: Color32 = Color32::from_rgb(48, 48, 54);
pub const BORDER: Color32 = Color32::from_rgb(44, 44, 50);
pub const TEXT: Color32 = Color32::from_rgb(244, 244, 246);
pub const TEXT_2: Color32 = Color32::from_rgb(200, 200, 206);
pub const MUTED: Color32 = Color32::from_rgb(140, 140, 150);
pub const STAR: Color32 = Color32::from_rgb(255, 196, 61);
pub const ERROR: Color32 = Color32::from_rgb(255, 105, 97);

pub const RADIUS: u8 = 10;
pub const PAGE_X: f32 = 40.0;
pub const TOP_BAR_H: f32 = 64.0;

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Nền trong suốt màu trắng (glass) dùng cho nút phụ trên ảnh.
pub fn glass(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

/// Segoe UI (đủ tiếng Việt) + Segoe UI Symbol cho ★ ▶ …, có trên mọi bản Windows 10/11.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let load = |file: &str| std::fs::read(format!(r"{dir}\Fonts\{file}")).ok();

    let add = |fonts: &mut FontDefinitions, name: &str, file: &str| -> bool {
        match load(file) {
            Some(bytes) => {
                fonts
                    .font_data
                    .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let has_regular = add(&mut fonts, "segoe", "segoeui.ttf");
    let has_symbol = add(&mut fonts, "segoe-sym", "seguisym.ttf");
    let has_bold =
        add(&mut fonts, "segoe-sb", "seguisb.ttf") || add(&mut fonts, "segoe-sb", "segoeuib.ttf");

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut i = 0;
    if has_regular {
        prop.insert(i, "segoe".into());
        i += 1;
    }
    if has_symbol {
        prop.insert(i, "segoe-sym".into());
    }
    let mut bold_chain: Vec<String> = Vec::new();
    if has_bold {
        bold_chain.push("segoe-sb".into());
    }
    bold_chain.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(bold(), bold_chain);
    ctx.set_fonts(fonts);

    ctx.set_theme(ThemePreference::Dark);
    ctx.set_visuals_of(Theme::Dark, visuals());
    ctx.style_mut_of(Theme::Dark, |s| {
        s.text_styles.insert(TextStyle::Body, font(14.5));
        s.text_styles.insert(TextStyle::Button, font(14.5));
        s.text_styles.insert(TextStyle::Small, font(12.0));
        s.text_styles.insert(TextStyle::Heading, font_bold(26.0));
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.interact_size.y = 30.0;
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating_width = 3.0;
        s.spacing.scroll.floating_allocated_width = 0.0;
        s.animation_time = 0.12;
    });
}

fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.dark_mode = true;
    v.image_loading_spinners = false;
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(RADIUS);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.text_edit_bg_color = Some(SURFACE);
    v.code_bg_color = SURFACE_2;
    v.override_text_color = None;
    v.weak_text_color = Some(MUTED);
    v.hyperlink_color = RED;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(255, 59, 48, 90);
    v.selection.stroke = Stroke::new(1.0, RED);
    v.text_cursor.stroke = Stroke::new(2.0, RED);

    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = SURFACE;
    w.noninteractive.weak_bg_fill = SURFACE;
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_2);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = SURFACE_2;
    w.inactive.weak_bg_fill = SURFACE_2;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = SURFACE_3;
    w.hovered.weak_bg_fill = SURFACE_3;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = SURFACE_3;
    w.active.weak_bg_fill = SURFACE_3;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.5, TEXT);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = SURFACE_3;
    w.open.weak_bg_fill = SURFACE_3;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, TEXT);
    w.open.corner_radius = r;
    v
}
