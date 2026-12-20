use std::f32::consts::TAU;

use egui::{
    Color32, ColorImage, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, TextureHandle,
    Vec2,
};
use justclock_core::Rgba;

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BG_CONTROL_HOVER, BG_SURFACE, BG_WELL, BORDER_ACTIVE,
    BORDER_HAIRLINE, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub(super) fn hex_to_color32(hex: &str) -> Color32 {
    let rgba = Rgba::parse_hex(hex).unwrap_or(Rgba::WHITE);
    Color32::from_rgba_unmultiplied(rgba.r, rgba.g, rgba.b, rgba.a)
}

pub(super) fn color32_to_hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba::new(r, g, b, a).to_hex()
}

pub(super) fn section_card(
    ui: &mut egui::Ui,
    title: &str,
    min_height: Option<f32>,
    body: impl FnOnce(&mut egui::Ui),
) {
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(h) = min_height {
                ui.set_min_height(h);
            }
            ui.label(
                RichText::new(title)
                    .size(13.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(12.0);
            body(ui);
        });
}

/// Subtle 1px horizontal divider inside cards.
pub(super) fn row_divider(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// Fixed-axis setting row (`128px` left label + right controls) so all controls lock onto one X-axis.
pub(super) fn setting_row(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(128.0, 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(128.0);
                ui.label(RichText::new(label).size(12.5).color(TEXT_SECONDARY));
            },
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            body(ui);
        });
    });
}

pub(super) fn setting_row_compact(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(68.0, 26.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(68.0);
                ui.label(RichText::new(label).size(12.5).color(TEXT_SECONDARY));
            },
        );
        ui.horizontal(|ui| {
            body(ui);
        });
    });
}

/// Unified recessed segmented control for mutually exclusive choices (macOS HIG / Linear pattern).
pub(super) fn segmented_control<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
    min_item_w: f32,
) -> Option<T> {
    let mut picked = None;
    Frame::new()
        .fill(BG_WELL)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for &(val, label) in options {
                    let active = current == val;
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .size(12.0)
                            .strong()
                            .color(if active { ACCENT_INK } else { TEXT_SECONDARY }),
                    )
                    .fill(if active {
                        ACCENT_FILL
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(5))
                    .min_size(Vec2::new(min_item_w, 24.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        picked = Some(val);
                    }
                }
            });
        });
    picked
}

/// Crisp toggleable chip button (28px height) replacing scattered checkboxes for multi-toggle groups.
pub(super) fn toggle_chip(ui: &mut egui::Ui, active: bool, label: &str) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(12.0)
            .color(if active { ACCENT_INK } else { TEXT_PRIMARY }),
    )
    .fill(if active { ACCENT_FILL } else { BG_CONTROL })
    .stroke(Stroke::new(
        1.0_f32,
        if active { ACCENT_FILL } else { BORDER_HAIRLINE },
    ))
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(0.0, 26.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Crisp vector pill toggle switch centered in a 26px slot for optical baseline alignment.
pub(super) fn toggle_switch(ui: &mut egui::Ui, on: bool) -> bool {
    let (slot, resp) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = Rect::from_center_size(slot.center(), Vec2::new(36.0, 20.0));

    let track_bg = if on {
        ACCENT_FILL
    } else if resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_CONTROL
    };
    let track_border = if on {
        ACCENT_FILL
    } else if resp.hovered() {
        Color32::from_rgb(92, 92, 102)
    } else {
        BORDER_HAIRLINE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        track_bg,
        Stroke::new(1.0_f32, track_border),
        egui::StrokeKind::Inside,
    );

    let thumb_r = 7.0_f32;
    let thumb_x = if on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    let thumb_color = if on { ACCENT_INK } else { TEXT_SECONDARY };
    ui.painter()
        .circle_filled(Pos2::new(thumb_x, rect.center().y), thumb_r, thumb_color);

    resp.clicked()
}

/// Full-width desktop settings row with title, concise subtitle, and flush-right toggle switch.
pub(super) fn behavior_toggle_row(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).size(12.5).strong().color(TEXT_PRIMARY));
            ui.label(RichText::new(subtitle).size(11.5).color(TEXT_MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if toggle_switch(ui, *value) {
                *value = !*value;
                changed = true;
            }
        });
    });
    changed
}

/// Clean palette swatch button with dual primary+accent color dots, active state, and mood tooltip.
pub(super) fn paint_palette_chip(
    ui: &mut egui::Ui,
    name: &str,
    mood: &str,
    primary: Rgba,
    accent: Rgba,
    active: bool,
) -> bool {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        egui::FontId::proportional(11.5),
        TEXT_PRIMARY,
    );
    let desired = Vec2::new(galley.size().x + 36.0, 27.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(mood);
    let bg = if active || resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_CONTROL
    };
    let border = if active {
        ACCENT_FILL
    } else if resp.hovered() {
        BORDER_ACTIVE
    } else {
        BORDER_HAIRLINE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let pri_center = Pos2::new(rect.left() + 11.5, rect.center().y);
    let acc_center = Pos2::new(rect.left() + 19.5, rect.center().y);
    ui.painter().circle_filled(
        pri_center,
        4.0,
        Color32::from_rgb(primary.r, primary.g, primary.b),
    );
    ui.painter().circle_stroke(
        pri_center,
        4.0,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 55)),
    );
    ui.painter().circle_filled(
        acc_center,
        4.0,
        Color32::from_rgb(accent.r, accent.g, accent.b),
    );
    ui.painter().circle_stroke(
        acc_center,
        4.0,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 90)),
    );

    let text_pos = Pos2::new(rect.left() + 28.0, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, TEXT_PRIMARY);
    resp.clicked()
}

/// Minimalist smooth vector arc-spinner for initial loading & font reload feedback.
pub(super) fn paint_loading_spinner(ui: &mut egui::Ui, ctx: &egui::Context, diameter: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), egui::Sense::hover());
    let center = rect.center();
    let radius = (diameter * 0.5) - 2.5;
    let painter = ui.painter();

    painter.circle_stroke(center, radius, Stroke::new(2.2_f32, BORDER_HAIRLINE));

    let time = ctx.input(|i| i.time) as f32;
    let start_angle = (time * 4.4) % TAU;
    let sweep = TAU * 0.62;
    const SEGMENTS: usize = 24;
    let mut points = Vec::with_capacity(SEGMENTS + 1);
    for i in 0..=SEGMENTS {
        let a = start_angle + sweep * (i as f32 / SEGMENTS as f32);
        points.push(Pos2::new(
            center.x + radius * a.cos(),
            center.y + radius * a.sin(),
        ));
    }
    painter.add(egui::Shape::line(
        points,
        Stroke::new(2.4_f32, ACCENT_FILL),
    ));
    ctx.request_repaint();
}

pub(super) fn paint_texture_fitted(ui: &egui::Ui, tex: &TextureHandle, bounds: Rect, dpr: f32) -> Option<Rect> {
    let px_sz = tex.size_vec2();
    if px_sz.x <= 0.0 || px_sz.y <= 0.0 {
        return None;
    }
    let logical_sz = px_sz / dpr.max(1.0);
    let scale = (bounds.width() / logical_sz.x)
        .min(bounds.height() / logical_sz.y)
        .min(1.0);
    let draw_sz = logical_sz * scale;
    let img_rect = Rect::from_center_size(bounds.center(), draw_sz);
    ui.painter().image(
        tex.id(),
        img_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    Some(img_rect)
}

pub(super) fn pixmap_to_color_image(pix: &tiny_skia::Pixmap) -> ColorImage {
    let w = pix.width() as usize;
    let h = pix.height() as usize;
    let mut rgba = vec![0_u8; w * h * 4];
    for (dst, src) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pix.data().as_chunks::<4>().0.iter())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let af = f32::from(a) / 255.0;
            dst[0] = (f32::from(src[0]) / af).round().clamp(0.0, 255.0) as u8;
            dst[1] = (f32::from(src[1]) / af).round().clamp(0.0, 255.0) as u8;
            dst[2] = (f32::from(src[2]) / af).round().clamp(0.0, 255.0) as u8;
            dst[3] = a;
        }
    }
    ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

/// Captures printable text typed while no input field currently has keyboard focus
/// (ignoring Ctrl/Alt shortcuts and control keys), enabling instant type-to-search.
pub(super) fn collect_unfocused_typed_text(ctx: &egui::Context) -> String {
    if ctx.wants_keyboard_input() {
        return String::new();
    }
    ctx.input(|i| {
        if i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt {
            return String::new();
        }
        let mut out = String::new();
        for ev in &i.events {
            if let egui::Event::Text(text) = ev {
                for ch in text.chars() {
                    if !ch.is_control() && !ch.is_whitespace() {
                        out.push(ch);
                    }
                }
            }
        }
        out
    })
}

/// Focuses a `TextEdit` by `id` and positions the caret at the end of its `char_len` characters.
pub(super) fn focus_text_edit_at_end(ctx: &egui::Context, id: egui::Id, char_len: usize) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(char_len),
    )));
    state.store(ctx, id);
}

