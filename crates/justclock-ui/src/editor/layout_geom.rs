use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use justclock_core::{Layer, Theme};

use crate::style::{BG_CONTROL, BG_SURFACE, BORDER_HAIRLINE, TEXT_MUTED, TEXT_SECONDARY};

use super::PreviewBackdrop;

pub(super) fn layer_friendly_label(layer: &Layer) -> &'static str {
    match layer {
        Layer::Text(t) => {
            let c = &t.content;
            let has_h = c.contains("{hour_24}")
                || c.contains("{hour_12}")
                || c.contains("{hour_24_short}")
                || c.contains("{hour_12_short}");
            let has_m = c.contains("{minute}");
            let has_s = c.contains("{second}");
            let has_d = c.contains("{day_");
            let has_dt = c.contains("{date}")
                || c.contains("{date_short}")
                || c.contains("{month_")
                || c.contains("{year}");
            if has_h && has_m {
                "Time"
            } else if has_h {
                "Hours"
            } else if has_m {
                "Minutes"
            } else if has_s && !has_d && !has_dt {
                "Seconds"
            } else if has_d && has_dt {
                "Day & Date"
            } else if has_d {
                "Day"
            } else if has_dt {
                "Date"
            } else {
                "Text"
            }
        }
        Layer::FlipCard(f) => {
            if f.content.contains("{hour") {
                "Hour Card"
            } else if f.content.contains("{minute") {
                "Minute Card"
            } else {
                "Flip Card"
            }
        }
        Layer::Analog(_) => "Analog Dial",
        Layer::DotMatrix(_) => "ASCII / Matrix",
        Layer::Progress(_) => "Progress",
        Layer::Shape(s) => match s.kind {
            justclock_core::ShapeKind::SemiCircle => "Semi-Circle",
            justclock_core::ShapeKind::OpenArc => "Arc",
            justclock_core::ShapeKind::Circle => "Orb",
            justclock_core::ShapeKind::DividerLine => "Line",
            _ => "Shape",
        },
        Layer::CalendarStrip(_) => "Calendar Strip",
        Layer::Barcode(_) => "Barcode",
    }
}

pub(super) fn first_selectable_layer(theme: &Theme) -> Option<usize> {
    theme
        .layers
        .iter()
        .position(|l| l.visible() && matches!(l, Layer::Text(_) | Layer::DotMatrix(_) | Layer::Analog(_) | Layer::FlipCard(_)))
        .or_else(|| (!theme.layers.is_empty()).then_some(0))
}

pub(super) fn paint_preview_backdrop(
    ui: &egui::Ui,
    rect: Rect,
    mode: PreviewBackdrop,
    round_bottom: bool,
) {
    let painter = ui.painter().with_clip_rect(rect);
    let cr = if round_bottom {
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 10,
        }
    } else {
        CornerRadius::ZERO
    };

    match mode {
        PreviewBackdrop::Dark => {
            painter.rect_filled(rect, cr, Color32::from_rgb(13, 14, 18));
            let dot_col = Color32::from_rgba_unmultiplied(255, 255, 255, 20);
            let step = 16.0_f32;
            let mut y = rect.top() + 10.0;
            while y < rect.bottom() - 4.0 {
                let mut x = rect.left() + 12.0;
                while x < rect.right() - 4.0 {
                    painter.circle_filled(Pos2::new(x, y), 0.85, dot_col);
                    x += step;
                }
                y += step;
            }
        }
        PreviewBackdrop::Dusk => {
            // Smooth multi-band atmospheric twilight wallpaper gradient.
            let stops: [(u8, u8, u8); 6] = [
                (20, 26, 44),
                (30, 32, 56),
                (44, 38, 66),
                (58, 43, 68),
                (66, 48, 66),
                (52, 42, 58),
            ];
            let band_h = rect.height() / stops.len() as f32;
            for (i, &(r, g, b)) in stops.iter().enumerate() {
                let top = rect.top() + i as f32 * band_h;
                let bot = if i + 1 == stops.len() {
                    rect.bottom()
                } else {
                    top + band_h + 0.6
                };
                let band = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), bot));
                let band_cr = if i + 1 == stops.len() { cr } else { CornerRadius::ZERO };
                painter.rect_filled(band, band_cr, Color32::from_rgb(r, g, b));
            }
        }
        PreviewBackdrop::Light => {
            painter.rect_filled(rect, cr, Color32::from_rgb(224, 220, 212));
            let dot_col = Color32::from_rgba_unmultiplied(24, 24, 30, 26);
            let step = 16.0_f32;
            let mut y = rect.top() + 10.0;
            while y < rect.bottom() - 4.0 {
                let mut x = rect.left() + 12.0;
                while x < rect.right() - 4.0 {
                    painter.circle_filled(Pos2::new(x, y), 0.85, dot_col);
                    x += step;
                }
                y += step;
            }
        }
        PreviewBackdrop::Grid => {
            let c_a = Color32::from_rgb(22, 23, 28);
            let c_b = Color32::from_rgb(31, 33, 40);
            painter.rect_filled(rect, cr, c_a);
            let cell = 10.0_f32;
            let cols = (rect.width() / cell).ceil() as usize;
            let rows = (rect.height() / cell).ceil() as usize;
            for r in 0..rows {
                for c in 0..cols {
                    if (r + c) % 2 == 1 {
                        let min = Pos2::new(rect.left() + c as f32 * cell, rect.top() + r as f32 * cell);
                        let tile = Rect::from_min_size(min, Vec2::splat(cell));
                        painter.rect_filled(tile, CornerRadius::ZERO, c_b);
                    }
                }
            }
        }
    }
}

pub(super) fn labeled_drag(
    ui: &mut egui::Ui,
    label: &str,
    val: &mut f32,
    speed: f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(BG_CONTROL)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(label).size(10.5).color(TEXT_MUTED));
                changed = ui
                    .add(
                        egui::DragValue::new(val)
                            .speed(speed)
                            .range(range)
                            .max_decimals(0)
                            .suffix(suffix),
                    )
                    .changed();
            });
        });
    changed
}

pub(super) fn mini_action_btn(ui: &mut egui::Ui, label: &str, tip: &str) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(10.5).color(TEXT_SECONDARY))
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(5))
        .min_size(Vec2::new(0.0, 22.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

pub(super) fn snap_layer_to_center(layer: &mut Layer, cw: f32, ch: f32) -> (bool, bool) {
    let thresh = 5.0_f32;
    let mut sx = false;
    let mut sy = false;
    match layer {
        Layer::Text(t) => {
            let bw = t.width.unwrap_or(80.0);
            let bh = (t.size * 1.18).max(20.0);
            if ((t.x + bw * 0.5) - cw * 0.5).abs() <= thresh {
                t.x = (cw - bw) * 0.5;
                sx = true;
            }
            if ((t.y + bh * 0.5) - ch * 0.5).abs() <= thresh {
                t.y = (ch - bh) * 0.5;
                sy = true;
            }
        }
        Layer::Shape(s) => {
            if ((s.x + s.w * 0.5) - cw * 0.5).abs() <= thresh {
                s.x = (cw - s.w) * 0.5;
                sx = true;
            }
            if ((s.y + s.h * 0.5) - ch * 0.5).abs() <= thresh {
                s.y = (ch - s.h) * 0.5;
                sy = true;
            }
        }
        Layer::FlipCard(f) => {
            if ((f.x + f.w * 0.5) - cw * 0.5).abs() <= thresh {
                f.x = (cw - f.w) * 0.5;
                sx = true;
            }
            if ((f.y + f.h * 0.5) - ch * 0.5).abs() <= thresh {
                f.y = (ch - f.h) * 0.5;
                sy = true;
            }
        }
        Layer::Analog(a) => {
            if (a.cx - cw * 0.5).abs() <= thresh {
                a.cx = cw * 0.5;
                sx = true;
            }
            if (a.cy - ch * 0.5).abs() <= thresh {
                a.cy = ch * 0.5;
                sy = true;
            }
        }
        Layer::Progress(p) => {
            if ((p.x + p.w * 0.5) - cw * 0.5).abs() <= thresh {
                p.x = (cw - p.w) * 0.5;
                sx = true;
            }
            if ((p.y + p.h * 0.5) - ch * 0.5).abs() <= thresh {
                p.y = (ch - p.h) * 0.5;
                sy = true;
            }
        }
        Layer::Barcode(b) => {
            if ((b.x + b.w * 0.5) - cw * 0.5).abs() <= thresh {
                b.x = (cw - b.w) * 0.5;
                sx = true;
            }
            if ((b.y + b.h * 0.5) - ch * 0.5).abs() <= thresh {
                b.y = (ch - b.h) * 0.5;
                sy = true;
            }
        }
        Layer::DotMatrix(_) | Layer::CalendarStrip(_) => {}
    }
    (sx, sy)
}

pub(super) fn center_layer_horizontal(layer: &mut Layer, cw: f32) {
    match layer {
        Layer::Text(t) => {
            let bw = t.width.unwrap_or(cw);
            t.x = (cw - bw) * 0.5;
            t.align = justclock_core::TextAlign::Center;
        }
        Layer::Shape(s) => s.x = (cw - s.w) * 0.5,
        Layer::FlipCard(f) => f.x = (cw - f.w) * 0.5,
        Layer::Analog(a) => a.cx = cw * 0.5,
        Layer::Progress(p) => p.x = (cw - p.w) * 0.5,
        Layer::Barcode(b) => b.x = (cw - b.w) * 0.5,
        Layer::CalendarStrip(c) => c.x = (cw - c.w) * 0.5,
        Layer::DotMatrix(d) => d.x = 20.0,
    }
}

pub(super) fn center_layer_vertical(layer: &mut Layer, ch: f32) {
    match layer {
        Layer::Text(t) => {
            let bh = (t.size * 1.18).max(20.0);
            t.y = ((ch - bh) * 0.5).max(0.0);
        }
        Layer::Shape(s) => s.y = (ch - s.h) * 0.5,
        Layer::FlipCard(f) => f.y = (ch - f.h) * 0.5,
        Layer::Analog(a) => a.cy = ch * 0.5,
        Layer::Progress(p) => p.y = (ch - p.h) * 0.5,
        Layer::Barcode(b) => b.y = (ch - b.h) * 0.5,
        Layer::CalendarStrip(c) => c.y = (ch - c.h) * 0.5,
        Layer::DotMatrix(d) => d.y = (ch * 0.14).max(8.0),
    }
}

pub(super) fn shift_layer_unclamped(layer: &mut Layer, dx: f32, dy: f32) {
    match layer {
        Layer::Text(t) => {
            t.x += dx;
            t.y += dy;
        }
        Layer::FlipCard(f) => {
            f.x += dx;
            f.y += dy;
        }
        Layer::Analog(a) => {
            a.cx += dx;
            a.cy += dy;
        }
        Layer::DotMatrix(d) => {
            d.x += dx;
            d.y += dy;
        }
        Layer::Progress(p) => {
            p.x += dx;
            p.y += dy;
        }
        Layer::Shape(s) => {
            s.x += dx;
            s.y += dy;
        }
        Layer::CalendarStrip(c) => {
            c.x += dx;
            c.y += dy;
        }
        Layer::Barcode(b) => {
            b.x += dx;
            b.y += dy;
        }
    }
}

/// Resizes the desktop canvas from any visual edge (`dw_left`, `dw_right`, `dh_top`, `dh_bottom`),
/// shifting layers automatically when resizing from the anchored side so existing elements stay put.
pub(super) fn resize_canvas_edge(
    theme: &mut Theme,
    dw_left: f32,
    dw_right: f32,
    dh_top: f32,
    dh_bottom: f32,
) -> bool {
    let old_w = theme.canvas.width;
    let old_h = theme.canvas.height;
    let flip_x = theme.canvas.flip_x;
    let flip_y = theme.canvas.flip_y;

    let mut shift_x = 0.0_f32;
    let mut shift_y = 0.0_f32;

    if dw_left.abs() >= 0.5 {
        let next_w = (old_w as f32 + dw_left).round().clamp(120.0, 1600.0) as u32;
        let actual = next_w as f32 - old_w as f32;
        theme.canvas.width = next_w;
        if !flip_x {
            shift_x += actual;
        }
    }
    if dw_right.abs() >= 0.5 {
        let cur_w = theme.canvas.width;
        let next_w = (cur_w as f32 + dw_right).round().clamp(120.0, 1600.0) as u32;
        let actual = next_w as f32 - cur_w as f32;
        theme.canvas.width = next_w;
        if flip_x {
            shift_x += actual;
        }
    }
    if dh_top.abs() >= 0.5 {
        let next_h = (old_h as f32 + dh_top).round().clamp(80.0, 1200.0) as u32;
        let actual = next_h as f32 - old_h as f32;
        theme.canvas.height = next_h;
        if !flip_y {
            shift_y += actual;
        }
    }
    if dh_bottom.abs() >= 0.5 {
        let cur_h = theme.canvas.height;
        let next_h = (cur_h as f32 + dh_bottom).round().clamp(80.0, 1200.0) as u32;
        let actual = next_h as f32 - cur_h as f32;
        theme.canvas.height = next_h;
        if flip_y {
            shift_y += actual;
        }
    }

    if shift_x.abs() >= 0.5 || shift_y.abs() >= 0.5 {
        for layer in &mut theme.layers {
            shift_layer_unclamped(layer, shift_x, shift_y);
        }
    }

    theme.canvas.width != old_w || theme.canvas.height != old_h
}

/// Auto-sizes the desktop canvas tightly around all visible layers with `canvas.padding` breathing room.
pub(super) fn fit_canvas_to_layers(theme: &mut Theme) {
    let cw = theme.canvas.width.max(1) as f32;
    let ch = theme.canvas.height.max(1) as f32;
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for layer in &theme.layers {
        if !layer.visible() {
            continue;
        }
        let (lx, ly, lw, lh) = layer_logical_rect(layer, cw, ch, false, false);
        min_x = min_x.min(lx);
        min_y = min_y.min(ly);
        max_x = max_x.max(lx + lw);
        max_y = max_y.max(ly + lh);
    }
    if !min_x.is_finite() || !min_y.is_finite() || max_x <= min_x || max_y <= min_y {
        return;
    }

    let pad = theme.canvas.padding.max(12) as f32;
    let shift_x = pad - min_x;
    let shift_y = pad - min_y;
    for layer in &mut theme.layers {
        shift_layer_unclamped(layer, shift_x, shift_y);
    }
    theme.canvas.width = ((max_x - min_x) + pad * 2.0).round().clamp(120.0, 1600.0) as u32;
    theme.canvas.height = ((max_y - min_y) + pad * 2.0).round().clamp(80.0, 1200.0) as u32;
}

pub(super) fn layer_logical_rect(
    layer: &Layer,
    canvas_w: f32,
    canvas_h: f32,
    flip_x: bool,
    flip_y: bool,
) -> (f32, f32, f32, f32) {
    let (mut x, mut y, w, h) = match layer {
        Layer::Text(t) => {
            let bw = t.width.unwrap_or_else(|| (canvas_w - t.x).clamp(60.0, canvas_w));
            let bh = (t.size * 1.18).max(20.0);
            (t.x, t.y, bw, bh)
        }
        Layer::FlipCard(f) => (f.x, f.y, f.w, f.h),
        Layer::Analog(a) => (a.cx - a.radius, a.cy - a.radius, a.radius * 2.0, a.radius * 2.0),
        Layer::DotMatrix(d) => {
            let bw = (d.content.chars().count().max(4) as f32 * 6.0) * d.dot_spacing;
            let bh = 7.0 * d.dot_spacing;
            (d.x, d.y, bw, bh)
        }
        Layer::Progress(p) => (p.x, p.y, p.w.max(24.0), p.h.max(18.0)),
        Layer::Shape(s) => (s.x, s.y, s.w.max(18.0), s.h.max(18.0)),
        Layer::CalendarStrip(c) => (c.x, c.y, c.w.max(40.0), c.h.max(80.0)),
        Layer::Barcode(b) => (b.x, b.y, b.w.max(40.0), b.h.max(24.0)),
    };
    if flip_x {
        x = canvas_w - (x + w);
    }
    if flip_y {
        y = canvas_h - (y + h);
    }
    (x, y, w, h)
}

pub(super) fn offset_layer_position(layer: &mut Layer, dx: f32, dy: f32, canvas_w: f32, canvas_h: f32) {
    match layer {
        Layer::Text(t) => {
            let bw = t.width.unwrap_or(80.0);
            let min_x = (-bw * 0.45).min(0.0);
            let max_x = (canvas_w - 28.0).max(0.0);
            let min_y = 0.0_f32;
            let max_y = (canvas_h - t.size.min(canvas_h * 0.8)).max(0.0);
            t.x = (t.x + dx).clamp(min_x, max_x);
            t.y = (t.y + dy).clamp(min_y, max_y);
        }
        Layer::FlipCard(f) => {
            f.x = (f.x + dx).clamp(0.0, (canvas_w - f.w).max(0.0));
            f.y = (f.y + dy).clamp(0.0, (canvas_h - f.h).max(0.0));
        }
        Layer::Analog(a) => {
            a.cx = (a.cx + dx).clamp(a.radius * 0.5, (canvas_w - a.radius * 0.5).max(a.radius * 0.5));
            a.cy = (a.cy + dy).clamp(a.radius * 0.5, (canvas_h - a.radius * 0.5).max(a.radius * 0.5));
        }
        Layer::DotMatrix(d) => {
            d.x = (d.x + dx).clamp(0.0, (canvas_w - 40.0).max(0.0));
            d.y = (d.y + dy).clamp(0.0, (canvas_h - 24.0).max(0.0));
        }
        Layer::Progress(p) => {
            p.x = (p.x + dx).clamp(0.0, (canvas_w - p.w).max(0.0));
            p.y = (p.y + dy).clamp(0.0, (canvas_h - p.h).max(0.0));
        }
        Layer::Shape(s) => {
            let min_x = (-s.w * 0.35).min(0.0);
            let max_x = (canvas_w - s.w * 0.35).max(0.0);
            let min_y = (-s.h * 0.35).min(0.0);
            let max_y = (canvas_h - s.h * 0.35).max(0.0);
            s.x = (s.x + dx).clamp(min_x, max_x);
            s.y = (s.y + dy).clamp(min_y, max_y);
        }
        Layer::CalendarStrip(c) => {
            c.x = (c.x + dx).clamp(0.0, (canvas_w - 40.0).max(0.0));
            c.y = (c.y + dy).clamp(0.0, (canvas_h - 80.0).max(0.0));
        }
        Layer::Barcode(b) => {
            b.x = (b.x + dx).clamp(0.0, (canvas_w - b.w).max(0.0));
            b.y = (b.y + dy).clamp(0.0, (canvas_h - b.h).max(0.0));
        }
    }
}

pub(super) fn copy_layer_geometry(dst: &mut Layer, src: &Layer) {
    match (dst, src) {
        (Layer::Text(d), Layer::Text(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.size = s.size;
            d.width = s.width;
            d.align = s.align;
            d.rotation_deg = s.rotation_deg;
            d.arc_radius = s.arc_radius;
            d.opacity = s.opacity;
        }
        (Layer::FlipCard(d), Layer::FlipCard(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.w = s.w;
            d.h = s.h;
            d.size = s.size;
            d.opacity = s.opacity;
        }
        (Layer::Analog(d), Layer::Analog(s)) => {
            d.visible = s.visible;
            d.cx = s.cx;
            d.cy = s.cy;
            d.radius = s.radius;
            d.opacity = s.opacity;
        }
        (Layer::DotMatrix(d), Layer::DotMatrix(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.dot_spacing = s.dot_spacing;
            d.opacity = s.opacity;
        }
        (Layer::Progress(d), Layer::Progress(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.w = s.w;
            d.h = s.h;
            d.opacity = s.opacity;
        }
        (Layer::Shape(d), Layer::Shape(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.w = s.w;
            d.h = s.h;
            d.rotation_deg = s.rotation_deg;
            d.opacity = s.opacity;
        }
        (Layer::CalendarStrip(d), Layer::CalendarStrip(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.w = s.w;
            d.h = s.h;
            d.opacity = s.opacity;
        }
        (Layer::Barcode(d), Layer::Barcode(s)) => {
            d.visible = s.visible;
            d.x = s.x;
            d.y = s.y;
            d.w = s.w;
            d.h = s.h;
            d.opacity = s.opacity;
        }
        _ => {}
    }
}

