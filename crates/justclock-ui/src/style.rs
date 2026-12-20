use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, IconData, Margin, Stroke,
    Style, TextStyle, Visuals,
};

const UI_SANS_BYTES: &[u8] = include_bytes!("../../../assets/fonts/PlusJakartaSans-Medium.ttf");
const UI_MONO_BYTES: &[u8] = include_bytes!("../../../assets/fonts/DMMono-Regular.ttf");

/// Neutral monochrome dark utility palette (Windows 11 Fluent / Swiss minimalist).
pub const BG_WINDOW: Color32 = Color32::from_rgb(20, 20, 23);
pub const BG_HEADER: Color32 = Color32::from_rgb(24, 24, 28);
pub const BG_SURFACE: Color32 = Color32::from_rgb(28, 28, 33);
pub const BG_WELL: Color32 = Color32::from_rgb(15, 15, 18);
pub const BG_CONTROL: Color32 = Color32::from_rgb(38, 38, 44);
pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(49, 49, 57);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(44, 44, 52);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(36, 36, 43);
pub const BORDER_ACTIVE: Color32 = Color32::from_rgb(244, 244, 245);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 244, 246);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(156, 156, 168);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(112, 112, 124);
pub const ACCENT_FILL: Color32 = Color32::from_rgb(244, 244, 246);
pub const ACCENT_INK: Color32 = Color32::from_rgb(18, 18, 20);
pub const STATUS_LIVE: Color32 = Color32::from_rgb(52, 211, 153);

/// Builds a crisp antialiased 64x64 monochrome Swiss clock icon for the Settings titlebar & taskbar.
#[must_use]
pub fn app_window_icon() -> IconData {
    const SIZE: u32 = 64;
    let mut rgba = vec![0_u8; (SIZE * SIZE * 4) as usize];
    let cx = 31.5_f32;
    let cy = 31.5_f32;
    let outer_r = 28.0_f32;
    let inner_r = 23.2_f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;

            let dial_cov = (outer_r - dist).clamp(0.0, 1.0);
            if dial_cov <= 0.001 {
                continue;
            }

            // Base charcoal dial (#16161A)
            let mut r = 22.0_f32;
            let mut g = 22.0_f32;
            let mut b = 26.0_f32;
            let a = (dial_cov * 255.0).round();

            // Crisp ivory bezel ring (#F4F4F6)
            let ring_cov = (dist - inner_r).clamp(0.0, 1.0);
            // Iconic 10:10 hour hand
            let h_proj = dx * -0.82 + dy * -0.57;
            let h_perp = (dx * -0.57 - dy * -0.82).abs();
            let h_end = ((h_proj - 12.5).max(0.0).powi(2) + h_perp.powi(2)).sqrt();
            let h_cov = if (0.0..=12.5).contains(&h_proj) {
                (2.4 - h_perp).clamp(0.0, 1.0)
            } else if h_proj > 12.5 {
                (2.4 - h_end).clamp(0.0, 1.0)
            } else {
                0.0
            };
            // Minute hand
            let m_proj = dx * 0.78 + dy * -0.62;
            let m_perp = (dx * -0.62 - dy * 0.78).abs();
            let m_end = ((m_proj - 17.5).max(0.0).powi(2) + m_perp.powi(2)).sqrt();
            let m_cov = if (0.0..=17.5).contains(&m_proj) {
                (2.0 - m_perp).clamp(0.0, 1.0)
            } else if m_proj > 17.5 {
                (2.0 - m_end).clamp(0.0, 1.0)
            } else {
                0.0
            };
            // Center pivot dot
            let pin_cov = (3.6 - dist).clamp(0.0, 1.0);

            let fg = ring_cov.max(h_cov).max(m_cov).max(pin_cov);
            r = r + (244.0 - r) * fg;
            g = g + (244.0 - g) * fg;
            b = b + (246.0 - b) * fg;

            rgba[idx] = r.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = a.clamp(0.0, 255.0) as u8;
        }
    }

    IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

/// Installs embedded Plus Jakarta Sans + DM Mono directly into `egui` so the Settings UI
/// stays 100% standalone portable even without `eframe/default_fonts` or an external `assets/` dir.
pub fn install_studio_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "ui_sans".to_owned(),
        Arc::new(FontData::from_static(UI_SANS_BYTES)),
    );
    fonts.font_data.insert(
        "ui_mono".to_owned(),
        Arc::new(FontData::from_static(UI_MONO_BYTES)),
    );

    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "ui_sans".to_owned());
        list.push("ui_mono".to_owned());
    }
    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
        list.insert(0, "ui_mono".to_owned());
        list.push("ui_sans".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn apply_studio_theme(ctx: &egui::Context) {
    install_studio_fonts(ctx);

    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.panel_fill = BG_WINDOW;
    visuals.window_fill = BG_SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(16, 16, 18);
    visuals.faint_bg_color = BG_HEADER;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(244, 244, 245, 36);
    visuals.selection.stroke = Stroke::new(1.0_f32, BORDER_ACTIVE);

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = BG_HEADER;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(92, 92, 102));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = Color32::from_rgb(62, 62, 70);
    visuals.widgets.active.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BORDER_ACTIVE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.slider_width = 240.0;
    style.spacing.interact_size = egui::vec2(40.0, 26.0);

    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.0));

    ctx.set_style(style);
}
