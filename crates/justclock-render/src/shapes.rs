use justclock_core::{ColorPalette, Rgba, ShapeKind, ShapeLayer, VisualEffect};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Point, SpreadMode, Stroke, Transform,
};

use crate::blur::{gaussian_blur_pixmap, tint_pixmap_from_alpha, to_skia_color};

/// Builds a crisp rounded rectangle vector path.
#[must_use]
pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
    } else {
        // Kappa for circular quarter-arc cubic approximation.
        let k = 0.552_284_8 * r;
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
    }
    pb.finish()
}

/// Renders a decorative shape / frame layer onto `target`, drawing directly when no effects are present
/// or reusing `scratch` otherwise for zero per-frame heap allocations.
pub fn render_shape_layer(
    target: &mut Pixmap,
    scratch: &mut Option<Pixmap>,
    layer: &ShapeLayer,
    palette: &ColorPalette,
    scale: f32,
) {
    let w = target.width();
    let h = target.height();

    let x = layer.x * scale;
    let y = layer.y * scale;
    let sw = layer.w * scale;
    let sh = layer.h * scale;
    let rad = layer.radius * scale;
    let stroke_w = layer.stroke_width * scale;

    let fill_rgba = layer
        .fill_color
        .as_deref()
        .and_then(|s| palette.resolve(s).ok())
        .map(|c| c.with_alpha_factor(layer.opacity));
    let stroke_rgba = layer
        .stroke_color
        .as_deref()
        .and_then(|s| palette.resolve(s).ok())
        .map(|c| c.with_alpha_factor(layer.opacity));

    let direct = layer.effects.is_empty()
        && (fill_rgba.is_none() || stroke_rgba.is_none() || layer.opacity >= 0.99);

    let layer_pix: &mut Pixmap = if direct {
        target
    } else {
        let needs_alloc = scratch
            .as_ref()
            .is_none_or(|p| p.width() != w || p.height() != h);
        if needs_alloc {
            *scratch = Pixmap::new(w, h);
        }
        let Some(buf) = scratch.as_mut() else {
            return;
        };
        buf.data_mut().fill(0);
        buf
    };

    let transform = if layer.rotation_deg.abs() > 0.01 {
        Transform::from_rotate_at(layer.rotation_deg, x + sw * 0.5, y + sh * 0.5)
    } else {
        Transform::identity()
    };

    match layer.kind {
        ShapeKind::RoundedRect | ShapeKind::DividerLine | ShapeKind::PillBadge => {
            let eff_r = if layer.kind == ShapeKind::PillBadge {
                (sw.min(sh)) * 0.5
            } else {
                rad
            };
            if eff_r <= 0.01
                && layer.rotation_deg.abs() <= 0.01
                && stroke_rgba.is_none()
                && let Some(fc) = fill_rgba
                && let Some(rect) = tiny_skia::Rect::from_xywh(x, y, sw, sh)
            {
                let mut paint = Paint {
                    anti_alias: false,
                    ..Paint::default()
                };
                paint.set_color(to_skia_color(fc));
                layer_pix.fill_rect(rect, &paint, Transform::identity(), None);
            } else if let Some(path) = rounded_rect_path(x, y, sw, sh, eff_r) {
                fill_and_stroke(layer_pix, &path, fill_rgba, stroke_rgba, stroke_w, transform);
            }
        }
        ShapeKind::GlassCard => {
            if let Some(path) = rounded_rect_path(x, y, sw, sh, rad) {
                if let Some(fill) = fill_rgba {
                    // Subtle vertical depth sheen for tactile frosted glass.
                    let top_tint = Rgba::new(
                        fill.r.saturating_add(16),
                        fill.g.saturating_add(16),
                        fill.b.saturating_add(18),
                        fill.a,
                    );
                    if let Some(shader) = LinearGradient::new(
                        Point::from_xy(x, y),
                        Point::from_xy(x, y + sh),
                        vec![
                            GradientStop::new(0.0, to_skia_color(top_tint)),
                            GradientStop::new(1.0, to_skia_color(fill)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let paint = Paint {
                            shader,
                            anti_alias: true,
                            ..Paint::default()
                        };
                        layer_pix.fill_path(&path, &paint, FillRule::Winding, transform, None);
                    }
                }
                if let Some(sc) = stroke_rgba
                    && stroke_w > 0.0
                {
                    // Top specular highlight fading down the sides.
                    let top_edge = Rgba::new(255, 255, 255, sc.a.saturating_add(36));
                    let bot_edge = sc.with_alpha_factor(0.45);
                    if let Some(shader) = LinearGradient::new(
                        Point::from_xy(x, y),
                        Point::from_xy(x, y + sh),
                        vec![
                            GradientStop::new(0.0, to_skia_color(top_edge)),
                            GradientStop::new(0.35, to_skia_color(sc)),
                            GradientStop::new(1.0, to_skia_color(bot_edge)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let paint = Paint {
                            shader,
                            anti_alias: true,
                            ..Paint::default()
                        };
                        let stroke = Stroke {
                            width: stroke_w,
                            ..Stroke::default()
                        };
                        layer_pix.stroke_path(&path, &paint, &stroke, transform, None);
                    }
                }
            }
        }
        ShapeKind::Circle => {
            let r = (sw.min(sh)) * 0.5;
            if let Some(path) = PathBuilder::from_circle(x + sw * 0.5, y + sh * 0.5, r) {
                fill_and_stroke(layer_pix, &path, fill_rgba, stroke_rgba, stroke_w, transform);
            }
        }
        ShapeKind::SemiCircle => {
            let rx = sw * 0.5;
            let ry = sh;
            if rx > 0.5 && ry > 0.5 {
                let cx = x + rx;
                let cy = y + sh;
                let mut pb = PathBuilder::new();
                const STEPS: usize = 48;
                for i in 0..=STEPS {
                    // Sweep 180 deg -> 0 deg (left base -> top apex -> right base).
                    let angle = std::f32::consts::PI * (1.0 - (i as f32 / STEPS as f32));
                    let px = cx + rx * angle.cos();
                    let py = cy - ry * angle.sin();
                    if i == 0 {
                        pb.move_to(px, py);
                    } else {
                        pb.line_to(px, py);
                    }
                }
                if let Some(fill) = fill_rgba {
                    let mut closed_pb = PathBuilder::new();
                    for i in 0..=STEPS {
                        let angle = std::f32::consts::PI * (1.0 - (i as f32 / STEPS as f32));
                        let px = cx + rx * angle.cos();
                        let py = cy - ry * angle.sin();
                        if i == 0 {
                            closed_pb.move_to(px, py);
                        } else {
                            closed_pb.line_to(px, py);
                        }
                    }
                    closed_pb.close();
                    if let Some(closed_path) = closed_pb.finish() {
                        let mut paint = Paint {
                            anti_alias: true,
                            ..Paint::default()
                        };
                        paint.set_color(to_skia_color(fill));
                        layer_pix.fill_path(&closed_path, &paint, FillRule::Winding, transform, None);
                    }
                }
                if let Some(sc) = stroke_rgba
                    && stroke_w > 0.0
                    && let Some(arc_path) = pb.finish()
                {
                    let mut paint = Paint {
                        anti_alias: true,
                        ..Paint::default()
                    };
                    paint.set_color(to_skia_color(sc));
                    let stroke = Stroke {
                        width: stroke_w,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    layer_pix.stroke_path(&arc_path, &paint, &stroke, transform, None);
                }
            }
        }
        ShapeKind::OpenArc => {
            let r = (sw.min(sh)) * 0.5;
            let sweep_deg = layer.radius.clamp(1.0, 360.0);
            if r > 0.5
                && let Some(sc) = stroke_rgba
                && stroke_w > 0.0
            {
                let cx = x + sw * 0.5;
                let cy = y + sh * 0.5;
                let steps = ((sweep_deg / 360.0) * 96.0).ceil().max(8.0) as usize;
                let mut pb = PathBuilder::new();
                for i in 0..=steps {
                    let deg = sweep_deg * (i as f32 / steps as f32);
                    let rad = (deg - 90.0).to_radians();
                    let px = cx + r * rad.cos();
                    let py = cy + r * rad.sin();
                    if i == 0 {
                        pb.move_to(px, py);
                    } else {
                        pb.line_to(px, py);
                    }
                }
                if let Some(arc_path) = pb.finish() {
                    let mut paint = Paint {
                        anti_alias: true,
                        ..Paint::default()
                    };
                    paint.set_color(to_skia_color(sc));
                    let stroke = Stroke {
                        width: stroke_w,
                        line_cap: LineCap::Butt,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    layer_pix.stroke_path(&arc_path, &paint, &stroke, transform, None);
                }
            }
        }
        ShapeKind::HudCorners => {
            if let Some(sc) = stroke_rgba {
                let arm = (sw.min(sh) * 0.14).clamp(12.0 * scale, 34.0 * scale);
                let mut pb = PathBuilder::new();
                // Top-left
                pb.move_to(x, y + arm);
                pb.line_to(x, y);
                pb.line_to(x + arm, y);
                // Top-right
                pb.move_to(x + sw - arm, y);
                pb.line_to(x + sw, y);
                pb.line_to(x + sw, y + arm);
                // Bottom-right
                pb.move_to(x + sw, y + sh - arm);
                pb.line_to(x + sw, y + sh);
                pb.line_to(x + sw - arm, y + sh);
                // Bottom-left
                pb.move_to(x + arm, y + sh);
                pb.line_to(x, y + sh);
                pb.line_to(x, y + sh - arm);

                if let Some(path) = pb.finish() {
                    let mut paint = Paint {
                        anti_alias: true,
                        ..Paint::default()
                    };
                    paint.set_color(to_skia_color(sc));
                    let stroke = Stroke {
                        width: stroke_w.max(1.5 * scale),
                        line_cap: LineCap::Square,
                        line_join: LineJoin::Miter,
                        ..Stroke::default()
                    };
                    layer_pix.stroke_path(&path, &paint, &stroke, transform, None);
                }
            }
        }
    }

    // Apply visual effects underneath, then composite crisp layer (skipped when drawn directly).
    if !direct && let Some(buf) = scratch.as_ref() {
        composite_with_effects(target, buf, &layer.effects, palette, scale);
    }
}

fn fill_and_stroke(
    pix: &mut Pixmap,
    path: &Path,
    fill: Option<Rgba>,
    stroke_col: Option<Rgba>,
    stroke_w: f32,
    transform: Transform,
) {
    if let Some(fc) = fill {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(fc));
        pix.fill_path(path, &paint, FillRule::Winding, transform, None);
    }
    if let Some(sc) = stroke_col
        && stroke_w > 0.0
    {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(sc));
        let stroke = Stroke {
            width: stroke_w,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pix.stroke_path(path, &paint, &stroke, transform, None);
    }
}

/// Applies `SoftShadow`, `NeonGlow`, and `HardOffset3d` effects beneath `foreground` and composites onto `target`.
pub fn composite_with_effects(
    target: &mut Pixmap,
    foreground: &Pixmap,
    effects: &[VisualEffect],
    palette: &ColorPalette,
    scale: f32,
) {
    let paint = PixmapPaint::default();

    for eff in effects {
        match eff {
            VisualEffect::SoftShadow {
                dx,
                dy,
                blur,
                color,
            } => {
                if let Ok(col) = palette.resolve(color) {
                    let mut shadow = foreground.clone();
                    tint_pixmap_from_alpha(&mut shadow, col, 1.0);
                    gaussian_blur_pixmap(&mut shadow, *blur * scale);
                    target.draw_pixmap(
                        (*dx * scale).round() as i32,
                        (*dy * scale).round() as i32,
                        shadow.as_ref(),
                        &paint,
                        Transform::identity(),
                        None,
                    );
                }
            }
            VisualEffect::NeonGlow {
                radius,
                color,
                intensity,
            } => {
                if let Ok(col) = palette.resolve(color) {
                    // Pass 1: Wide atmospheric bloom.
                    let mut outer = foreground.clone();
                    tint_pixmap_from_alpha(&mut outer, col.with_alpha_factor(0.65), *intensity);
                    gaussian_blur_pixmap(&mut outer, *radius * 1.45 * scale);
                    target.draw_pixmap(0, 0, outer.as_ref(), &paint, Transform::identity(), None);

                    // Pass 2: Tight crisp luminous halo.
                    let mut inner = foreground.clone();
                    tint_pixmap_from_alpha(&mut inner, col, *intensity * 1.15);
                    gaussian_blur_pixmap(&mut inner, (*radius * 0.45 * scale).max(2.0));
                    target.draw_pixmap(0, 0, inner.as_ref(), &paint, Transform::identity(), None);
                }
            }
            VisualEffect::HardOffset3d {
                dx,
                dy,
                color,
                steps,
            } => {
                if let Ok(col) = palette.resolve(color) {
                    let mut hard = foreground.clone();
                    tint_pixmap_from_alpha(&mut hard, col, 1.0);
                    let count = (*steps).max(1);
                    for s in (1..=count).rev() {
                        let frac = f32::from(s) / f32::from(count);
                        let ox = (*dx * scale * frac).round() as i32;
                        let oy = (*dy * scale * frac).round() as i32;
                        target.draw_pixmap(
                            ox,
                            oy,
                            hard.as_ref(),
                            &paint,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
        }
    }

    target.draw_pixmap(
        0,
        0,
        foreground.as_ref(),
        &paint,
        Transform::identity(),
        None,
    );
}
