//! Kiểu phụ đề (port `SubtitleStyle.swift`), lưu ở `%APPDATA%\Jayfin\subtitle-style.json`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    /// Rỗng = mặc định của mpv (sans-serif).
    pub font: String,
    pub size: f64,
    pub bold: bool,
    /// `#RRGGBBAA`
    pub text_color: String,
    pub border_size: f64,
    pub border_color: String,
    pub shadow_offset: f64,
    pub shadow_color: String,
    pub box_bg: bool,
    pub box_color: String,
    pub margin_y: f64,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font: String::new(),
            size: 46.0,
            bold: false,
            text_color: "#FFFFFFFF".into(),
            border_size: 2.5,
            border_color: "#000000FF".into(),
            shadow_offset: 1.0,
            shadow_color: "#00000099".into(),
            box_bg: false,
            box_color: "#00000099".into(),
            margin_y: 34.0,
        }
    }
}

/// Font có sẵn trên Windows 10/11 và đủ dấu tiếng Việt.
pub const FONTS: [&str; 10] = [
    "",
    "Segoe UI",
    "Arial",
    "Tahoma",
    "Verdana",
    "Calibri",
    "Trebuchet MS",
    "Georgia",
    "Times New Roman",
    "Consolas",
];

fn path() -> std::path::PathBuf {
    crate::store::data_dir().join("subtitle-style.json")
}

impl SubtitleStyle {
    pub fn load() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let p = path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }

    /// Tên option mpv → giá trị.
    pub fn mpv_options(&self) -> Vec<(&'static str, String)> {
        vec![
            (
                "sub-font",
                if self.font.is_empty() {
                    "sans-serif".into()
                } else {
                    self.font.clone()
                },
            ),
            ("sub-font-size", format!("{:.0}", self.size)),
            ("sub-bold", if self.bold { "yes" } else { "no" }.into()),
            ("sub-color", mpv_color(&self.text_color)),
            (
                "sub-border-style",
                if self.box_bg {
                    "background-box"
                } else {
                    "outline-and-shadow"
                }
                .into(),
            ),
            (
                "sub-border-size",
                format!("{:.1}", if self.box_bg { 0.0 } else { self.border_size }),
            ),
            ("sub-border-color", mpv_color(&self.border_color)),
            ("sub-outline-color", mpv_color(&self.border_color)),
            (
                "sub-shadow-offset",
                format!("{:.1}", if self.box_bg { 0.0 } else { self.shadow_offset }),
            ),
            ("sub-shadow-color", mpv_color(&self.shadow_color)),
            ("sub-back-color", mpv_color(&self.box_color)),
            ("sub-margin-y", format!("{:.0}", self.margin_y)),
        ]
    }
}

/// `#RRGGBBAA` → `#AARRGGBB` của mpv.
fn mpv_color(hex: &str) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() == 8 {
        format!("#{}{}", &h[6..], &h[..6])
    } else {
        format!("#{h}")
    }
}

pub fn parse_color(hex: &str) -> eframe::egui::Color32 {
    let h = hex.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0xFFFF_FFFF);
    let v = if h.len() == 6 { (v << 8) | 0xFF } else { v };
    let [r, g, b, a] = v.to_be_bytes();
    eframe::egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn color_hex(c: eframe::egui::Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(mpv_color("#00000099"), "#99000000");
        assert_eq!(color_hex(parse_color("#112233FF")), "#112233FF");
        assert_eq!(color_hex(parse_color("#00000099")), "#00000099");
    }
}
