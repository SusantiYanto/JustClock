use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
    Wrap,
};
use justclock_core::{
    CalendarStripLayer, ColorPalette, DisplayElements, FillStyle, Locale, Rgba, StrokeStyle,
    TextAlign, TextLayer, TimeSnapshot, day_short,
};
use tiny_skia::{
    FillRule, GradientStop, LineJoin, LinearGradient, Paint, Path as SkiaPath, PathBuilder, Pixmap,
    PixmapPaint, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use crate::blur::{premultiply, to_skia_color};
use crate::shapes::composite_with_effects;

/// Geometry-only cache key for pre-shaped Bezier glyph outlines.
/// Excludes fill/stroke/effects/opacity so animated `hue_cycle` frames hit 100% cache between ticks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TextLayoutKey {
    layer_id: String,
    text: String,
    font: String,
    weight: u16,
    italic: bool,
    size_bits: u32,
    tracking_bits: u32,
    width_bits: Option<u32>,
    align: u8,
    rotation_bits: u32,
    arc_radius_bits: u32,
    x_bits: u32,
    y_bits: u32,
    scale_bits: u32,
    target_w: u32,
    target_h: u32,
}

/// Cached pre-shaped vector glyphs ready for direct color/gradient fill without HarfBuzz re-shaping.
pub struct CachedTextLayout {
    glyph_paths: Vec<(Option<SkiaPath>, cosmic_text::CacheKey, Transform, f32, f32)>,
    bounds: Rect,
    font_size: f32,
    synthetic_bold: bool,
}

pub type TextLayoutCache = HashMap<TextLayoutKey, CachedTextLayout>;

/// Loads all `.ttf`, `.otf`, and `.ttc` files from a directory into `FontSystem`.
pub fn load_fonts_from_dir(font_system: &mut FontSystem, dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut loaded = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc"))
            && font_system.db_mut().load_font_file(&path).is_ok()
        {
            loaded += 1;
        }
    }
    loaded
}

/// Lists all unique font family names available (both system and custom drop-in fonts).
#[must_use]
pub fn list_font_families(font_system: &FontSystem) -> Vec<String> {
    let mut names = BTreeSet::new();
    for face in font_system.db().faces() {
        for (name, _) in &face.families {
            if !name.trim().is_empty() && !name.starts_with('@') {
                names.insert(name.clone());
            }
        }
    }
    names.into_iter().collect()
}

/// Converts a `cosmic-text` glyph outline into a pure analytic `tiny_skia::Path`.
fn build_glyph_path(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    cache_key: cosmic_text::CacheKey,
) -> Option<SkiaPath> {
    let commands = swash_cache.get_outline_commands(font_system, cache_key)?;
    if commands.is_empty() {
        return None;
    }
    let mut pb = PathBuilder::new();
    for cmd in commands {
        match *cmd {
            cosmic_text::Command::MoveTo(p) => pb.move_to(p.x, -p.y),
            cosmic_text::Command::LineTo(p) => pb.line_to(p.x, -p.y),
            cosmic_text::Command::QuadTo(c, p) => pb.quad_to(c.x, -c.y, p.x, -p.y),
            cosmic_text::Command::CurveTo(c1, c2, p) => {
                pb.cubic_to(c1.x, -c1.y, c2.x, -c2.y, p.x, -p.y);
            }
            cosmic_text::Command::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Builds a crisp anti-aliased `tiny_skia::Paint` for solid, gradient, or hue-cycled vector fills.
fn build_fill_paint(
    fill: &FillStyle,
    bounds: Rect,
    palette: &ColorPalette,
    eff_opacity: f32,
    elapsed_secs: f32,
) -> Option<Paint<'static>> {
    match fill {
        FillStyle::Hollow => None,
        FillStyle::Solid { color } => {
            let col = palette
                .resolve(color)
                .unwrap_or(Rgba::WHITE)
                .with_alpha_factor(eff_opacity);
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(to_skia_color(col));
            Some(paint)
        }
        FillStyle::HueCycle {
            speed,
            offset,
            saturation,
            lightness,
            colors,
            wave,
            spread,
            reverse,
            ..
        } => {
            if *wave {
                let stops_n = 9_usize;
                let mut stops = Vec::with_capacity(stops_n);
                for i in 0..stops_n {
                    let frac = i as f32 / (stops_n - 1) as f32;
                    let col = FillStyle::sample_hue_cycle(
                        elapsed_secs,
                        *speed,
                        *offset,
                        frac * (*spread),
                        *saturation,
                        *lightness,
                        *reverse,
                        colors,
                        palette,
                    )
                    .with_alpha_factor(eff_opacity);
                    stops.push(GradientStop::new(frac, to_skia_color(col)));
                }
                let cy = (bounds.top() + bounds.bottom()) * 0.5;
                let shader = LinearGradient::new(
                    Point::from_xy(bounds.left(), cy),
                    Point::from_xy(bounds.right().max(bounds.left() + 1.0), cy),
                    stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                )?;
                Some(Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                })
            } else {
                let col = FillStyle::sample_hue_cycle(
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
                .with_alpha_factor(eff_opacity);
                let mut paint = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                paint.set_color(to_skia_color(col));
                Some(paint)
            }
        }
        FillStyle::LinearGradient {
            start_color,
            end_color,
            angle_deg,
        } => {
            let c0 = palette
                .resolve(start_color)
                .unwrap_or(Rgba::WHITE)
                .with_alpha_factor(eff_opacity);
            let c1 = palette
                .resolve(end_color)
                .unwrap_or(Rgba::WHITE)
                .with_alpha_factor(eff_opacity);
            let rad = angle_deg.to_radians();
            let cx = (bounds.left() + bounds.right()) * 0.5;
            let cy = (bounds.top() + bounds.bottom()) * 0.5;
            let half_diag = ((bounds.width().powi(2) + bounds.height().powi(2)).sqrt()) * 0.5;
            let dx = rad.cos() * half_diag.max(1.0);
            let dy = rad.sin() * half_diag.max(1.0);
            let shader = LinearGradient::new(
                Point::from_xy(cx - dx, cy - dy),
                Point::from_xy(cx + dx, cy + dy),
                vec![
                    GradientStop::new(0.0, to_skia_color(c0)),
                    GradientStop::new(1.0, to_skia_color(c1)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )?;
            Some(Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            })
        }
        FillStyle::RadialGradient {
            inner_color,
            outer_color,
        } => {
            let c0 = palette
                .resolve(inner_color)
                .unwrap_or(Rgba::WHITE)
                .with_alpha_factor(eff_opacity);
            let c1 = palette
                .resolve(outer_color)
                .unwrap_or(Rgba::WHITE)
                .with_alpha_factor(eff_opacity);
            let cx = (bounds.left() + bounds.right()) * 0.5;
            let cy = (bounds.top() + bounds.bottom()) * 0.5;
            let radius = (bounds.width().max(bounds.height()) * 0.6).max(1.0);
            let shader = RadialGradient::new(
                Point::from_xy(cx, cy),
                Point::from_xy(cx, cy),
                radius,
                vec![
                    GradientStop::new(0.0, to_skia_color(c0)),
                    GradientStop::new(1.0, to_skia_color(c1)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )?;
            Some(Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            })
        }
    }
}

/// Renders a razor-sharp HD `TextLayer` using cached analytic Bezier vector glyph outlines.
#[allow(clippy::too_many_arguments)]
pub fn render_text_layer(
    target: &mut Pixmap,
    scratch: &mut Option<Pixmap>,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    font_style_cache: &mut HashMap<String, (bool, bool)>,
    layout_cache: &mut TextLayoutCache,
    layer: &TextLayer,
    resolved_text: &str,
    palette: &ColorPalette,
    scale: f32,
    elapsed_secs: f32,
) {
    if crate::vector_fonts::try_render_procedural_text(
        target,
        layer,
        resolved_text,
        palette,
        scale,
        elapsed_secs,
    ) {
        return;
    }

    let display_text = if layer.uppercase {
        resolved_text.to_uppercase()
    } else {
        resolved_text.to_owned()
    };

    let eff_opacity = layer.opacity.clamp(0.0, 1.0);
    if eff_opacity <= 0.005 || display_text.is_empty() {
        return;
    }

    let w = target.width();
    let h = target.height();

    let align_code = match layer.align {
        TextAlign::Left => 0,
        TextAlign::Center => 1,
        TextAlign::Right => 2,
    };
    let layout_key = TextLayoutKey {
        layer_id: layer.id.clone(),
        text: display_text.clone(),
        font: layer.font.clone(),
        weight: layer.weight,
        italic: layer.italic,
        size_bits: layer.size.to_bits(),
        tracking_bits: layer.letter_spacing.to_bits(),
        width_bits: layer.width.map(f32::to_bits),
        align: align_code,
        rotation_bits: layer.rotation_deg.to_bits(),
        arc_radius_bits: layer.arc_radius.to_bits(),
        x_bits: layer.x.to_bits(),
        y_bits: layer.y.to_bits(),
        scale_bits: scale.to_bits(),
        target_w: w,
        target_h: h,
    };

    if !layout_cache.contains_key(&layout_key) {
        if layout_cache.len() >= 96 {
            layout_cache.clear();
        }
        if let Some(built) = build_cached_text_layout(
            font_system,
            swash_cache,
            font_style_cache,
            layer,
            &display_text,
            scale,
            w,
            h,
        ) {
            layout_cache.insert(layout_key.clone(), built);
        } else {
            return;
        }
    }

    let Some(cached) = layout_cache.get(&layout_key) else {
        return;
    };
    let glyph_paths = &cached.glyph_paths;
    let bounds = cached.bounds;
    let font_size = cached.font_size;
    let synthetic_bold = cached.synthetic_bold;

    let has_stroke = layer.stroke.as_ref().is_some_and(|s| s.width > 0.05);
    let direct = layer.effects.is_empty() && (!has_stroke || eff_opacity >= 0.99);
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

    // 1. Render crisp analytic vector Fill (plus smooth vector emboldening if synthetic_bold).
    if let FillStyle::HueCycle {
        speed,
        offset,
        saturation,
        lightness,
        per_char: true,
        colors,
        wave: false,
        spread,
        reverse,
    } = &layer.fill
    {
        let bold_stroke = synthetic_bold.then(|| Stroke {
            width: (font_size * 0.032).clamp(0.7, 3.4),
            line_join: LineJoin::Round,
            ..Stroke::default()
        });
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };

        for (char_idx, (path_opt, cache_key, xform, gx, gy)) in glyph_paths.iter().enumerate() {
            let char_col = FillStyle::sample_hue_cycle(
                elapsed_secs,
                *speed,
                *offset,
                (char_idx as f32) * (*spread),
                *saturation,
                *lightness,
                *reverse,
                colors,
                palette,
            )
            .with_alpha_factor(eff_opacity);
            paint.set_color(to_skia_color(char_col));

            if let Some(path) = path_opt {
                layer_pix.fill_path(path, &paint, FillRule::Winding, *xform, None);
                if let Some(bs) = &bold_stroke {
                    layer_pix.stroke_path(path, &paint, bs, *xform, None);
                }
            } else if let Some(img) = swash_cache.get_image(font_system, *cache_key) {
                blit_swash_glyph(
                    layer_pix,
                    img,
                    gx.round() as i32 + img.placement.left,
                    gy.round() as i32 - img.placement.top,
                    char_col,
                );
            }
        }
    } else if let Some(fill_paint) =
        build_fill_paint(&layer.fill, bounds, palette, eff_opacity, elapsed_secs)
    {
        let bold_stroke = synthetic_bold.then(|| Stroke {
            width: (font_size * 0.032).clamp(0.7, 3.4),
            line_join: LineJoin::Round,
            ..Stroke::default()
        });

        let fallback_col = match &layer.fill {
            FillStyle::Solid { color } => palette
                .resolve(color)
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
            _ => Rgba::WHITE.with_alpha_factor(eff_opacity),
        };

        for (path_opt, cache_key, xform, gx, gy) in glyph_paths {
            if let Some(path) = path_opt {
                layer_pix.fill_path(path, &fill_paint, FillRule::Winding, *xform, None);
                if let Some(bs) = &bold_stroke {
                    layer_pix.stroke_path(path, &fill_paint, bs, *xform, None);
                }
            } else if let Some(img) = swash_cache.get_image(font_system, *cache_key) {
                blit_swash_glyph(
                    layer_pix,
                    img,
                    gx.round() as i32 + img.placement.left,
                    gy.round() as i32 - img.placement.top,
                    fallback_col,
                );
            }
        }
    }

    // 2. Render vector Stroke / Hollow Outline with exact matching per-glyph transform.
    if let Some(stroke_style) = &layer.stroke
        && stroke_style.width > 0.05
    {
        render_text_vector_stroke(
            layer_pix,
            font_system,
            swash_cache,
            glyph_paths,
            stroke_style,
            palette,
            scale,
            eff_opacity,
            matches!(layer.fill, FillStyle::Hollow),
        );
    }

    // 3. Composite optional Shadow/Glow + foreground onto target (skipped when drawn directly).
    if !direct && let Some(buf) = scratch.as_ref() {
        composite_with_effects(target, buf, &layer.effects, palette, scale);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_cached_text_layout(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    font_style_cache: &mut HashMap<String, (bool, bool)>,
    layer: &TextLayer,
    display_text: &str,
    scale: f32,
    w: u32,
    h: u32,
) -> Option<CachedTextLayout> {
    let mut font_size = (layer.size * scale).clamp(6.0, 512.0);
    let mut tracking = layer.letter_spacing * scale;
    let box_width = layer.width.map(|bw| bw * scale);
    let is_curved = layer.arc_radius.abs() > 1.0;

    let (font_has_italic, font_has_bold) = *font_style_cache
        .entry(layer.font.to_ascii_lowercase())
        .or_insert_with(|| {
            let mut has_it = false;
            let mut has_bd = false;
            for f in font_system.db().faces() {
                if f.families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&layer.font))
                {
                    if f.style != Style::Normal {
                        has_it = true;
                    }
                    if f.weight.0 >= 600 {
                        has_bd = true;
                    }
                    if has_it && has_bd {
                        break;
                    }
                }
            }
            (has_it, has_bd)
        });
    let has_native_italic = layer.italic && font_has_italic;
    let synthetic_italic = layer.italic && !has_native_italic;
    let has_native_bold = layer.weight >= 650 && font_has_bold;
    let synthetic_bold = layer.weight >= 650 && !has_native_bold;

    let attrs = Attrs::new()
        .family(Family::Name(&layer.font))
        .weight(Weight(layer.weight.clamp(100, 900)))
        .style(if has_native_italic {
            Style::Italic
        } else {
            Style::Normal
        });

    let shape_buffer = |fs: &mut FontSystem, fsize: f32| -> Buffer {
        let lh = (fsize * 1.16).max(fsize + 2.0);
        let mut buf = Buffer::new(fs, Metrics::new(fsize, lh));
        buf.set_wrap(fs, Wrap::None);
        buf.set_size(fs, None, None);
        buf.set_text(fs, display_text, attrs, Shaping::Advanced);
        buf.shape_until_scroll(fs, false);
        buf
    };

    let mut buffer = shape_buffer(font_system, font_size);
    let mut y_fit_offset = 0.0_f32;

    if !display_text.contains('\n') {
        let measured_w = buffer.layout_runs().next().map_or(0.0_f32, |run| {
            let extra = if run.glyphs.len() > 1 {
                tracking * (run.glyphs.len() - 1) as f32
            } else {
                0.0
            };
            run.line_w + extra
        });

        let max_allowed_w = if is_curved {
            let r = layer.arc_radius.abs().max(24.0) * scale;
            r * 2.44
        } else if let Some(bw) = box_width {
            bw.max(24.0 * scale)
        } else {
            ((w as f32) - (layer.x * scale).max(0.0) - 4.0 * scale).max(40.0 * scale)
        };

        if measured_w > max_allowed_w * 1.02 && measured_w > 1.0 {
            let fit_ratio = (max_allowed_w / measured_w).clamp(0.42, 1.0);
            let old_size = font_size;
            font_size = (font_size * fit_ratio).max(7.0 * scale);
            tracking *= fit_ratio;
            if !is_curved {
                y_fit_offset = (old_size - font_size) * 0.45;
            }
            buffer = shape_buffer(font_system, font_size);
        }
    }

    let origin_x = layer.x * scale;
    let origin_y = layer.y * scale + y_fit_offset;

    struct PlacedGlyph {
        cache_key: cosmic_text::CacheKey,
        x: f32,
        y: f32,
        w: f32,
    }

    let mut placed = Vec::with_capacity(display_text.len());
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for run in buffer.layout_runs() {
        let glyph_count = run.glyphs.len();
        let extra_track_w = if glyph_count > 1 {
            tracking * (glyph_count - 1) as f32
        } else {
            0.0
        };
        let total_line_w = run.line_w + extra_track_w;

        let align_offset_x = match (layer.align, box_width) {
            (TextAlign::Center, Some(bw)) => (bw - total_line_w) * 0.5,
            (TextAlign::Right, Some(bw)) => bw - total_line_w,
            _ => 0.0,
        };

        for (idx, glyph) in run.glyphs.iter().enumerate() {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let gx = origin_x + align_offset_x + physical.x as f32 + (idx as f32 * tracking);
            let gy = origin_y + run.line_y + physical.y as f32;

            min_x = min_x.min(gx);
            max_x = max_x.max(gx + glyph.w);
            min_y = min_y.min(gy - font_size);
            max_y = max_y.max(gy + font_size * 0.25);

            placed.push(PlacedGlyph {
                cache_key: physical.cache_key,
                x: gx,
                y: gy,
                w: glyph.w,
            });
        }
    }

    if placed.is_empty() {
        return None;
    }

    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;

    let mut glyph_paths: Vec<(Option<SkiaPath>, cosmic_text::CacheKey, Transform, f32, f32)> =
        Vec::with_capacity(placed.len());

    if is_curved {
        let r = layer.arc_radius.abs().max(24.0) * scale;
        let upward = layer.arc_radius > 0.0;
        let base_y = placed.first().map_or(cy, |g| g.y);
        let box_rot = if layer.rotation_deg.abs() > 0.01 {
            Transform::from_rotate_at(layer.rotation_deg, cx, base_y)
        } else {
            Transform::identity()
        };

        min_x = f32::INFINITY;
        max_x = f32::NEG_INFINITY;
        min_y = f32::INFINITY;
        max_y = f32::NEG_INFINITY;

        for pg in &placed {
            let mid_x = pg.x + pg.w * 0.5;
            let s = mid_x - cx;
            let theta = (s / r).clamp(-1.48, 1.48);
            let (px, py, tangent_deg) = if upward {
                (
                    cx + r * theta.sin(),
                    base_y + r * (1.0 - theta.cos()),
                    theta.to_degrees(),
                )
            } else {
                (
                    cx + r * theta.sin(),
                    base_y - r * (1.0 - theta.cos()),
                    -theta.to_degrees(),
                )
            };

            let mut xform = Transform::from_translate(-pg.w * 0.5, 0.0);
            if synthetic_italic {
                xform = xform.post_concat(Transform::from_row(1.0, 0.0, -0.20, 1.0, 0.0, 0.0));
            }
            xform = xform
                .post_concat(Transform::from_rotate(tangent_deg))
                .post_concat(Transform::from_translate(px, py))
                .post_concat(box_rot);

            let mut mapped_pt = Point::from_xy(px, py);
            box_rot.map_point(&mut mapped_pt);
            min_x = min_x.min(mapped_pt.x - font_size * 0.6);
            max_x = max_x.max(mapped_pt.x + font_size * 0.6);
            min_y = min_y.min(mapped_pt.y - font_size);
            max_y = max_y.max(mapped_pt.y + font_size * 0.5);

            let path = build_glyph_path(font_system, swash_cache, pg.cache_key);
            glyph_paths.push((path, pg.cache_key, xform, mapped_pt.x, mapped_pt.y));
        }
    } else {
        let mut post_xform = Transform::identity();
        if synthetic_italic {
            let shear = -0.20_f32;
            post_xform = post_xform.post_concat(Transform::from_row(
                1.0,
                0.0,
                shear,
                1.0,
                -shear * cy,
                0.0,
            ));
        }
        if layer.rotation_deg.abs() > 0.01 {
            post_xform =
                post_xform.post_concat(Transform::from_rotate_at(layer.rotation_deg, cx, cy));
        }
        for pg in &placed {
            let path = build_glyph_path(font_system, swash_cache, pg.cache_key);
            let xform = Transform::from_translate(pg.x, pg.y).post_concat(post_xform);
            glyph_paths.push((path, pg.cache_key, xform, pg.x, pg.y));
        }
    }

    let bounds = Rect::from_ltrb(
        min_x.max(0.0),
        min_y.max(0.0),
        max_x.max(min_x + 1.0),
        max_y.max(min_y + 1.0),
    )
    .or_else(|| Rect::from_xywh(0.0, 0.0, w as f32, h as f32))?;

    Some(CachedTextLayout {
        glyph_paths,
        bounds,
        font_size,
        synthetic_bold,
    })
}

#[allow(clippy::too_many_arguments)]
fn render_text_vector_stroke(
    layer_pix: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    glyph_paths: &[(Option<SkiaPath>, cosmic_text::CacheKey, Transform, f32, f32)],
    stroke_style: &StrokeStyle,
    palette: &ColorPalette,
    scale: f32,
    opacity: f32,
    fallback_bitmap_if_hollow: bool,
) {
    let col = palette
        .resolve(&stroke_style.color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(opacity);
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };

    let stroke = Stroke {
        width: (stroke_style.width * scale).max(0.75),
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    let passes: &[(f32, f32, f32)] = if stroke_style.double_echo_offset.abs() > 0.1 {
        let o = stroke_style.double_echo_offset * scale;
        &[(o, o, 0.45), (0.0, 0.0, 1.0)]
    } else {
        &[(0.0, 0.0, 1.0)]
    };

    for &(ox, oy, alpha_k) in passes {
        let pass_col = col.with_alpha_factor(alpha_k);
        paint.set_color(to_skia_color(pass_col));
        for (path_opt, cache_key, base_xform, gx, gy) in glyph_paths {
            if let Some(path) = path_opt {
                let xform = if ox != 0.0 || oy != 0.0 {
                    base_xform.post_concat(Transform::from_translate(ox, oy))
                } else {
                    *base_xform
                };
                layer_pix.stroke_path(path, &paint, &stroke, xform, None);
            } else if fallback_bitmap_if_hollow
                && let Some(img) = swash_cache.get_image(font_system, *cache_key)
            {
                blit_swash_glyph(
                    layer_pix,
                    img,
                    (gx + ox).round() as i32 + img.placement.left,
                    (gy + oy).round() as i32 - img.placement.top,
                    pass_col,
                );
            }
        }
    }
}

fn blit_swash_glyph(
    pixmap: &mut Pixmap,
    img: &cosmic_text::SwashImage,
    dst_x: i32,
    dst_y: i32,
    color: Rgba,
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let gw = img.placement.width as i32;
    let gh = img.placement.height as i32;
    if gw <= 0 || gh <= 0 {
        return;
    }

    let data = pixmap.data_mut();
    let premul = premultiply(color);
    let sr_base = f32::from(premul.red());
    let sg_base = f32::from(premul.green());
    let sb_base = f32::from(premul.blue());
    let sa_base = f32::from(premul.alpha());

    match img.content {
        SwashContent::Mask => {
            for y in 0..gh {
                let ty = dst_y + y;
                if ty < 0 || ty >= ph {
                    continue;
                }
                for x in 0..gw {
                    let tx = dst_x + x;
                    if tx < 0 || tx >= pw {
                        continue;
                    }
                    let cov = img.data[(y * gw + x) as usize];
                    if cov == 0 {
                        continue;
                    }
                    let c = f32::from(cov) / 255.0;
                    let sr = sr_base * c;
                    let sg = sg_base * c;
                    let sb = sb_base * c;
                    let sa = (sa_base * c) / 255.0;
                    let inv_sa = 1.0 - sa;

                    let idx = ((ty * pw + tx) * 4) as usize;
                    data[idx] = (sr + f32::from(data[idx]) * inv_sa).round().clamp(0.0, 255.0) as u8;
                    data[idx + 1] =
                        (sg + f32::from(data[idx + 1]) * inv_sa).round().clamp(0.0, 255.0) as u8;
                    data[idx + 2] =
                        (sb + f32::from(data[idx + 2]) * inv_sa).round().clamp(0.0, 255.0) as u8;
                    data[idx + 3] = (sa * 255.0 + f32::from(data[idx + 3]) * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
        SwashContent::Color => {
            let alpha_scale = f32::from(color.a) / 255.0;
            for y in 0..gh {
                let ty = dst_y + y;
                if ty < 0 || ty >= ph {
                    continue;
                }
                for x in 0..gw {
                    let tx = dst_x + x;
                    if tx < 0 || tx >= pw {
                        continue;
                    }
                    let src_idx = ((y * gw + x) * 4) as usize;
                    let a = f32::from(img.data[src_idx + 3]) / 255.0 * alpha_scale;
                    if a <= 0.001 {
                        continue;
                    }
                    let inv_a = 1.0 - a;
                    let idx = ((ty * pw + tx) * 4) as usize;
                    data[idx] = (f32::from(img.data[src_idx]) * a + f32::from(data[idx]) * inv_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    data[idx + 1] = (f32::from(img.data[src_idx + 1]) * a
                        + f32::from(data[idx + 1]) * inv_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    data[idx + 2] = (f32::from(img.data[src_idx + 2]) * a
                        + f32::from(data[idx + 2]) * inv_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    data[idx + 3] = (a * 255.0 + f32::from(data[idx + 3]) * inv_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
        SwashContent::SubpixelMask => {
            for y in 0..gh {
                let ty = dst_y + y;
                if ty < 0 || ty >= ph {
                    continue;
                }
                for x in 0..gw {
                    let tx = dst_x + x;
                    if tx < 0 || tx >= pw {
                        continue;
                    }
                    let sidx = ((y * gw + x) * 3) as usize;
                    let cov = ((u16::from(img.data[sidx])
                        + u16::from(img.data[sidx + 1])
                        + u16::from(img.data[sidx + 2]))
                        / 3) as u8;
                    if cov == 0 {
                        continue;
                    }
                    let c = f32::from(cov) / 255.0;
                    let sa = (sa_base * c) / 255.0;
                    let inv_sa = 1.0 - sa;
                    let idx = ((ty * pw + tx) * 4) as usize;
                    data[idx] =
                        (sr_base * c + f32::from(data[idx]) * inv_sa).round().clamp(0.0, 255.0) as u8;
                    data[idx + 1] = (sg_base * c + f32::from(data[idx + 1]) * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    data[idx + 2] = (sb_base * c + f32::from(data[idx + 2]) * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    data[idx + 3] = (sa * 255.0 + f32::from(data[idx + 3]) * inv_sa)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Utility to draw razor-sharp centered single-line vector text into a pixmap rectangle (used by FlipCard).
#[allow(clippy::too_many_arguments)]
pub fn render_centered_text_in_rect(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    text: &str,
    font: &str,
    weight: u16,
    font_size: f32,
    color: Rgba,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
) {
    let mut buffer = Buffer::new(
        font_system,
        Metrics::new(font_size.max(8.0), (font_size * 1.1).max(10.0)),
    );
    buffer.set_size(font_system, Some(rw.max(1.0)), Some(rh.max(1.0)));
    let attrs = Attrs::new()
        .family(Family::Name(font))
        .weight(Weight(weight.clamp(100, 900)));
    buffer.set_text(font_system, text, attrs, Shaping::Advanced);
    buffer.shape_until_scroll(font_system, false);

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));

    let Some(mut tmp) = Pixmap::new(target.width(), target.height()) else {
        return;
    };

    for run in buffer.layout_runs() {
        let start_x = rx + (rw - run.line_w) * 0.5;
        let baseline_y = ry + (rh + font_size * 0.72) * 0.5;
        for glyph in run.glyphs {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let gx = start_x + physical.x as f32;
            let gy = baseline_y + physical.y as f32;
            if let Some(path) = build_glyph_path(font_system, swash_cache, physical.cache_key) {
                tmp.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::from_translate(gx, gy),
                    None,
                );
            } else if let Some(img) = swash_cache.get_image(font_system, physical.cache_key) {
                blit_swash_glyph(
                    &mut tmp,
                    img,
                    gx.round() as i32 + img.placement.left,
                    gy.round() as i32 - img.placement.top,
                    color,
                );
            }
        }
    }

    target.draw_pixmap(0, 0, tmp.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Draws crisp analytic vector text optically centered at `(cx, cy)` with optional rotation in degrees.
#[allow(clippy::too_many_arguments)]
pub fn render_rotated_centered_text(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    text: &str,
    font: &str,
    weight: u16,
    font_size: f32,
    color: Rgba,
    cx: f32,
    cy: f32,
    angle_deg: f32,
) {
    if text.is_empty() || color.a == 0 {
        return;
    }
    let fsize = font_size.clamp(4.5, 220.0);
    let mut buffer = Buffer::new(font_system, Metrics::new(fsize, (fsize * 1.15).max(fsize + 1.0)));
    buffer.set_wrap(font_system, Wrap::None);
    buffer.set_size(font_system, None, None);
    let attrs = Attrs::new()
        .family(Family::Name(font))
        .weight(Weight(weight.clamp(100, 900)));
    buffer.set_text(font_system, text, attrs, Shaping::Advanced);
    buffer.shape_until_scroll(font_system, false);

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));

    let rot = if angle_deg.abs() > 0.01 {
        Transform::from_rotate_at(angle_deg, cx, cy)
    } else {
        Transform::identity()
    };

    if let Some(run) = buffer.layout_runs().next() {
        let start_x = cx - run.line_w * 0.5;
        let baseline_y = cy + fsize * 0.35;
        for glyph in run.glyphs {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let gx = start_x + physical.x as f32;
            let gy = baseline_y + physical.y as f32;
            if let Some(path) = build_glyph_path(font_system, swash_cache, physical.cache_key) {
                let xform = Transform::from_translate(gx, gy).post_concat(rot);
                target.fill_path(&path, &paint, FillRule::Winding, xform, None);
            } else if let Some(img) = swash_cache.get_image(font_system, physical.cache_key) {
                blit_swash_glyph(
                    target,
                    img,
                    gx.round() as i32 + img.placement.left,
                    gy.round() as i32 - img.placement.top,
                    color,
                );
            }
        }
    }
}

/// Measures the exact advance width of a single monospace cell at `(font, weight, font_size)`.
#[must_use]
pub fn measure_monospace_advance(
    font_system: &mut FontSystem,
    font: &str,
    weight: u16,
    font_size: f32,
) -> f32 {
    let fsize = font_size.clamp(4.5, 220.0);
    let mut buffer = Buffer::new(font_system, Metrics::new(fsize, (fsize * 1.15).max(fsize + 1.0)));
    buffer.set_wrap(font_system, Wrap::None);
    buffer.set_size(font_system, None, None);
    let attrs = Attrs::new()
        .family(Family::Name(font))
        .weight(Weight(weight.clamp(100, 900)));
    buffer.set_text(font_system, "0", attrs, Shaping::Advanced);
    buffer.shape_until_scroll(font_system, false);
    buffer
        .layout_runs()
        .next()
        .map_or(fsize * 0.6, |r| r.line_w.max(fsize * 0.45))
}

/// Renders a single monospace ASCII-art row anchored strictly at `(left_x, baseline_y)` so
/// leading and trailing whitespace preserve exact column alignment across every row.
#[allow(clippy::too_many_arguments)]
pub fn render_monospace_line_left(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    text: &str,
    font: &str,
    weight: u16,
    font_size: f32,
    color: Rgba,
    left_x: f32,
    baseline_y: f32,
) {
    if text.is_empty() || color.a == 0 {
        return;
    }
    let fsize = font_size.clamp(4.5, 220.0);
    let mut buffer = Buffer::new(font_system, Metrics::new(fsize, (fsize * 1.15).max(fsize + 1.0)));
    buffer.set_wrap(font_system, Wrap::None);
    buffer.set_size(font_system, None, None);
    let attrs = Attrs::new()
        .family(Family::Name(font))
        .weight(Weight(weight.clamp(100, 900)));
    buffer.set_text(font_system, text, attrs, Shaping::Advanced);
    buffer.shape_until_scroll(font_system, false);

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));

    if let Some(run) = buffer.layout_runs().next() {
        for glyph in run.glyphs {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let gx = left_x + physical.x as f32;
            let gy = baseline_y + physical.y as f32;
            if let Some(path) = build_glyph_path(font_system, swash_cache, physical.cache_key) {
                target.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::from_translate(gx, gy),
                    None,
                );
            } else if let Some(img) = swash_cache.get_image(font_system, physical.cache_key) {
                blit_swash_glyph(
                    target,
                    img,
                    gx.round() as i32 + img.placement.left,
                    gy.round() as i32 - img.placement.top,
                    color,
                );
            }
        }
    }
}

/// Renders a crisp full-month vertical calendar strip (`1 Fri` .. `31 Sun`) with enlarged active day.
#[allow(clippy::too_many_arguments)]
pub fn render_calendar_strip(
    target: &mut Pixmap,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    layer: &CalendarStripLayer,
    snap: &TimeSnapshot,
    locale: Locale,
    display: DisplayElements,
    palette: &ColorPalette,
    scale: f32,
) {
    let show_num = display.show_date;
    let show_wd = layer.show_weekday && display.show_day;
    let eff_opacity = layer.opacity.clamp(0.0, 1.0);
    if (!show_num && !show_wd) || eff_opacity <= 0.005 {
        return;
    }

    let days = snap.month_days();
    if days.is_empty() {
        return;
    }

    let Some(mut layer_pix) = Pixmap::new(target.width(), target.height()) else {
        return;
    };

    let active_day = snap.day.clamp(1, days.len() as u32);
    let x = layer.x * scale;
    let y = layer.y * scale;
    let w = (layer.w * scale).max(16.0);
    let h = (layer.h * scale).max(60.0);

    let item_fsize = (layer.item_size * scale).clamp(4.5, 96.0);
    let active_fsize = (layer.active_size * scale).clamp(item_fsize, 180.0);
    let active_slot_weight = ((active_fsize / item_fsize).clamp(1.2, 3.2)) * 0.98;
    let total_units = (days.len().saturating_sub(1)) as f32 + active_slot_weight;
    let normal_row_h = h / total_units.max(1.0);
    let active_row_h = normal_row_h * active_slot_weight;

    let item_col = palette
        .resolve(&layer.item_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(eff_opacity * layer.item_opacity.clamp(0.0, 1.0));
    let active_col = palette
        .resolve(&layer.active_color)
        .unwrap_or(Rgba::WHITE)
        .with_alpha_factor(eff_opacity * layer.active_opacity.clamp(0.0, 1.0));

    let mut item_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    item_paint.set_color(to_skia_color(item_col));

    let mut active_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    active_paint.set_color(to_skia_color(active_col));

    let mut cursor_y = y;
    for (day_num, weekday) in days {
        let is_active = day_num == active_day;
        let row_h = if is_active { active_row_h } else { normal_row_h };
        let base_fsize = if is_active { active_fsize } else { item_fsize };
        let weight = if is_active {
            layer.active_weight
        } else {
            layer.weight
        };
        let (paint, col) = if is_active {
            (&active_paint, active_col)
        } else {
            (&item_paint, item_col)
        };

        let label = match (show_num, show_wd) {
            (true, true) => format!("{day_num} {}", day_short(weekday, locale)),
            (true, false) => format!("{day_num}"),
            (false, true) => day_short(weekday, locale).to_owned(),
            (false, false) => String::new(),
        };

        let attrs = Attrs::new()
            .family(Family::Name(&layer.font))
            .weight(Weight(weight.clamp(100, 900)));

        let shape_row = |fs: &mut FontSystem, fsize: f32| -> Buffer {
            let lh = (fsize * 1.15).max(fsize + 1.0);
            let mut buf = Buffer::new(fs, Metrics::new(fsize, lh));
            buf.set_wrap(fs, Wrap::None);
            buf.set_size(fs, None, None);
            buf.set_text(fs, &label, attrs, Shaping::Advanced);
            buf.shape_until_scroll(fs, false);
            buf
        };

        let mut eff_fsize = base_fsize;
        let mut buffer = shape_row(font_system, eff_fsize);
        let measured_w = buffer.layout_runs().next().map_or(0.0, |r| r.line_w);
        if measured_w > w * 1.02 && measured_w > 1.0 {
            let ratio = (w / measured_w).clamp(0.5, 1.0);
            eff_fsize = (eff_fsize * ratio).max(4.5);
            buffer = shape_row(font_system, eff_fsize);
        }

        if let Some(run) = buffer.layout_runs().next() {
            let start_x = match layer.align {
                TextAlign::Left => x,
                TextAlign::Center => x + (w - run.line_w) * 0.5,
                TextAlign::Right => x + (w - run.line_w),
            };
            let baseline_y = cursor_y + (row_h + eff_fsize * 0.72) * 0.5;
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let gx = start_x + physical.x as f32;
                let gy = baseline_y + physical.y as f32;
                if let Some(path) = build_glyph_path(font_system, swash_cache, physical.cache_key) {
                    layer_pix.fill_path(
                        &path,
                        paint,
                        FillRule::Winding,
                        Transform::from_translate(gx, gy),
                        None,
                    );
                } else if let Some(img) = swash_cache.get_image(font_system, physical.cache_key) {
                    blit_swash_glyph(
                        &mut layer_pix,
                        img,
                        gx.round() as i32 + img.placement.left,
                        gy.round() as i32 - img.placement.top,
                        col,
                    );
                }
            }
        }

        cursor_y += row_h;
    }

    composite_with_effects(target, &layer_pix, &layer.effects, palette, scale);
}
