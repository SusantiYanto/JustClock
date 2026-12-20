use std::f32::consts::PI;

use cosmic_text::{FontSystem, SwashCache};
use justclock_core::{
    AnalogLayer, AsciiArtStyle, BarcodeLayer, ColorPalette, DialStyle, DisplayElements,
    DotMatrixLayer, FlipCardLayer, Locale, ProgressKind, ProgressLayer, ProgressMetric, Rgba,
    TimeSnapshot, day_short, format_tokens,
};
use tiny_skia::{
    FillRule, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

use crate::blur::{gaussian_blur_pixmap, tint_pixmap_from_alpha, to_skia_color};
use crate::shapes::{composite_with_effects, rounded_rect_path};
use crate::text::{
    measure_monospace_advance, render_centered_text_in_rect, render_monospace_line_left,
    render_rotated_centered_text,
};

/// Renders a crisp mechanical split-flap card (Braun / Fliqlo style).
pub fn render_flip_card(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &FlipCardLayer,
    resolved_text: &str,
    palette: &ColorPalette,
    scale: f32,
) {
    let x = layer.x * scale;
    let y = layer.y * scale;
    let w = layer.w * scale;
    let h = layer.h * scale;
    let r = layer.radius * scale;
    let half_h = h * 0.5;

    let top_col = palette
        .resolve(&layer.card_top_color)
        .unwrap_or(Rgba::rgb(29, 30, 34))
        .with_alpha_factor(layer.opacity);
    let bot_col = palette
        .resolve(&layer.card_bottom_color)
        .unwrap_or(Rgba::rgb(20, 21, 24))
        .with_alpha_factor(layer.opacity);
    let txt_col = palette
        .resolve(&layer.text_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(layer.opacity);
    let div_col = palette
        .resolve(&layer.divider_color)
        .unwrap_or(Rgba::BLACK)
        .with_alpha_factor(layer.opacity);

    // 1. Soft grounding shadow underneath card.
    if let Some(mut shadow_pix) = Pixmap::new(target.width(), target.height())
        && let Some(card_path) = rounded_rect_path(x, y, w, h, r)
    {
        let mut sp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        sp.set_color(to_skia_color(Rgba::new(0, 0, 0, (140.0 * layer.opacity) as u8)));
        shadow_pix.fill_path(&card_path, &sp, FillRule::Winding, Transform::identity(), None);
        gaussian_blur_pixmap(&mut shadow_pix, 14.0 * scale);
        target.draw_pixmap(
            0,
            (7.0 * scale).round() as i32,
            shadow_pix.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    // 2. Render crisp card face.
    let cw = w.ceil().max(1.0) as u32;
    let ch = h.ceil().max(1.0) as u32;
    if let Some(mut pix) = Pixmap::new(cw, ch)
        && let Some(card_path) = rounded_rect_path(0.0, 0.0, w, h, r)
    {
        let mut bp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        bp.set_color(to_skia_color(bot_col));
        pix.fill_path(&card_path, &bp, FillRule::Winding, Transform::identity(), None);

        if let Some(top_path) = rounded_rect_path(0.0, 0.0, w, half_h + r * 0.35, r) {
            let mut tp = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            tp.set_color(to_skia_color(top_col));
            pix.fill_path(&top_path, &tp, FillRule::Winding, Transform::identity(), None);
            if let Some(bottom_rect) = Rect::from_xywh(0.0, half_h, w, half_h) {
                pix.fill_rect(bottom_rect, &bp, Transform::identity(), None);
            }
            if let Some(mut mask_pix) = Pixmap::new(cw, ch) {
                let mut mp = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                mp.set_color(to_skia_color(Rgba::WHITE));
                mask_pix.fill_path(&card_path, &mp, FillRule::Winding, Transform::identity(), None);
                for (dst, m) in pix
                    .data_mut()
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(mask_pix.data().as_chunks::<4>().0.iter())
                {
                    if m[3] < 255 {
                        let mf = f32::from(m[3]) / 255.0;
                        dst[0] = (f32::from(dst[0]) * mf) as u8;
                        dst[1] = (f32::from(dst[1]) * mf) as u8;
                        dst[2] = (f32::from(dst[2]) * mf) as u8;
                        dst[3] = (f32::from(dst[3]) * mf) as u8;
                    }
                }
            }
        }

        render_centered_text_in_rect(
            &mut pix,
            font_system,
            swash_cache,
            resolved_text,
            &layer.font,
            layer.weight,
            layer.size * scale,
            txt_col,
            0.0,
            0.0,
            w,
            h,
        );

        if let Some(hi) = Rect::from_xywh(r * 0.6, 1.0 * scale, w - r * 1.2, 1.0 * scale) {
            let mut hp = Paint::default();
            hp.set_color(to_skia_color(Rgba::new(255, 255, 255, 28)));
            pix.fill_rect(hi, &hp, Transform::identity(), None);
        }

        target.draw_pixmap(
            x.round() as i32,
            y.round() as i32,
            pix.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    // 3. Center split seam + left/right hinge notches.
    let seam_h = (2.6 * scale).max(2.0);
    if let Some(seam) = Rect::from_xywh(x, y + half_h - seam_h * 0.5, w, seam_h) {
        let mut dp = Paint::default();
        dp.set_color(to_skia_color(div_col));
        target.fill_rect(seam, &dp, Transform::identity(), None);
    }
    let notch_w = 5.0 * scale;
    let notch_h = 14.0 * scale;
    for nx in [x + 4.0 * scale, x + w - 4.0 * scale - notch_w] {
        if let Some(npath) =
            rounded_rect_path(nx, y + half_h - notch_h * 0.5, notch_w, notch_h, 2.0 * scale)
        {
            let mut np = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            np.set_color(to_skia_color(div_col));
            target.fill_path(&npath, &np, FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// Renders a precision architectural vector analog clock.
#[allow(clippy::too_many_arguments)]
pub fn render_analog(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &AnalogLayer,
    snap: &TimeSnapshot,
    locale: Locale,
    palette: &ColorPalette,
    display: DisplayElements,
    scale: f32,
) {
    let cx = layer.cx * scale;
    let cy = layer.cy * scale;
    let r = layer.radius * scale;

    let face_col = palette
        .resolve(&layer.face_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(layer.opacity);
    let rim_col = palette
        .resolve(&layer.rim_color)
        .unwrap_or(Rgba::BLACK)
        .with_alpha_factor(layer.opacity);
    let tick_col = palette
        .resolve(&layer.tick_color)
        .unwrap_or(Rgba::BLACK)
        .with_alpha_factor(layer.opacity);
    let hour_col = palette
        .resolve(&layer.hour_hand_color)
        .unwrap_or(Rgba::BLACK)
        .with_alpha_factor(layer.opacity);
    let min_col = palette
        .resolve(&layer.minute_hand_color)
        .unwrap_or(Rgba::BLACK)
        .with_alpha_factor(layer.opacity);
    let sec_col = palette
        .resolve(&layer.second_hand_color)
        .unwrap_or(Rgba::rgb(220, 38, 38))
        .with_alpha_factor(layer.opacity);

    if layer.dial_style == DialStyle::OrbitalHud {
        render_orbital_hud(
            target,
            cx,
            cy,
            r,
            snap,
            display,
            rim_col,
            hour_col,
            min_col,
            sec_col,
            scale,
        );
        return;
    }

    if layer.dial_style == DialStyle::PrecisionDial {
        render_precision_dial(
            target,
            font_system,
            swash_cache,
            cx,
            cy,
            r,
            snap,
            locale,
            display,
            rim_col,
            tick_col,
            hour_col,
            scale,
        );
        return;
    }

    if layer.dial_style == DialStyle::RomanSkeleton {
        render_roman_skeleton(
            target,
            font_system,
            swash_cache,
            cx,
            cy,
            r,
            snap,
            display,
            rim_col,
            hour_col,
            min_col,
            sec_col,
            scale,
        );
        return;
    }

    // 1. Soft shadow beneath dial.
    if let Some(mut sh) = Pixmap::new(target.width(), target.height())
        && let Some(circle) = PathBuilder::from_circle(cx, cy, r)
    {
        let mut p = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        p.set_color(to_skia_color(Rgba::new(0, 0, 0, (120.0 * layer.opacity) as u8)));
        sh.fill_path(&circle, &p, FillRule::Winding, Transform::identity(), None);
        gaussian_blur_pixmap(&mut sh, 14.0 * scale);
        target.draw_pixmap(
            0,
            (7.0 * scale).round() as i32,
            sh.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    // Minimalist BoldRing style: solid dark face, thick outer ring, rounded hands fusing into
    // the rim, and an orbiting dark circular notch dot right along the white outer ring.
    if layer.dial_style == DialStyle::BoldRing {
        let ring_w = (r * 0.165).max(3.0);
        let ring_r = (r - ring_w * 0.5).max(2.0);
        let hand_w = (r * 0.135).max(2.4);

        if let Some(face) = PathBuilder::from_circle(cx, cy, ring_r) {
            let mut p = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            p.set_color(to_skia_color(face_col));
            target.fill_path(&face, &p, FillRule::Winding, Transform::identity(), None);
        }

        if let Some(ring) = PathBuilder::from_circle(cx, cy, ring_r) {
            let mut p = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            p.set_color(to_skia_color(rim_col));
            let stroke = Stroke {
                width: ring_w,
                ..Stroke::default()
            };
            target.stroke_path(&ring, &p, &stroke, Transform::identity(), None);
        }

        let sec_val = snap.second as f32;
        let min_val = snap.minute as f32 + sec_val / 60.0;
        let hour_val = (snap.hour_24 % 12) as f32 + min_val / 60.0;
        let hour_angle = hour_val * (PI / 6.0) - PI * 0.5;
        let min_angle = min_val * (PI / 30.0) - PI * 0.5;
        let sec_angle = sec_val * (PI / 30.0) - PI * 0.5;

        if display.show_minutes {
            let mut mp = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            mp.set_color(to_skia_color(min_col));
            draw_radial_line(
                target,
                cx,
                cy,
                min_angle,
                0.0,
                ring_r,
                hand_w,
                &mp,
                LineCap::Round,
            );
        }

        if display.show_hours {
            let mut hp = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            hp.set_color(to_skia_color(hour_col));
            draw_radial_line(
                target,
                cx,
                cy,
                hour_angle,
                0.0,
                r * 0.48,
                hand_w,
                &hp,
                LineCap::Round,
            );
        }

        if (display.show_hours || display.show_minutes)
            && let Some(cap) = PathBuilder::from_circle(cx, cy, hand_w * 0.48)
        {
            let mut cp = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            cp.set_color(to_skia_color(hour_col));
            target.fill_path(&cap, &cp, FillRule::Winding, Transform::identity(), None);
        }

        if display.show_seconds {
            let notch_col = Rgba::new(
                sec_col.r,
                sec_col.g,
                sec_col.b,
                (255.0 * layer.opacity.clamp(0.0, 1.0)).round() as u8,
            );
            let notch_r = (ring_w * 0.42).max(2.0);
            let nx = cx + sec_angle.cos() * ring_r;
            let ny = cy + sec_angle.sin() * ring_r;
            if let Some(dot) = PathBuilder::from_circle(nx, ny, notch_r) {
                let mut sp = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                sp.set_color(to_skia_color(notch_col));
                target.fill_path(&dot, &sp, FillRule::Winding, Transform::identity(), None);
            }
        }
        return;
    }

    // 2. Dial face & crisp rim.
    if let Some(circle) = PathBuilder::from_circle(cx, cy, r) {
        let mut p = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        p.set_color(to_skia_color(face_col));
        target.fill_path(&circle, &p, FillRule::Winding, Transform::identity(), None);

        p.set_color(to_skia_color(rim_col));
        let stroke = Stroke {
            width: (3.2 * scale).max(1.5),
            ..Stroke::default()
        };
        target.stroke_path(&circle, &p, &stroke, Transform::identity(), None);
    }

    // 3. Indices / ticks.
    let mut tick_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    tick_paint.set_color(to_skia_color(tick_col));

    match layer.dial_style {
        DialStyle::SwissBaton => {
            for i in 0..60 {
                let angle = (i as f32) * (PI / 30.0) - PI * 0.5;
                let is_hour = i % 5 == 0;
                let is_quarter = i % 15 == 0;
                let outer = r * 0.90;
                let inner = if is_quarter {
                    r * 0.72
                } else if is_hour {
                    r * 0.76
                } else {
                    r * 0.85
                };
                let width = if is_quarter {
                    5.2 * scale
                } else if is_hour {
                    3.8 * scale
                } else {
                    1.5 * scale
                };
                draw_radial_line(target, cx, cy, angle, inner, outer, width, &tick_paint, LineCap::Butt);
            }
        }
        DialStyle::MinimalDots => {
            for i in 0..12 {
                let angle = (i as f32) * (PI / 6.0) - PI * 0.5;
                let dist = r * 0.84;
                let dot_r = if i % 3 == 0 { 4.2 * scale } else { 2.4 * scale };
                if let Some(dot) =
                    PathBuilder::from_circle(cx + angle.cos() * dist, cy + angle.sin() * dist, dot_r)
                {
                    target.fill_path(&dot, &tick_paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        DialStyle::QuarterMarks => {
            for i in [0, 3, 6, 9] {
                let angle = (i as f32) * (PI / 6.0) - PI * 0.5;
                draw_radial_line(
                    target,
                    cx,
                    cy,
                    angle,
                    r * 0.75,
                    r * 0.90,
                    4.5 * scale,
                    &tick_paint,
                    LineCap::Round,
                );
            }
        }
        DialStyle::Clean
        | DialStyle::BoldRing
        | DialStyle::OrbitalHud
        | DialStyle::PrecisionDial
        | DialStyle::RomanSkeleton => {}
    }

    // 4. Hands (Hour, Minute, Seconds).
    let sec_val = snap.second as f32;
    let min_val = snap.minute as f32 + sec_val / 60.0;
    let hour_val = (snap.hour_24 % 12) as f32 + min_val / 60.0;

    let hour_angle = hour_val * (PI / 6.0) - PI * 0.5;
    let min_angle = min_val * (PI / 30.0) - PI * 0.5;
    let sec_angle = sec_val * (PI / 30.0) - PI * 0.5;

    let mut hand_shadow = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    hand_shadow.set_color(to_skia_color(Rgba::new(0, 0, 0, (48.0 * layer.opacity) as u8)));
    let sdx = 1.6 * scale;
    let sdy = 2.6 * scale;
    if display.show_hours {
        draw_radial_line(
            target,
            cx + sdx,
            cy + sdy,
            hour_angle,
            -r * 0.14,
            r * 0.54,
            7.0 * scale,
            &hand_shadow,
            LineCap::Butt,
        );
    }
    if display.show_minutes {
        draw_radial_line(
            target,
            cx + sdx,
            cy + sdy,
            min_angle,
            -r * 0.18,
            r * 0.78,
            4.8 * scale,
            &hand_shadow,
            LineCap::Butt,
        );
    }

    if display.show_hours {
        let mut hp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        hp.set_color(to_skia_color(hour_col));
        draw_radial_line(target, cx, cy, hour_angle, -r * 0.14, r * 0.54, 7.0 * scale, &hp, LineCap::Butt);
    }

    if display.show_minutes {
        let mut mp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        mp.set_color(to_skia_color(min_col));
        draw_radial_line(target, cx, cy, min_angle, -r * 0.18, r * 0.78, 4.8 * scale, &mp, LineCap::Butt);
    }

    if display.show_seconds {
        let mut sp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        sp.set_color(to_skia_color(sec_col));
        draw_radial_line(target, cx, cy, sec_angle, -r * 0.24, r * 0.72, 2.2 * scale, &sp, LineCap::Round);
        let tip_dist = r * 0.72;
        if let Some(paddle) = PathBuilder::from_circle(
            cx + sec_angle.cos() * tip_dist,
            cy + sec_angle.sin() * tip_dist,
            6.5 * scale,
        ) {
            target.fill_path(&paddle, &sp, FillRule::Winding, Transform::identity(), None);
        }
    }

    if let Some(cap) = PathBuilder::from_circle(cx, cy, 5.5 * scale) {
        let mut cp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        cp.set_color(to_skia_color(if layer.show_seconds { sec_col } else { hour_col }));
        target.fill_path(&cap, &cp, FillRule::Winding, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_radial_line(
    target: &mut Pixmap,
    cx: f32,
    cy: f32,
    angle: f32,
    start_r: f32,
    end_r: f32,
    width: f32,
    paint: &Paint,
    cap: LineCap,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx + angle.cos() * start_r, cy + angle.sin() * start_r);
    pb.line_to(cx + angle.cos() * end_r, cy + angle.sin() * end_r);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: width.max(1.0),
            line_cap: cap,
            ..Stroke::default()
        };
        target.stroke_path(&path, paint, &stroke, Transform::identity(), None);
    }
}

/// Renders a crisp 5x7 LED dot-matrix clock, or a 5x5 self-drawing ASCII glyph matrix when `glyph_mode` is enabled.
#[allow(clippy::too_many_arguments)]
pub fn render_dot_matrix(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &DotMatrixLayer,
    resolved_text: &str,
    palette: &ColorPalette,
    scale: f32,
) {
    let active_col = palette
        .resolve(&layer.active_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(layer.opacity);

    if layer.ascii_style != AsciiArtStyle::None {
        render_ascii_art_banner(
            target,
            font_system,
            swash_cache,
            layer,
            resolved_text,
            active_col,
            palette,
            scale,
        );
        return;
    }

    if layer.glyph_mode {
        render_ascii_glyph_matrix(
            target,
            font_system,
            swash_cache,
            layer,
            resolved_text,
            active_col,
            palette,
            scale,
        );
        return;
    }

    let inactive_col = palette
        .resolve(&layer.inactive_color)
        .unwrap_or(Rgba::new(255, 255, 255, 28))
        .with_alpha_factor(layer.opacity);

    let r = (layer.dot_radius * scale).max(1.0);
    let step = (layer.dot_spacing * scale).max(r * 2.1);

    let Some(mut active_pix) = Pixmap::new(target.width(), target.height()) else {
        return;
    };

    let mut active_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    active_paint.set_color(to_skia_color(active_col));

    let mut inactive_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    inactive_paint.set_color(to_skia_color(inactive_col));

    let mut cursor_x = layer.x * scale;
    let base_y = layer.y * scale;

    for ch in resolved_text.chars() {
        let (cols, bitmap) = dot_glyph_5x7(ch);
        for (row_idx, &row_bits) in bitmap.iter().enumerate() {
            for col_idx in 0..cols {
                let cx = cursor_x + col_idx as f32 * step + r;
                let cy = base_y + row_idx as f32 * step + r;
                let bit = (row_bits >> (cols - 1 - col_idx)) & 1;
                if let Some(dot) = PathBuilder::from_circle(cx, cy, r) {
                    if bit == 1 {
                        active_pix.fill_path(
                            &dot,
                            &active_paint,
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                    } else {
                        target.fill_path(
                            &dot,
                            &inactive_paint,
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
        }
        cursor_x += (cols as f32 + 1.2) * step;
    }

    if let Some(glow_spec) = &layer.glow_color
        && let Ok(glow_col) = palette.resolve(glow_spec)
    {
        let mut glow = active_pix.clone();
        tint_pixmap_from_alpha(&mut glow, glow_col.with_alpha_factor(0.35), 1.0);
        gaussian_blur_pixmap(&mut glow, 5.0 * scale);
        target.draw_pixmap(0, 0, glow.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    target.draw_pixmap(
        0,
        0,
        active_pix.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn dot_glyph_5x7(ch: char) -> (usize, [u8; 7]) {
    match ch {
        '0' => (5, [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
        '1' => (5, [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
        '2' => (5, [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111]),
        '3' => (5, [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110]),
        '4' => (5, [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
        '5' => (5, [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
        '6' => (5, [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110]),
        '7' => (5, [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
        '8' => (5, [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
        '9' => (5, [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b11100]),
        ':' => (3, [0b000, 0b010, 0b010, 0b000, 0b010, 0b010, 0b000]),
        '.' => (3, [0b000, 0b000, 0b000, 0b000, 0b000, 0b010, 0b010]),
        '-' => (4, [0b0000, 0b0000, 0b0000, 0b1111, 0b0000, 0b0000, 0b0000]),
        _ => (3, [0; 7]),
    }
}

/// Renders a bar or circular arc progress indicator.
pub fn render_progress(
    target: &mut Pixmap,
    layer: &ProgressLayer,
    snap: &TimeSnapshot,
    palette: &ColorPalette,
    scale: f32,
) {
    let progress = match layer.metric {
        ProgressMetric::Seconds => snap.second_progress(),
        ProgressMetric::Minutes => snap.minute_progress(),
        ProgressMetric::Day => snap.day_progress(),
    }
    .clamp(0.0, 1.0);

    let track_col = palette
        .resolve(&layer.track_color)
        .unwrap_or(Rgba::new(255, 255, 255, 40))
        .with_alpha_factor(layer.opacity);
    let fill_col = palette
        .resolve(&layer.fill_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(layer.opacity);

    let x = layer.x * scale;
    let y = layer.y * scale;
    let w = layer.w * scale;
    let h = layer.h * scale;
    let thickness = (layer.thickness * scale).max(1.5);

    match layer.kind {
        ProgressKind::Bar => {
            let radius = h * 0.5;
            if let Some(track) = rounded_rect_path(x, y, w, h, radius) {
                let mut tp = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                tp.set_color(to_skia_color(track_col));
                target.fill_path(&track, &tp, FillRule::Winding, Transform::identity(), None);
            }
            let fill_w = (w * progress).max(h.min(w));
            if progress > 0.002
                && let Some(fill) = rounded_rect_path(x, y, fill_w, h, radius)
            {
                let mut fp = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                fp.set_color(to_skia_color(fill_col));
                target.fill_path(&fill, &fp, FillRule::Winding, Transform::identity(), None);
            }
        }
        ProgressKind::Arc => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let r = (w.min(h) - thickness) * 0.5;
            if r <= 1.0 {
                return;
            }

            let stroke = Stroke {
                width: thickness,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };

            if let Some(ring) = PathBuilder::from_circle(cx, cy, r) {
                let mut tp = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                tp.set_color(to_skia_color(track_col));
                target.stroke_path(&ring, &tp, &stroke, Transform::identity(), None);
            }

            if progress > 0.005 {
                let sweep = progress * 2.0 * PI;
                let segments = ((sweep / (2.0 * PI)) * 72.0).ceil().max(4.0) as usize;
                let start = -PI * 0.5;
                let mut pb = PathBuilder::new();
                for i in 0..=segments {
                    let a = start + sweep * (i as f32 / segments as f32);
                    let px = cx + a.cos() * r;
                    let py = cy + a.sin() * r;
                    if i == 0 {
                        pb.move_to(px, py);
                    } else {
                        pb.line_to(px, py);
                    }
                }
                if let Some(arc_path) = pb.finish() {
                    let mut fp = Paint {
                        anti_alias: true,
                        ..Paint::default()
                    };
                    fp.set_color(to_skia_color(fill_col));
                    target.stroke_path(&arc_path, &fp, &stroke, Transform::identity(), None);
                }
            }
        }
    }
}

/// Renders a bold modernist vertical barcode whose bar widths dynamically encode `resolved_text`.
pub fn render_barcode(
    target: &mut Pixmap,
    layer: &BarcodeLayer,
    resolved_text: &str,
    palette: &ColorPalette,
    scale: f32,
) {
    let eff_opacity = layer.opacity.clamp(0.0, 1.0);
    if eff_opacity <= 0.005 || resolved_text.trim().is_empty() {
        return;
    }

    let x = layer.x * scale;
    let y = layer.y * scale;
    let w = (layer.w * scale).max(16.0);
    let h = (layer.h * scale).max(12.0);

    // Encode each character into bold architectural (bar_units, gap_units) segments.
    let mut segments: Vec<(bool, f32)> = Vec::with_capacity(resolved_text.len() * 4);
    for ch in resolved_text.chars() {
        let pattern: &[(bool, f32)] = match ch {
            '0' => &[(true, 2.1), (false, 1.05), (true, 1.0), (false, 1.35)],
            '1' => &[(true, 2.2), (false, 1.45), (true, 1.0), (false, 1.0)],
            '2' => &[(true, 1.0), (false, 1.05), (true, 2.2), (false, 1.35)],
            '3' => &[(true, 2.0), (false, 1.0), (true, 1.85), (false, 1.25)],
            '4' => &[(true, 2.15), (false, 1.05), (true, 1.0), (false, 1.35)],
            '5' => &[(true, 2.2), (false, 1.15), (true, 1.0), (false, 1.45)],
            '6' => &[(true, 2.1), (false, 1.0), (true, 1.05), (false, 1.4)],
            '7' => &[(true, 1.85), (false, 1.4), (true, 1.85), (false, 1.05)],
            '8' => &[(true, 2.15), (false, 1.0), (true, 1.2), (false, 1.35)],
            '9' => &[(true, 1.2), (false, 1.35), (true, 2.05), (false, 1.15)],
            ':' => &[(true, 1.0), (false, 1.45)],
            _ => &[(false, 0.9)],
        };
        segments.extend_from_slice(pattern);
    }

    // Trim trailing gaps so the rightmost bar aligns flush with `x + w`.
    while segments.last().is_some_and(|(is_bar, _)| !*is_bar) {
        segments.pop();
    }
    let total_units: f32 = segments.iter().map(|(_, u)| *u).sum();
    if total_units <= 0.1 {
        return;
    }

    let Some(mut layer_pix) = Pixmap::new(target.width(), target.height()) else {
        return;
    };

    let col = palette
        .resolve(&layer.bar_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(eff_opacity);
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(col));

    let unit_px = w / total_units;
    let mut cursor_x = x;
    for (is_bar, units) in segments {
        let seg_w = units * unit_px;
        if is_bar && let Some(rect) = Rect::from_xywh(cursor_x, y, seg_w.max(1.0), h) {
            layer_pix.fill_rect(rect, &paint, Transform::identity(), None);
        }
        cursor_x += seg_w;
    }

    composite_with_effects(target, &layer_pix, &layer.effects, palette, scale);
}

#[allow(clippy::too_many_arguments)]
fn draw_arc_band(
    target: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    start_deg_cw_from_12: f32,
    end_deg_cw_from_12: f32,
    width: f32,
    color: Rgba,
    cap: LineCap,
) {
    let sweep = end_deg_cw_from_12 - start_deg_cw_from_12;
    if sweep.abs() < 0.2 || radius <= 1.0 || color.a == 0 {
        return;
    }
    let steps = ((sweep.abs() / 360.0) * 108.0).ceil().max(4.0) as usize;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let deg = start_deg_cw_from_12 + sweep * (i as f32 / steps as f32);
        let rad = (deg - 90.0).to_radians();
        let px = cx + rad.cos() * radius;
        let py = cy + rad.sin() * radius;
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        let stroke = Stroke {
            width: width.max(0.7),
            line_cap: cap,
            ..Stroke::default()
        };
        target.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_circle_ring(target: &mut Pixmap, cx: f32, cy: f32, radius: f32, width: f32, color: Rgba) {
    if radius <= 1.0 || color.a == 0 {
        return;
    }
    if let Some(circle) = PathBuilder::from_circle(cx, cy, radius) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        let stroke = Stroke {
            width: width.max(0.7),
            ..Stroke::default()
        };
        target.stroke_path(&circle, &paint, &stroke, Transform::identity(), None);
    }
}

/// Renders the concentric futuristic segmented HUD analog clock (`orbital_hud`).
#[allow(clippy::too_many_arguments)]
fn render_orbital_hud(
    target: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    snap: &TimeSnapshot,
    display: DisplayElements,
    rim_col: Rgba,
    hour_col: Rgba,
    min_col: Rgba,
    sec_col: Rgba,
    scale: f32,
) {
    let sec_val = snap.second as f32;
    let min_val = snap.minute as f32 + sec_val / 60.0;
    let hour_val = (snap.hour_24 % 12) as f32 + min_val / 60.0;

    // 1. Outermost thin circular track + bright frosted sweeping arc.
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.96,
        r * 0.044,
        rim_col.with_alpha_factor(0.24),
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.96,
        128.0,
        290.0,
        r * 0.044,
        rim_col.with_alpha_factor(0.86),
        LineCap::Butt,
    );

    // 2. Concentric subtle structural track rings.
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.65,
        r * 0.036,
        rim_col.with_alpha_factor(0.18),
    );
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.56,
        r * 0.044,
        rim_col.with_alpha_factor(0.46),
    );

    // 3. Left sweeping orbital arcs (frosted white + subtle dark-grey top extension).
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.85,
        208.0,
        300.0,
        r * 0.056,
        rim_col.with_alpha_factor(0.84),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.85,
        302.0,
        358.0,
        r * 0.052,
        rim_col.with_alpha_factor(0.22),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.77,
        208.0,
        262.0,
        r * 0.046,
        rim_col.with_alpha_factor(0.48),
        LineCap::Butt,
    );

    // 4. Right side telemetry multi-track arcs.
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.88,
        62.0,
        122.0,
        r * 0.054,
        rim_col.with_alpha_factor(0.36),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.79,
        66.0,
        92.0,
        r * 0.042,
        rim_col.with_alpha_factor(0.22),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.72,
        66.0,
        92.0,
        r * 0.032,
        rim_col.with_alpha_factor(0.18),
        LineCap::Butt,
    );

    // 5. Lower-right bold segmented HUD blocks + dark backing band.
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.77,
        122.0,
        204.0,
        r * 0.145,
        Rgba::new(20, 20, 24, 96),
        LineCap::Butt,
    );
    for (a0, a1) in [(125.0, 148.0), (154.0, 176.0), (183.0, 198.0)] {
        draw_arc_band(
            target,
            cx,
            cy,
            r * 0.77,
            a0,
            a1,
            r * 0.125,
            rim_col.with_alpha_factor(0.86),
            LineCap::Butt,
        );
    }
    // Lower micro accent dashes on r * 0.88.
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.89,
        142.0,
        166.0,
        r * 0.036,
        rim_col.with_alpha_factor(0.86),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.89,
        170.0,
        174.0,
        r * 0.036,
        rim_col.with_alpha_factor(0.86),
        LineCap::Butt,
    );

    // 6. Dynamic inner time-progress arcs (sweeping smoothly with current hour & minute).
    let hour_sweep = (hour_val / 12.0) * 360.0;
    let min_sweep = (min_val / 60.0) * 360.0;
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.65,
        0.0,
        hour_sweep.clamp(32.0, 358.0),
        r * 0.042,
        rim_col.with_alpha_factor(0.84),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.60,
        0.0,
        min_sweep.clamp(24.0, 358.0),
        r * 0.034,
        rim_col.with_alpha_factor(0.56),
        LineCap::Butt,
    );

    // 7. Delicate precision hands + signature sky-blue seconds needle.
    let hour_angle = hour_val * (PI / 6.0) - PI * 0.5;
    let min_angle = min_val * (PI / 30.0) - PI * 0.5;
    let sec_angle = sec_val * (PI / 30.0) - PI * 0.5;

    if display.show_hours {
        let mut hp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        hp.set_color(to_skia_color(hour_col));
        draw_radial_line(
            target,
            cx,
            cy,
            hour_angle,
            0.0,
            r * 0.36,
            (2.0 * scale).max(1.2),
            &hp,
            LineCap::Round,
        );
    }

    if display.show_minutes {
        let mut mp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        mp.set_color(to_skia_color(min_col));
        draw_radial_line(
            target,
            cx,
            cy,
            min_angle,
            0.0,
            r * 0.51,
            (1.6 * scale).max(1.1),
            &mp,
            LineCap::Round,
        );
    }

    if display.show_seconds {
        let mut sp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        sp.set_color(to_skia_color(sec_col));
        draw_radial_line(
            target,
            cx,
            cy,
            sec_angle,
            0.0,
            r * 0.53,
            (1.5 * scale).max(1.0),
            &sp,
            LineCap::Round,
        );
    }

    if let Some(cap) = PathBuilder::from_circle(cx, cy, (r * 0.036).max(2.5)) {
        let mut cp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        cp.set_color(to_skia_color(hour_col));
        target.fill_path(&cap, &cp, FillRule::Winding, Transform::identity(), None);
    }
}

/// Renders the horological 1440-minute Precision Dial chronograph (`precision_dial`).
#[allow(clippy::too_many_arguments)]
fn render_precision_dial(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    cx: f32,
    cy: f32,
    r: f32,
    snap: &TimeSnapshot,
    locale: Locale,
    display: DisplayElements,
    rim_col: Rgba,
    tick_col: Rgba,
    hand_col: Rgba,
    scale: f32,
) {
    // 1. Outermost dense 240-tick vernier scale ring.
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.995,
        0.9 * scale,
        rim_col.with_alpha_factor(0.55),
    );
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.945,
        0.9 * scale,
        rim_col.with_alpha_factor(0.50),
    );
    let mut fine_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    fine_paint.set_color(to_skia_color(tick_col.with_alpha_factor(0.55)));
    for i in 0..240 {
        let angle = (i as f32) * (2.0 * PI / 240.0) - PI * 0.5;
        let w = if i % 20 == 0 {
            1.4 * scale
        } else {
            0.65 * scale
        };
        draw_radial_line(
            target,
            cx,
            cy,
            angle,
            r * 0.945,
            r * 0.995,
            w,
            &fine_paint,
            LineCap::Butt,
        );
    }

    // 2. Second bezel track (12 major divisions + 60 minor ticks).
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.855,
        1.0 * scale,
        rim_col.with_alpha_factor(0.45),
    );
    let mut mid_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    mid_paint.set_color(to_skia_color(tick_col.with_alpha_factor(0.75)));
    for i in 0..60 {
        let angle = (i as f32) * (PI / 30.0) - PI * 0.5;
        let is_major = i % 5 == 0;
        let inner = if is_major { r * 0.86 } else { r * 0.91 };
        let w = if is_major { 1.4 * scale } else { 0.8 * scale };
        draw_radial_line(
            target,
            cx,
            cy,
            angle,
            inner,
            r * 0.942,
            w,
            &mid_paint,
            LineCap::Butt,
        );
    }

    // 3. Dotted micro-ring + translucent sweeping day/hour progress arcs.
    let mut dot_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    dot_paint.set_color(to_skia_color(tick_col.with_alpha_factor(0.52)));
    for i in 0..120 {
        let angle = (i as f32) * (2.0 * PI / 120.0) - PI * 0.5;
        let dist = r * 0.822;
        if let Some(dot) =
            PathBuilder::from_circle(cx + angle.cos() * dist, cy + angle.sin() * dist, (0.95 * scale).max(0.6))
        {
            target.fill_path(&dot, &dot_paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    let day_deg = snap.day_progress() * 360.0;
    let sec_val = snap.second as f32;
    let min_val = snap.minute as f32 + sec_val / 60.0;
    let hour12_val = (snap.hour_24 % 12) as f32 + min_val / 60.0;
    let dial_deg = (hour12_val / 12.0) * 360.0;

    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.785,
        0.0,
        dial_deg.max(12.0),
        r * 0.044,
        rim_col.with_alpha_factor(0.32),
        LineCap::Butt,
    );
    draw_arc_band(
        target,
        cx,
        cy,
        r * 0.785,
        180.0,
        (180.0 + day_deg * 0.45).min(345.0),
        r * 0.044,
        rim_col.with_alpha_factor(0.24),
        LineCap::Butt,
    );

    // 4. Inner 60-tick graduation ring + bright major hour ticks.
    draw_circle_ring(
        target,
        cx,
        cy,
        r * 0.76,
        1.1 * scale,
        rim_col.with_alpha_factor(0.55),
    );
    let mut major_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    major_paint.set_color(to_skia_color(hand_col.with_alpha_factor(0.95)));
    for i in 0..60 {
        let angle = (i as f32) * (PI / 30.0) - PI * 0.5;
        let is_major = i % 5 == 0;
        let inner = if is_major { r * 0.69 } else { r * 0.722 };
        if is_major {
            draw_radial_line(
                target,
                cx,
                cy,
                angle,
                inner,
                r * 0.762,
                2.0 * scale,
                &major_paint,
                LineCap::Butt,
            );
        } else {
            draw_radial_line(
                target,
                cx,
                cy,
                angle,
                inner,
                r * 0.758,
                0.85 * scale,
                &mid_paint,
                LineCap::Butt,
            );
        }
    }

    // 5. Dual horological 720 / 1440 minute markers around the inner rim.
    const LABELS: [(&str, &str); 12] = [
        ("720", "1440"),
        ("60", "780"),
        ("120", "840"),
        ("180", "900"),
        ("240", "960"),
        ("300", "1020"),
        ("360", "1080"),
        ("420", "1140"),
        ("480", "1200"),
        ("540", "1260"),
        ("600", "1320"),
        ("660", "1380"),
    ];
    let lbl_size = (r * 0.062).max(6.0);
    let lbl_col = rim_col.with_alpha_factor(0.84);
    for (idx, (am, pm)) in LABELS.iter().enumerate() {
        let angle = (idx as f32) * (PI / 6.0) - PI * 0.5;
        let dist = r * 0.612;
        let lx = cx + angle.cos() * dist;
        let ly = cy + angle.sin() * dist;
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            am,
            "DM Mono",
            500,
            lbl_size,
            lbl_col,
            lx,
            ly - lbl_size * 0.52,
            0.0,
        );
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            pm,
            "DM Mono",
            400,
            lbl_size * 0.92,
            lbl_col.with_alpha_factor(0.85),
            lx,
            ly + lbl_size * 0.52,
            0.0,
        );
    }

    // 6. Top Sub-Dial: concentric progress rings + clean HH:MM & Day.
    let top_cy = cy - r * 0.275;
    let top_r = r * 0.195;
    draw_circle_ring(
        target,
        cx,
        top_cy,
        top_r,
        1.2 * scale,
        rim_col.with_alpha_factor(0.55),
    );
    draw_circle_ring(
        target,
        cx,
        top_cy,
        top_r * 0.84,
        1.0 * scale,
        rim_col.with_alpha_factor(0.45),
    );
    draw_arc_band(
        target,
        cx,
        top_cy,
        top_r * 0.92,
        180.0,
        180.0 + day_deg.clamp(45.0, 340.0),
        2.6 * scale,
        hand_col.with_alpha_factor(0.92),
        LineCap::Butt,
    );
    if display.show_hours || display.show_minutes {
        let hm = format!("{:02}:{:02}", snap.hour_24, snap.minute);
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &hm,
            "DM Mono",
            500,
            (r * 0.068).max(6.5),
            hand_col.with_alpha_factor(0.92),
            cx,
            top_cy - r * 0.025,
            0.0,
        );
    }
    if display.show_day {
        let wd = day_short(snap.weekday, locale).to_uppercase();
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &wd,
            "DM Mono",
            400,
            (r * 0.048).max(5.5),
            rim_col.with_alpha_factor(0.75),
            cx,
            top_cy + r * 0.055,
            0.0,
        );
    }

    // 7. Bottom Sub-Dial: concentric rings + crisp Date & Year.
    let bot_cy = cy + r * 0.305;
    let bot_r = r * 0.155;
    draw_circle_ring(
        target,
        cx,
        bot_cy,
        bot_r,
        1.1 * scale,
        rim_col.with_alpha_factor(0.52),
    );
    draw_circle_ring(
        target,
        cx,
        bot_cy,
        bot_r * 0.84,
        0.9 * scale,
        rim_col.with_alpha_factor(0.40),
    );
    if display.show_date {
        let dt = format_tokens("{date} {month_short}", snap, locale).to_uppercase();
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &dt,
            "DM Mono",
            500,
            (r * 0.050).max(5.5),
            hand_col.with_alpha_factor(0.88),
            cx,
            bot_cy - r * 0.026,
            0.0,
        );
        let yr = format!("{:04}", snap.year);
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &yr,
            "DM Mono",
            400,
            (r * 0.046).max(5.2),
            rim_col.with_alpha_factor(0.72),
            cx,
            bot_cy + r * 0.042,
            0.0,
        );
    }

    // 8. Signature Right-Side Serif Day-Minutes (`787`) & Seconds (`52`) readout.
    let read_x = cx + r * 0.285;
    if display.show_hours || display.show_minutes {
        let day_mins = format!("{}", snap.hour_24 * 60 + snap.minute);
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &day_mins,
            "Cormorant Garamond",
            600,
            (r * 0.245).max(14.0),
            hand_col.with_alpha_factor(0.95),
            read_x,
            cy,
            0.0,
        );
    }
    if display.show_seconds {
        let sec_txt = format!("{:02}", snap.second);
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            &sec_txt,
            "Cormorant Garamond",
            600,
            (r * 0.145).max(10.0),
            hand_col.with_alpha_factor(0.88),
            read_x + r * 0.07,
            cy + r * 0.20,
            0.0,
        );
    }

    // 9. Long razor-sharp white chronograph pointer needle + center pivot.
    if display.show_hours || display.show_minutes {
        let ptr_angle = (dial_deg - 90.0).to_radians();
        let mut pp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        pp.set_color(to_skia_color(hand_col));
        draw_radial_line(
            target,
            cx,
            cy,
            ptr_angle,
            -r * 0.08,
            r * 0.77,
            (2.2 * scale).max(1.3),
            &pp,
            LineCap::Round,
        );
        if let Some(cap) = PathBuilder::from_circle(cx, cy, (r * 0.026).max(2.2)) {
            target.fill_path(&cap, &pp, FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// Renders the classic open Skeleton Roman Numeral Railway Clock (`roman_skeleton`).
#[allow(clippy::too_many_arguments)]
fn render_roman_skeleton(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    cx: f32,
    cy: f32,
    r: f32,
    snap: &TimeSnapshot,
    display: DisplayElements,
    rim_col: Rgba,
    hour_col: Rgba,
    min_col: Rgba,
    sec_col: Rgba,
    scale: f32,
) {
    // 1. Outer railway minute chapter track (twin concentric rings + 60 crossbars).
    let out_a = r * 0.995;
    let out_b = r * 0.930;
    draw_circle_ring(target, cx, cy, out_a, (1.55 * scale).max(1.0), rim_col);
    draw_circle_ring(target, cx, cy, out_b, (1.45 * scale).max(1.0), rim_col);

    // 2. Inner railway chapter track.
    let in_a = r * 0.642;
    let in_b = r * 0.585;
    draw_circle_ring(target, cx, cy, in_a, (1.4 * scale).max(1.0), rim_col);
    draw_circle_ring(target, cx, cy, in_b, (1.35 * scale).max(1.0), rim_col);

    let mut track_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    track_paint.set_color(to_skia_color(rim_col));
    for i in 0..60 {
        let angle = (i as f32) * (PI / 30.0) - PI * 0.5;
        let w = if i % 5 == 0 {
            (2.2 * scale).max(1.3)
        } else {
            (1.15 * scale).max(0.8)
        };
        draw_radial_line(
            target,
            cx,
            cy,
            angle,
            out_b,
            out_a,
            w,
            &track_paint,
            LineCap::Butt,
        );
        draw_radial_line(
            target,
            cx,
            cy,
            angle,
            in_b,
            in_a,
            w * 0.9,
            &track_paint,
            LineCap::Butt,
        );
    }

    // 3. Radially oriented classic serif Roman numerals around the skeleton chapter ring.
    const ROMAN: [&str; 12] = [
        "XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI",
    ];
    let num_r = r * 0.785;
    let num_size = (r * 0.225).max(9.0);
    for (i, numeral) in ROMAN.iter().enumerate() {
        let deg_cw = (i as f32) * 30.0;
        let rad = (deg_cw - 90.0).to_radians();
        let nx = cx + rad.cos() * num_r;
        let ny = cy + rad.sin() * num_r;
        // Keep bottom numerals readable like traditional European skeleton clocks (or radial outward).
        let rot = if (4..=8).contains(&i) {
            deg_cw + 180.0
        } else {
            deg_cw
        };
        render_rotated_centered_text(
            target,
            font_system,
            swash_cache,
            numeral,
            "Cormorant Garamond",
            600,
            num_size,
            rim_col,
            nx,
            ny,
            rot,
        );
    }

    // 4. Hands: crisp white batons with signature crimson red tips + crimson sweeping seconds needle.
    let sec_val = snap.second as f32;
    let min_val = snap.minute as f32 + sec_val / 60.0;
    let hour_val = (snap.hour_24 % 12) as f32 + min_val / 60.0;

    let hour_angle = hour_val * (PI / 6.0) - PI * 0.5;
    let min_angle = min_val * (PI / 30.0) - PI * 0.5;
    let sec_angle = sec_val * (PI / 30.0) - PI * 0.5;

    let mut tip_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    tip_paint.set_color(to_skia_color(sec_col));

    if display.show_hours {
        let hw = (r * 0.056).max(2.6);
        let mut hp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        hp.set_color(to_skia_color(hour_col));
        draw_radial_line(
            target,
            cx,
            cy,
            hour_angle,
            -r * 0.04,
            r * 0.51,
            hw,
            &hp,
            LineCap::Butt,
        );
        draw_radial_line(
            target,
            cx,
            cy,
            hour_angle,
            r * 0.51,
            r * 0.59,
            hw,
            &tip_paint,
            LineCap::Butt,
        );
    }

    if display.show_minutes {
        let mw = (r * 0.048).max(2.2);
        let mut mp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        mp.set_color(to_skia_color(min_col));
        draw_radial_line(
            target,
            cx,
            cy,
            min_angle,
            -r * 0.05,
            r * 0.80,
            mw,
            &mp,
            LineCap::Butt,
        );
        draw_radial_line(
            target,
            cx,
            cy,
            min_angle,
            r * 0.815,
            r * 0.90,
            mw,
            &tip_paint,
            LineCap::Butt,
        );
    }

    if display.show_seconds {
        draw_radial_line(
            target,
            cx,
            cy,
            sec_angle,
            -r * 0.28,
            r * 0.94,
            (2.0 * scale).max(1.2),
            &tip_paint,
            LineCap::Round,
        );
        // Classic broadened crimson counterweight tail.
        draw_radial_line(
            target,
            cx,
            cy,
            sec_angle,
            -r * 0.28,
            -r * 0.11,
            (r * 0.042).max(2.4),
            &tip_paint,
            LineCap::Butt,
        );
    }

    if let Some(cap) = PathBuilder::from_circle(cx, cy, (r * 0.038).max(2.8)) {
        target.fill_path(&cap, &tip_paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Renders a 5x5 self-drawing ASCII art digit clock where each big numeral is built
/// out of its own small monospace character (e.g. big `0` made of `0`s, big `4` made of `4`s).
#[allow(clippy::too_many_arguments)]
fn render_ascii_glyph_matrix(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &DotMatrixLayer,
    resolved_text: &str,
    active_col: Rgba,
    palette: &ColorPalette,
    scale: f32,
) {
    if resolved_text.trim().is_empty() || active_col.a == 0 {
        return;
    }

    let chars: Vec<char> = resolved_text.chars().collect();
    let mut total_cols = 0.0_f32;
    for (idx, &ch) in chars.iter().enumerate() {
        let (cols, _) = ascii_glyph_5x5(ch);
        total_cols += cols as f32;
        if idx + 1 < chars.len() {
            let next = chars[idx + 1];
            total_cols += if ch == ':' || next == ':' { 1.4 } else { 1.9 };
        }
    }
    if total_cols <= 0.1 {
        return;
    }

    let mut step_x = (layer.dot_spacing * scale).max(4.0);
    let max_avail_w = (target.width() as f32 - (layer.x * scale * 2.0).max(16.0 * scale)).max(40.0);
    let desired_w = total_cols * step_x;
    if desired_w > max_avail_w {
        step_x *= (max_avail_w / desired_w).clamp(0.42, 1.0);
    }
    let step_y = step_x * 1.68;
    let fsize = (step_x * 1.48).clamp(5.0, 96.0);

    let total_w = total_cols * step_x;
    let total_h = 5.0 * step_y;
    let start_x = ((target.width() as f32 - total_w) * 0.5).max(4.0 * scale);
    let base_y = ((target.height() as f32 - total_h) * 0.5).max(4.0 * scale);

    let Some(mut active_pix) = Pixmap::new(target.width(), target.height()) else {
        return;
    };
    let font_name = layer.font.as_deref().unwrap_or("JetBrains Mono");

    let mut cursor_x = start_x;
    let mut buf = [0_u8; 4];
    for (idx, &ch) in chars.iter().enumerate() {
        let (cols, bitmap) = ascii_glyph_5x5(ch);
        let ch_str = ch.encode_utf8(&mut buf);
        for (row_idx, &row_bits) in bitmap.iter().enumerate() {
            for col_idx in 0..cols {
                let bit = (row_bits >> (cols - 1 - col_idx)) & 1;
                if bit == 1 {
                    let cx = cursor_x + (col_idx as f32 + 0.5) * step_x;
                    let cy = base_y + (row_idx as f32 + 0.5) * step_y;
                    render_rotated_centered_text(
                        &mut active_pix,
                        font_system,
                        swash_cache,
                        ch_str,
                        font_name,
                        700,
                        fsize,
                        active_col,
                        cx,
                        cy,
                        0.0,
                    );
                }
            }
        }
        let gap = if idx + 1 < chars.len() {
            let next = chars[idx + 1];
            if ch == ':' || next == ':' { 1.4 } else { 1.9 }
        } else {
            0.0
        };
        cursor_x += (cols as f32 + gap) * step_x;
    }

    if let Some(glow_spec) = &layer.glow_color
        && let Ok(glow_col) = palette.resolve(glow_spec)
    {
        let mut glow = active_pix.clone();
        tint_pixmap_from_alpha(&mut glow, glow_col.with_alpha_factor(0.32), 1.0);
        gaussian_blur_pixmap(&mut glow, 6.0 * scale);
        target.draw_pixmap(
            0,
            0,
            glow.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    target.draw_pixmap(
        0,
        0,
        active_pix.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn ascii_glyph_5x5(ch: char) -> (usize, [u8; 5]) {
    match ch {
        '0' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b01110]),
        '1' => (5, [0b00100, 0b01100, 0b00100, 0b00100, 0b01110]),
        '2' => (5, [0b01110, 0b10001, 0b00110, 0b01000, 0b11111]),
        '3' => (5, [0b11110, 0b00001, 0b01110, 0b00001, 0b11110]),
        '4' => (5, [0b10001, 0b10001, 0b11111, 0b00001, 0b00001]),
        '5' => (5, [0b11111, 0b10000, 0b11110, 0b00001, 0b11110]),
        '6' => (5, [0b01110, 0b10000, 0b11110, 0b10001, 0b01110]),
        '7' => (5, [0b11111, 0b00010, 0b00100, 0b01000, 0b01000]),
        '8' => (5, [0b01110, 0b10001, 0b01110, 0b10001, 0b01110]),
        '9' => (5, [0b01110, 0b10001, 0b01111, 0b00001, 0b01110]),
        ':' => (1, [0b0, 0b1, 0b0, 0b1, 0b0]),
        _ => (2, [0, 0, 0, 0, 0]),
    }
}

/// Renders a live multi-line ASCII-art banner clock (FIGlet Standard, FIGlet Slant, or ANSI Shadow).
#[allow(clippy::too_many_arguments)]
fn render_ascii_art_banner(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &DotMatrixLayer,
    resolved_text: &str,
    active_col: Rgba,
    palette: &ColorPalette,
    scale: f32,
) {
    let trimmed = resolved_text.trim();
    if trimmed.is_empty() || active_col.a == 0 {
        return;
    }

    let rows_count = match layer.ascii_style {
        AsciiArtStyle::AnsiShadow => 6,
        AsciiArtStyle::Figlet | AsciiArtStyle::Slant | AsciiArtStyle::None => 5,
    };

    let mut lines: Vec<String> = vec![String::new(); rows_count];
    let chars: Vec<char> = trimmed.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        let glyph_rows: &[&str] = match layer.ascii_style {
            AsciiArtStyle::Figlet => figlet_standard_glyph(ch),
            AsciiArtStyle::Slant => figlet_slant_glyph(ch),
            AsciiArtStyle::AnsiShadow => ansi_shadow_glyph(ch),
            AsciiArtStyle::None => &[],
        };
        for (r, line) in lines.iter_mut().enumerate() {
            if let Some(seg) = glyph_rows.get(r) {
                line.push_str(seg);
            }
            if idx + 1 < chars.len() {
                line.push(' ');
            }
        }
    }

    let total_cols = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    if total_cols == 0 {
        return;
    }

    let font_name = layer.font.as_deref().unwrap_or("JetBrains Mono");
    let weight = match layer.ascii_style {
        AsciiArtStyle::AnsiShadow => 400,
        AsciiArtStyle::Figlet | AsciiArtStyle::Slant | AsciiArtStyle::None => 700,
    };
    let line_mul = match layer.ascii_style {
        AsciiArtStyle::AnsiShadow => 1.02,
        AsciiArtStyle::Figlet | AsciiArtStyle::Slant | AsciiArtStyle::None => 1.14,
    };

    // Base font size from dot_spacing, auto-fit horizontally so HH:MM:SS never clips.
    let mut fsize = (layer.dot_spacing * scale).clamp(6.0, 72.0);
    let max_avail_w = (target.width() as f32 - (layer.x * scale * 2.0).max(16.0 * scale)).max(80.0);
    let base_cell_w = measure_monospace_advance(font_system, font_name, weight, fsize);
    let desired_w = total_cols as f32 * base_cell_w;
    if desired_w > max_avail_w && desired_w > 1.0 {
        fsize = (fsize * (max_avail_w / desired_w)).clamp(5.5, 72.0);
    }

    let cell_w = measure_monospace_advance(font_system, font_name, weight, fsize);
    let total_w = total_cols as f32 * cell_w;
    let left_x = ((target.width() as f32 - total_w) * 0.5).max(4.0 * scale);
    let row_step = fsize * line_mul;
    let top_y = (layer.y * scale).max(4.0 * scale);

    let Some(mut active_pix) = Pixmap::new(target.width(), target.height()) else {
        return;
    };

    for (r, line) in lines.iter().enumerate() {
        let baseline_y = top_y + (r as f32 * row_step) + fsize * 0.88;
        render_monospace_line_left(
            &mut active_pix,
            font_system,
            swash_cache,
            line,
            font_name,
            weight,
            fsize,
            active_col,
            left_x,
            baseline_y,
        );
    }

    if let Some(glow_spec) = &layer.glow_color
        && let Ok(glow_col) = palette.resolve(glow_spec)
    {
        let mut glow = active_pix.clone();
        tint_pixmap_from_alpha(&mut glow, glow_col.with_alpha_factor(0.36), 1.0);
        gaussian_blur_pixmap(&mut glow, 6.0 * scale);
        target.draw_pixmap(
            0,
            0,
            glow.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    target.draw_pixmap(
        0,
        0,
        active_pix.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn figlet_standard_glyph(ch: char) -> &'static [&'static str] {
    match ch {
        '0' => &[
            "  ___  ",
            " / _ \\ ",
            "| | | |",
            "| |_| |",
            " \\___/ ",
        ],
        '1' => &[
            "  _  ",
            " / | ",
            " | | ",
            " | | ",
            " |_| ",
        ],
        '2' => &[
            " ____  ",
            "|___ \\ ",
            "  __) |",
            " / __/ ",
            "|_____|",
        ],
        '3' => &[
            " _____ ",
            "|___ / ",
            "  |_ \\ ",
            " ___) |",
            "|____/ ",
        ],
        '4' => &[
            " _  _   ",
            "| || |  ",
            "| || |_ ",
            "|__   _|",
            "   |_|  ",
        ],
        '5' => &[
            " ____  ",
            "| ___| ",
            "|___ \\ ",
            " ___) |",
            "|____/ ",
        ],
        '6' => &[
            "  __   ",
            " / /_  ",
            "| '_ \\ ",
            "| (_) |",
            " \\___/ ",
        ],
        '7' => &[
            " _____ ",
            "|___  |",
            "   / / ",
            "  / /  ",
            " /_/   ",
        ],
        '8' => &[
            "  ___  ",
            " ( _ ) ",
            " / _ \\ ",
            "| (_) |",
            " \\___/ ",
        ],
        '9' => &[
            "  ___  ",
            " / _ \\ ",
            "| (_) |",
            " \\__, |",
            "   /_/ ",
        ],
        ':' => &[
            "   ",
            " _ ",
            "(_)",
            " _ ",
            "(_)",
        ],
        'A' | 'a' => &[
            "    _    ",
            "   / \\   ",
            "  / _ \\  ",
            " / ___ \\ ",
            "/_/   \\_\\",
        ],
        'P' | 'p' => &[
            " ____  ",
            "|  _ \\ ",
            "| |_) |",
            "|  __/ ",
            "|_|    ",
        ],
        'M' | 'm' => &[
            " __  __ ",
            "|  \\/  |",
            "| |\\/| |",
            "| |  | |",
            "|_|  |_|",
        ],
        _ => &["  ", "  ", "  ", "  ", "  "],
    }
}

fn figlet_slant_glyph(ch: char) -> &'static [&'static str] {
    match ch {
        '0' => &[
            "   ____  ",
            "  / __ \\ ",
            " / / / / ",
            "/ /_/ /  ",
            "\\____/   ",
        ],
        '1' => &[
            "   ___",
            "  <  /",
            "  / / ",
            " / /  ",
            "/_/   ",
        ],
        '2' => &[
            "   ___   ",
            "  |__ \\  ",
            "  __/ /  ",
            " / __/   ",
            "/____/   ",
        ],
        '3' => &[
            "   _____ ",
            "  |__  / ",
            "   /_ <  ",
            " ___/ /  ",
            "/____/   ",
        ],
        '4' => &[
            "   __ __ ",
            "  / // / ",
            " / // /_ ",
            "/__  __/ ",
            "  /_/    ",
        ],
        '5' => &[
            "   ______",
            "  / ____/",
            " /___ \\  ",
            " ___/ /  ",
            "/____/   ",
        ],
        '6' => &[
            "   _____ ",
            "  / ___/ ",
            " / __ \\  ",
            "/ /_/ /  ",
            "\\____/   ",
        ],
        '7' => &[
            "  ______ ",
            " /__  /  ",
            "   / /   ",
            "  / /    ",
            " /_/     ",
        ],
        '8' => &[
            "   ____  ",
            "  ( __ ) ",
            " / __  | ",
            "/ /_/ /  ",
            "\\____/   ",
        ],
        '9' => &[
            "   ____  ",
            "  / __ \\ ",
            " / /_/ / ",
            " \\__, /  ",
            "/____/   ",
        ],
        ':' => &[
            "    ",
            "  _ ",
            " (_)",
            " _  ",
            "(_) ",
        ],
        _ => &["  ", "  ", "  ", "  ", "  "],
    }
}

fn ansi_shadow_glyph(ch: char) -> &'static [&'static str] {
    match ch {
        '0' => &[
            " ██████╗ ",
            "██╔═████╗",
            "██║██╔██║",
            "████╔╝██║",
            "╚██████╔╝",
            " ╚═════╝ ",
        ],
        '1' => &[
            " ██╗   ",
            "███║   ",
            "╚██║   ",
            " ██║   ",
            " ██║   ",
            " ╚═╝   ",
        ],
        '2' => &[
            "██████╗  ",
            "╚════██╗ ",
            " █████╔╝ ",
            "██╔═══╝  ",
            "███████╗ ",
            "╚══════╝ ",
        ],
        '3' => &[
            "██████╗  ",
            "╚════██╗ ",
            " █████╔╝ ",
            " ╚═══██╗ ",
            "██████╔╝ ",
            "╚═════╝  ",
        ],
        '4' => &[
            "██╗  ██╗ ",
            "██║  ██║ ",
            "███████║ ",
            "╚════██║ ",
            "     ██║ ",
            "     ╚═╝ ",
        ],
        '5' => &[
            "███████╗ ",
            "██╔════╝ ",
            "███████╗ ",
            "╚════██║ ",
            "███████║ ",
            "╚══════╝ ",
        ],
        '6' => &[
            " ██████╗ ",
            "██╔════╝ ",
            "███████╗ ",
            "██╔═══██╗",
            "╚██████╔╝",
            " ╚═════╝ ",
        ],
        '7' => &[
            "███████╗ ",
            "╚════██║ ",
            "    ██╔╝ ",
            "   ██╔╝  ",
            "   ██║   ",
            "   ╚═╝   ",
        ],
        '8' => &[
            " █████╗  ",
            "██╔══██╗ ",
            "╚█████╔╝ ",
            "██╔══██╗ ",
            "╚█████╔╝ ",
            " ╚════╝  ",
        ],
        '9' => &[
            " █████╗  ",
            "██╔══██╗ ",
            "╚██████║ ",
            " ╚═══██║ ",
            " █████╔╝ ",
            " ╚════╝  ",
        ],
        ':' => &[
            "    ",
            "██╗ ",
            "╚═╝ ",
            "██╗ ",
            "╚═╝ ",
            "    ",
        ],
        _ => &["  ", "  ", "  ", "  ", "  ", "  "],
    }
}
