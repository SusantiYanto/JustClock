use justclock_core::{ColorPalette, FillStyle, Rgba, TextAlign, TextLayer};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

use crate::blur::to_skia_color;
use crate::shapes::composite_with_effects;

/// Returns `true` when `font_name` maps to one of JustClock's procedural analytic vector fonts.
#[must_use]
pub fn is_procedural_vector_font(font_name: &str) -> bool {
    font_name.eq_ignore_ascii_case("Anurati") || font_name.eq_ignore_ascii_case("Hairline")
}

/// Renders `TextLayer` using procedural analytic Bezier vector strokes (`Anurati` or `Hairline`)
/// when requested, returning `true` if handled.
pub fn try_render_procedural_text(
    target: &mut Pixmap,
    layer: &TextLayer,
    resolved_text: &str,
    palette: &ColorPalette,
    scale: f32,
    elapsed_secs: f32,
) -> bool {
    let is_anurati = layer.font.eq_ignore_ascii_case("Anurati");
    let is_hairline = layer.font.eq_ignore_ascii_case("Hairline");
    if !is_anurati && !is_hairline {
        return false;
    }

    let display_text = if layer.uppercase || is_anurati {
        resolved_text.to_uppercase()
    } else {
        resolved_text.to_owned()
    };
    let eff_opacity = layer.opacity.clamp(0.0, 1.0);
    if eff_opacity <= 0.005 || display_text.is_empty() {
        return true;
    }

    let Some(mut layer_pix) = Pixmap::new(target.width(), target.height()) else {
        return true;
    };

    let mut fsize = (layer.size * scale).clamp(8.0, 420.0);
    let mut tracking = layer.letter_spacing * scale;
    let box_width = layer.width.map(|bw| bw * scale);

    let measure = |sz: f32, trk: f32| -> f32 {
        let chars: Vec<char> = display_text.chars().collect();
        let mut total = 0.0_f32;
        for (i, &ch) in chars.iter().enumerate() {
            let adv = if is_anurati {
                anurati_advance(ch) * sz
            } else {
                hairline_advance(ch) * sz
            };
            total += adv;
            if i + 1 < chars.len() {
                total += trk;
            }
        }
        total
    };

    let measured_w = measure(fsize, tracking);
    if let Some(bw) = box_width
        && measured_w > bw * 1.02
        && measured_w > 1.0
    {
        let ratio = (bw / measured_w).clamp(0.42, 1.0);
        fsize = (fsize * ratio).max(8.0);
        tracking *= ratio;
    }

    let total_w = measure(fsize, tracking);
    let origin_x = layer.x * scale;
    let origin_y = layer.y * scale;
    let align_dx = match (layer.align, box_width) {
        (TextAlign::Center, Some(bw)) => (bw - total_w) * 0.5,
        (TextAlign::Right, Some(bw)) => bw - total_w,
        _ => 0.0,
    };

    let color = match &layer.fill {
        FillStyle::Solid { color } => palette
            .resolve(color)
            .unwrap_or(Rgba::WHITE)
            .with_alpha_factor(eff_opacity),
        FillStyle::LinearGradient { start_color, .. } => palette
            .resolve(start_color)
            .unwrap_or(Rgba::WHITE)
            .with_alpha_factor(eff_opacity),
        FillStyle::RadialGradient { inner_color, .. } => palette
            .resolve(inner_color)
            .unwrap_or(Rgba::WHITE)
            .with_alpha_factor(eff_opacity),
        FillStyle::Hollow => layer
            .stroke
            .as_ref()
            .and_then(|s| palette.resolve(&s.color).ok())
            .unwrap_or(Rgba::WHITE)
            .with_alpha_factor(eff_opacity),
        FillStyle::HueCycle {
            speed,
            offset,
            saturation,
            lightness,
            colors,
            reverse,
            ..
        } => FillStyle::sample_hue_cycle(
            elapsed_secs,
            *speed,
            *offset,
            0.0,
            *saturation,
            *lightness,
            *reverse,
            colors,
            palette,
        )
        .with_alpha_factor(eff_opacity),
    };

    let per_char_hue = match &layer.fill {
        FillStyle::HueCycle {
            speed,
            offset,
            saturation,
            lightness,
            per_char,
            colors,
            wave,
            spread,
            reverse,
        } if *per_char || *wave => Some((
            *speed,
            *offset,
            *saturation,
            *lightness,
            *spread,
            *reverse,
            colors.as_slice(),
            *wave,
        )),
        _ => None,
    };

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));

    let glyph_h = fsize * 0.84;
    let top_y = origin_y + fsize * 0.14;
    let start_x = origin_x + align_dx;
    let char_total = display_text.chars().count().max(1);

    let rot = if layer.rotation_deg.abs() > 0.01 {
        let cx = start_x + total_w * 0.5;
        let cy = top_y + glyph_h * 0.5;
        Transform::from_rotate_at(layer.rotation_deg, cx, cy)
    } else {
        Transform::identity()
    };

    if is_anurati {
        let sw = (glyph_h * 0.138).max(1.5);
        let stroke = Stroke {
            width: sw,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 2.2,
            ..Stroke::default()
        };
        let mut cx = start_x;
        for (char_idx, ch) in display_text.chars().enumerate() {
            if let Some((speed, offset, sat, light, spread, reverse, colors, wave)) = per_char_hue {
                let extra = if wave && char_total > 1 {
                    (char_idx as f32 / (char_total - 1) as f32) * spread
                } else {
                    (char_idx as f32) * spread
                };
                let c = FillStyle::sample_hue_cycle(
                    elapsed_secs,
                    speed,
                    offset,
                    extra,
                    sat,
                    light,
                    reverse,
                    colors,
                    palette,
                )
                .with_alpha_factor(eff_opacity);
                paint.set_color(to_skia_color(c));
            }
            let adv = anurati_advance(ch) * fsize;
            if let Some(path) = build_anurati_glyph(ch, cx, top_y, glyph_h) {
                layer_pix.stroke_path(&path, &paint, &stroke, rot, None);
            }
            cx += adv + tracking;
        }
    } else {
        let stroke_ratio = if layer.weight <= 200 {
            0.026
        } else if layer.weight <= 350 {
            0.044
        } else {
            0.068
        };
        let sw = (glyph_h * stroke_ratio).max(1.35);
        let stroke = Stroke {
            width: sw,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let mut cx = start_x;
        for (char_idx, ch) in display_text.chars().enumerate() {
            if let Some((speed, offset, sat, light, spread, reverse, colors, wave)) = per_char_hue {
                let extra = if wave && char_total > 1 {
                    (char_idx as f32 / (char_total - 1) as f32) * spread
                } else {
                    (char_idx as f32) * spread
                };
                let c = FillStyle::sample_hue_cycle(
                    elapsed_secs,
                    speed,
                    offset,
                    extra,
                    sat,
                    light,
                    reverse,
                    colors,
                    palette,
                )
                .with_alpha_factor(eff_opacity);
                paint.set_color(to_skia_color(c));
            }
            let adv = hairline_advance(ch) * fsize;
            if ch == ':' {
                let dot_x = cx + adv * 0.5;
                let dot_r = (sw * 1.05).max(1.8);
                for frac in [0.34_f32, 0.78_f32] {
                    if let Some(dot) =
                        PathBuilder::from_circle(dot_x, top_y + glyph_h * frac, dot_r)
                    {
                        layer_pix.fill_path(&dot, &paint, FillRule::Winding, rot, None);
                    }
                }
            } else if let Some(path) = build_hairline_glyph(ch, cx, top_y, glyph_h) {
                layer_pix.stroke_path(&path, &paint, &stroke, rot, None);
            }
            cx += adv + tracking;
        }
    }

    composite_with_effects(target, &layer_pix, &layer.effects, palette, scale);
    true
}

fn anurati_advance(ch: char) -> f32 {
    match ch {
        ' ' => 0.42,
        'I' => 0.24,
        'M' | 'W' => 0.86,
        'O' | 'Q' => 0.78,
        'A' | 'N' | 'V' | 'X' | 'Y' => 0.76,
        _ => 0.68,
    }
}

fn hairline_advance(ch: char) -> f32 {
    match ch {
        ' ' => 0.36,
        ':' => 0.32,
        '1' => 0.44,
        _ => 0.68,
    }
}

/// Builds a crisp futuristic Anurati-inspired geometric stencil path for `A`..`Z`.
fn build_anurati_glyph(ch: char, x: f32, y: f32, h: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let px = |u: f32| x + u * h;
    let py = |v: f32| y + v * h;

    match ch {
        'A' => {
            pb.move_to(px(0.06), py(0.98));
            pb.line_to(px(0.42), py(0.06));
            pb.line_to(px(0.64), py(0.60));
            // Signature detached lower-right foot
            pb.move_to(px(0.71), py(0.78));
            pb.line_to(px(0.79), py(0.98));
        }
        'B' => {
            // Open-stem stencil B (right twin bowls)
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.42), py(0.08));
            pb.cubic_to(px(0.70), py(0.08), px(0.70), py(0.48), px(0.42), py(0.48));
            pb.line_to(px(0.22), py(0.48));
            pb.move_to(px(0.42), py(0.48));
            pb.cubic_to(px(0.74), py(0.48), px(0.74), py(0.94), px(0.42), py(0.94));
            pb.line_to(px(0.08), py(0.94));
        }
        'C' => {
            pb.move_to(px(0.68), py(0.18));
            pb.cubic_to(px(0.44), py(-0.02), px(0.08), py(0.14), px(0.08), py(0.50));
            pb.cubic_to(px(0.08), py(0.86), px(0.44), py(1.02), px(0.68), py(0.82));
        }
        'D' => {
            // Iconic Anurati open-left semicircular D
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.30), py(0.08));
            pb.cubic_to(px(0.80), py(0.08), px(0.80), py(0.92), px(0.30), py(0.92));
            pb.line_to(px(0.08), py(0.92));
        }
        'E' => {
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.66), py(0.08));
            pb.move_to(px(0.08), py(0.50));
            pb.line_to(px(0.54), py(0.50));
            pb.move_to(px(0.08), py(0.92));
            pb.line_to(px(0.66), py(0.92));
        }
        'F' => {
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.66), py(0.08));
            pb.move_to(px(0.08), py(0.50));
            pb.line_to(px(0.52), py(0.50));
            pb.move_to(px(0.08), py(0.70));
            pb.line_to(px(0.08), py(0.98));
        }
        'G' => {
            pb.move_to(px(0.68), py(0.18));
            pb.cubic_to(px(0.44), py(-0.02), px(0.08), py(0.14), px(0.08), py(0.50));
            pb.cubic_to(px(0.08), py(0.86), px(0.44), py(1.02), px(0.68), py(0.82));
            pb.line_to(px(0.68), py(0.54));
            pb.line_to(px(0.40), py(0.54));
        }
        'H' => {
            pb.move_to(px(0.10), py(0.04));
            pb.line_to(px(0.10), py(0.96));
            pb.move_to(px(0.64), py(0.04));
            pb.line_to(px(0.64), py(0.96));
            pb.move_to(px(0.24), py(0.50));
            pb.line_to(px(0.50), py(0.50));
        }
        'I' => {
            pb.move_to(px(0.14), py(0.04));
            pb.line_to(px(0.14), py(0.96));
        }
        'J' => {
            pb.move_to(px(0.60), py(0.04));
            pb.line_to(px(0.60), py(0.66));
            pb.cubic_to(px(0.60), py(0.96), px(0.18), py(0.98), px(0.08), py(0.76));
        }
        'K' => {
            pb.move_to(px(0.10), py(0.04));
            pb.line_to(px(0.10), py(0.96));
            pb.move_to(px(0.66), py(0.04));
            pb.line_to(px(0.24), py(0.50));
            pb.line_to(px(0.68), py(0.96));
        }
        'L' => {
            pb.move_to(px(0.12), py(0.04));
            pb.line_to(px(0.12), py(0.72));
            pb.move_to(px(0.12), py(0.92));
            pb.line_to(px(0.64), py(0.92));
        }
        'M' => {
            // Iconic Anurati open-left-stem M
            pb.move_to(px(0.04), py(0.08));
            pb.line_to(px(0.44), py(0.54));
            pb.line_to(px(0.84), py(0.08));
            pb.line_to(px(0.84), py(0.98));
        }
        'N' => {
            // Iconic Anurati open-left-stem N
            pb.move_to(px(0.06), py(0.08));
            pb.line_to(px(0.74), py(0.90));
            pb.line_to(px(0.74), py(0.04));
        }
        'O' => {
            let cx = px(0.44);
            let cy = py(0.50);
            let r = 0.42 * h;
            let k = 0.552_284_8 * r;
            pb.move_to(cx, cy - r);
            pb.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
            pb.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
            pb.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
            pb.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
            pb.close();
        }
        'P' => {
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.42), py(0.08));
            pb.cubic_to(px(0.72), py(0.08), px(0.72), py(0.56), px(0.42), py(0.56));
            pb.line_to(px(0.08), py(0.56));
            pb.move_to(px(0.08), py(0.72));
            pb.line_to(px(0.08), py(0.98));
        }
        'Q' => {
            let cx = px(0.44);
            let cy = py(0.50);
            let r = 0.42 * h;
            let k = 0.552_284_8 * r;
            pb.move_to(cx, cy - r);
            pb.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
            pb.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
            pb.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
            pb.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
            pb.close();
            pb.move_to(px(0.58), py(0.68));
            pb.line_to(px(0.84), py(0.98));
        }
        'R' => {
            pb.move_to(px(0.08), py(0.08));
            pb.line_to(px(0.42), py(0.08));
            pb.cubic_to(px(0.72), py(0.08), px(0.72), py(0.54), px(0.42), py(0.54));
            pb.line_to(px(0.14), py(0.54));
            pb.move_to(px(0.42), py(0.54));
            pb.line_to(px(0.72), py(0.96));
        }
        'S' => {
            pb.move_to(px(0.64), py(0.16));
            pb.cubic_to(px(0.48), py(0.02), px(0.10), py(0.04), px(0.10), py(0.28));
            pb.cubic_to(px(0.10), py(0.48), px(0.66), py(0.48), px(0.66), py(0.72));
            pb.cubic_to(px(0.66), py(0.96), px(0.22), py(0.98), px(0.08), py(0.84));
        }
        'T' => {
            pb.move_to(px(0.04), py(0.08));
            pb.line_to(px(0.72), py(0.08));
            pb.move_to(px(0.38), py(0.28));
            pb.line_to(px(0.38), py(0.98));
        }
        'U' => {
            pb.move_to(px(0.08), py(0.04));
            pb.line_to(px(0.08), py(0.58));
            pb.cubic_to(px(0.08), py(0.98), px(0.68), py(0.98), px(0.68), py(0.58));
            pb.line_to(px(0.68), py(0.04));
        }
        'V' => {
            pb.move_to(px(0.04), py(0.04));
            pb.line_to(px(0.40), py(0.94));
            pb.line_to(px(0.76), py(0.04));
        }
        'W' => {
            pb.move_to(px(0.04), py(0.04));
            pb.line_to(px(0.22), py(0.94));
            pb.line_to(px(0.46), py(0.40));
            pb.line_to(px(0.70), py(0.94));
            pb.line_to(px(0.88), py(0.04));
        }
        'X' => {
            pb.move_to(px(0.08), py(0.04));
            pb.line_to(px(0.72), py(0.96));
            pb.move_to(px(0.72), py(0.04));
            pb.line_to(px(0.08), py(0.96));
        }
        'Y' => {
            // Iconic Anurati continuous right diagonal Y
            pb.move_to(px(0.06), py(0.04));
            pb.line_to(px(0.42), py(0.50));
            pb.move_to(px(0.76), py(0.04));
            pb.line_to(px(0.16), py(0.98));
        }
        'Z' => {
            pb.move_to(px(0.06), py(0.08));
            pb.line_to(px(0.70), py(0.08));
            pb.line_to(px(0.08), py(0.92));
            pb.line_to(px(0.70), py(0.92));
        }
        _ => return None,
    }

    pb.finish()
}

/// Builds razor-crisp ultra-thin geometric hairline numerals (`0`..`9`).
fn build_hairline_glyph(ch: char, x: f32, y: f32, h: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let px = |u: f32| x + u * h;
    let py = |v: f32| y + v * h;

    match ch {
        '0' => {
            let cx = px(0.36);
            let cy = py(0.50);
            let rx = 0.30 * h;
            let ry = 0.47 * h;
            let kx = 0.552_284_8 * rx;
            let ky = 0.552_284_8 * ry;
            pb.move_to(cx, cy - ry);
            pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
            pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
            pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
            pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
            pb.close();
        }
        '1' => {
            pb.move_to(px(0.12), py(0.04));
            pb.line_to(px(0.36), py(0.04));
            pb.line_to(px(0.36), py(0.97));
        }
        '2' => {
            pb.move_to(px(0.08), py(0.28));
            pb.cubic_to(px(0.08), py(-0.02), px(0.64), py(-0.02), px(0.64), py(0.27));
            pb.cubic_to(px(0.64), py(0.45), px(0.46), py(0.58), px(0.07), py(0.96));
            pb.line_to(px(0.66), py(0.96));
        }
        '3' => {
            pb.move_to(px(0.08), py(0.04));
            pb.line_to(px(0.64), py(0.04));
            pb.line_to(px(0.34), py(0.40));
            pb.cubic_to(px(0.74), py(0.40), px(0.74), py(0.98), px(0.34), py(0.98));
            pb.cubic_to(px(0.18), py(0.98), px(0.08), py(0.90), px(0.04), py(0.80));
        }
        '4' => {
            pb.move_to(px(0.52), py(0.04));
            pb.line_to(px(0.06), py(0.67));
            pb.line_to(px(0.69), py(0.67));
            pb.move_to(px(0.52), py(0.50));
            pb.line_to(px(0.52), py(0.97));
        }
        '5' => {
            pb.move_to(px(0.62), py(0.04));
            pb.line_to(px(0.18), py(0.04));
            pb.line_to(px(0.10), py(0.42));
            pb.cubic_to(px(0.22), py(0.36), px(0.66), py(0.38), px(0.66), py(0.68));
            pb.cubic_to(px(0.66), py(0.96), px(0.24), py(1.02), px(0.06), py(0.82));
        }
        '6' => {
            pb.move_to(px(0.50), py(0.03));
            pb.line_to(px(0.12), py(0.53));
            let cx = px(0.36);
            let cy = py(0.68);
            let r = 0.29 * h;
            let k = 0.552_284_8 * r;
            pb.move_to(cx, cy - r);
            pb.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
            pb.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
            pb.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
            pb.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
            pb.close();
        }
        '7' => {
            pb.move_to(px(0.06), py(0.04));
            pb.line_to(px(0.66), py(0.04));
            pb.line_to(px(0.14), py(0.97));
        }
        '8' => {
            let cx = px(0.36);
            let r1 = 0.20 * h;
            let cy1 = py(0.24);
            let k1 = 0.552_284_8 * r1;
            pb.move_to(cx, cy1 - r1);
            pb.cubic_to(cx + k1, cy1 - r1, cx + r1, cy1 - k1, cx + r1, cy1);
            pb.cubic_to(cx + r1, cy1 + k1, cx + k1, cy1 + r1, cx, cy1 + r1);
            pb.cubic_to(cx - k1, cy1 + r1, cx - r1, cy1 + k1, cx - r1, cy1);
            pb.cubic_to(cx - r1, cy1 - k1, cx - k1, cy1 - r1, cx, cy1 - r1);
            pb.close();

            let r2 = 0.26 * h;
            let cy2 = py(0.71);
            let k2 = 0.552_284_8 * r2;
            pb.move_to(cx, cy2 - r2);
            pb.cubic_to(cx + k2, cy2 - r2, cx + r2, cy2 - k2, cx + r2, cy2);
            pb.cubic_to(cx + r2, cy2 + k2, cx + k2, cy2 + r2, cx, cy2 + r2);
            pb.cubic_to(cx - k2, cy2 + r2, cx - r2, cy2 + k2, cx - r2, cy2);
            pb.cubic_to(cx - r2, cy2 - k2, cx - k2, cy2 - r2, cx, cy2 - r2);
            pb.close();
        }
        '9' => {
            pb.move_to(px(0.56), py(0.52));
            pb.line_to(px(0.22), py(0.97));
            let cx = px(0.36);
            let cy = py(0.32);
            let r = 0.29 * h;
            let k = 0.552_284_8 * r;
            pb.move_to(cx, cy - r);
            pb.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
            pb.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
            pb.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
            pb.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
            pb.close();
        }
        _ => return None,
    }

    pb.finish()
}
