use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use cosmic_text::{FontSystem, SwashCache};
use justclock_core::{
    DisplayElements, FlipCardLayer, Layer, Locale, ProgressMetric, ShapeKind, ShapeLayer,
    TextAlign, TextLayer, Theme, TimeSnapshot, format_tokens, is_background_shape,
    resolve_display_template,
};
use tiny_skia::{Pixmap, Transform};

use crate::error::RenderError;
use crate::shapes::render_shape_layer;
use crate::text::{
    TextLayoutCache, list_font_families, load_fonts_from_dir, render_calendar_strip,
    render_text_layer,
};
use crate::widgets::{
    render_analog, render_barcode, render_dot_matrix, render_flip_card, render_progress,
};

/// Reusable 2D software renderer backed by `tiny-skia` + `cosmic-text`.
pub struct ClockRenderer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    surface: Option<Pixmap>,
    layer_scratch: Option<Pixmap>,
    font_style_cache: HashMap<String, (bool, bool)>,
    text_layout_cache: TextLayoutCache,
    started_at: Instant,
}

impl ClockRenderer {
    /// Creates a renderer loaded with Windows system fonts, all 24 embedded JustClock fonts,
    /// plus any extra user drop-in font directories.
    #[must_use]
    pub fn new(extra_font_dirs: &[&Path]) -> Self {
        let mut font_system = FontSystem::new();
        for &bytes in crate::bundled_fonts::BUNDLED_FONT_DATA {
            font_system.db_mut().load_font_data(bytes.to_vec());
        }
        for dir in extra_font_dirs {
            let count = load_fonts_from_dir(&mut font_system, dir);
            tracing::debug!(dir = %dir.display(), count, "loaded custom font files");
        }
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            surface: None,
            layer_scratch: None,
            font_style_cache: HashMap::new(),
            text_layout_cache: HashMap::new(),
            started_at: Instant::now(),
        }
    }

    pub fn reload_fonts(&mut self, extra_font_dirs: &[&Path]) {
        self.font_system = FontSystem::new();
        for &bytes in crate::bundled_fonts::BUNDLED_FONT_DATA {
            self.font_system.db_mut().load_font_data(bytes.to_vec());
        }
        for dir in extra_font_dirs {
            load_fonts_from_dir(&mut self.font_system, dir);
        }
        self.swash_cache = SwashCache::new();
        self.font_style_cache.clear();
        self.text_layout_cache.clear();
    }

    #[must_use]
    pub fn font_families(&self) -> Vec<String> {
        list_font_families(&self.font_system)
    }

    /// Renders a complete frame of `theme` at `(snap, locale)` into an internal reusable `Pixmap`.
    pub fn render_frame(
        &mut self,
        theme: &Theme,
        snap: &TimeSnapshot,
        locale: Locale,
        scale: f32,
        global_opacity: f32,
    ) -> Result<&Pixmap, RenderError> {
        let elapsed_secs = self.started_at.elapsed().as_secs_f32();
        self.render_frame_at(theme, snap, locale, scale, global_opacity, elapsed_secs)
    }

    /// Renders a complete frame of `theme` at an explicit `elapsed_secs` animation timestamp.
    pub fn render_frame_at(
        &mut self,
        theme: &Theme,
        snap: &TimeSnapshot,
        locale: Locale,
        scale: f32,
        global_opacity: f32,
        elapsed_secs: f32,
    ) -> Result<&Pixmap, RenderError> {
        let eff_scale = scale.clamp(0.35, 3.5);
        let width = ((theme.canvas.width as f32) * eff_scale).round().max(1.0) as u32;
        let height = ((theme.canvas.height as f32) * eff_scale).round().max(1.0) as u32;
        if width > 6144 || height > 6144 {
            return Err(RenderError::InvalidDimensions { width, height });
        }

        let needs_alloc = self
            .surface
            .as_ref()
            .is_none_or(|p| p.width() != width || p.height() != height);
        if needs_alloc {
            self.surface = Some(
                Pixmap::new(width, height).ok_or(RenderError::PixmapAlloc { width, height })?,
            );
        }

        let surface = self
            .surface
            .as_mut()
            .ok_or(RenderError::PixmapAlloc { width, height })?;
        surface.data_mut().fill(0);

        let display = theme.display;
        let has_any_time = display.show_hours || display.show_minutes || display.show_seconds;
        let has_any_meta = display.show_day || display.show_date;
        let has_dedicated_sec = theme.has_dedicated_seconds_layer();
        let needs_fallback_sec =
            display.show_seconds && !has_dedicated_sec && !theme.has_combined_hour_minute_layer();
        let mut fallback_sec_used = false;
        let canvas_w = theme.canvas.width as f32;
        let canvas_h = theme.canvas.height as f32;
        let flip_x = theme.canvas.flip_x;
        let flip_y = theme.canvas.flip_y;
        let flip_plan = FlipPlan::compute(
            theme,
            display,
            has_any_time,
            has_any_meta,
            canvas_w,
            canvas_h,
            flip_x,
            flip_y,
        );

        for layer in &theme.layers {
            if !layer.visible() {
                continue;
            }
            match layer {
                Layer::Shape(shape) => {
                    if !should_render_shape(shape, display, has_any_time, has_any_meta) {
                        continue;
                    }
                    let mut adjusted = reflow_shape_layer(
                        shape,
                        &theme.meta.id,
                        display,
                        has_any_meta,
                        canvas_h,
                    );
                    apply_flip_shape(&mut adjusted, flip_x, flip_y, canvas_w, canvas_h);
                    render_shape_layer(
                        surface,
                        &mut self.layer_scratch,
                        &adjusted,
                        &theme.palette,
                        eff_scale,
                    );
                }
                Layer::Text(text_layer) => {
                    let is_meta = text_layer.content.contains("{day_")
                        || text_layer.content.contains("{date}")
                        || text_layer.content.contains("{month_");
                    let append_sec = needs_fallback_sec
                        && is_meta
                        && text_layer.rotation_deg.abs() < 45.0
                        && !fallback_sec_used;
                    if append_sec {
                        fallback_sec_used = true;
                    }
                    let Some((resolved_tpl, font_mul)) = resolve_display_template(
                        &text_layer.content,
                        display,
                        has_dedicated_sec,
                        append_sec,
                    ) else {
                        continue;
                    };
                    let text = format_tokens(&resolved_tpl, snap, locale);
                    let mut adjusted = reflow_text_layer(
                        text_layer,
                        &theme.meta.id,
                        display,
                        has_any_time,
                        has_any_meta,
                        font_mul,
                        canvas_w,
                        canvas_h,
                    );
                    apply_flip_text(
                        &mut adjusted,
                        &flip_plan,
                        flip_x,
                        flip_y,
                        canvas_w,
                        canvas_h,
                    );
                    render_text_layer(
                        surface,
                        &mut self.layer_scratch,
                        &mut self.font_system,
                        &mut self.swash_cache,
                        &mut self.font_style_cache,
                        &mut self.text_layout_cache,
                        &adjusted,
                        &text,
                        &theme.palette,
                        eff_scale,
                        elapsed_secs,
                    );
                }
                Layer::FlipCard(flip) => {
                    let Some((resolved_tpl, _)) =
                        resolve_display_template(&flip.content, display, has_dedicated_sec, false)
                    else {
                        continue;
                    };
                    let text = format_tokens(&resolved_tpl, snap, locale);
                    let mut adjusted = reflow_flip_layer(
                        flip,
                        display,
                        has_any_meta,
                        canvas_w,
                        canvas_h,
                    );
                    if flip_x {
                        if let Some(dx) = flip_plan.horiz_group_dx(&adjusted.id) {
                            adjusted.x += dx;
                        } else {
                            adjusted.x = canvas_w - (adjusted.x + adjusted.w);
                        }
                    }
                    if flip_y {
                        if let Some(dy) = flip_plan.vert_group_dy(&adjusted.id) {
                            adjusted.y += dy;
                        } else {
                            adjusted.y = canvas_h - (adjusted.y + adjusted.h);
                        }
                    }
                    render_flip_card(
                        surface,
                        &mut self.font_system,
                        &mut self.swash_cache,
                        &adjusted,
                        &text,
                        &theme.palette,
                        eff_scale,
                    );
                }
                Layer::Analog(analog) => {
                    let mut adjusted = (**analog).clone();
                    if flip_x {
                        adjusted.cx = canvas_w - adjusted.cx;
                    }
                    if flip_y {
                        adjusted.cy = canvas_h - adjusted.cy;
                    }
                    render_analog(
                        surface,
                        &mut self.font_system,
                        &mut self.swash_cache,
                        &adjusted,
                        snap,
                        locale,
                        &theme.palette,
                        display,
                        eff_scale,
                    );
                }
                Layer::DotMatrix(dm) => {
                    let Some((resolved_tpl, _)) =
                        resolve_display_template(&dm.content, display, has_dedicated_sec, false)
                    else {
                        continue;
                    };
                    let text = format_tokens(&resolved_tpl, snap, locale);
                    let mut adjusted = (**dm).clone();
                    let char_cnt = text.chars().count().max(1) as f32;
                    let dm_w = (char_cnt * 6.0 - 1.0) * adjusted.dot_spacing;
                    let dm_h = 7.0 * adjusted.dot_spacing;
                    if flip_x {
                        adjusted.x = (canvas_w - (adjusted.x + dm_w)).max(0.0);
                    }
                    if flip_y {
                        adjusted.y = (canvas_h - (adjusted.y + dm_h)).max(0.0);
                    }
                    render_dot_matrix(
                        surface,
                        &mut self.font_system,
                        &mut self.swash_cache,
                        &adjusted,
                        &text,
                        &theme.palette,
                        eff_scale,
                    );
                }
                Layer::Progress(prog) => {
                    if prog.metric == ProgressMetric::Seconds && !display.show_seconds {
                        continue;
                    }
                    if prog.id == "chrono_day_arc" && !display.show_date {
                        continue;
                    }
                    let mut adjusted = (**prog).clone();
                    if flip_x {
                        adjusted.x = canvas_w - (adjusted.x + adjusted.w);
                    }
                    if flip_y {
                        adjusted.y = canvas_h - (adjusted.y + adjusted.h);
                    }
                    render_progress(surface, &adjusted, snap, &theme.palette, eff_scale);
                }
                Layer::CalendarStrip(cal) => {
                    let mut adjusted = (**cal).clone();
                    if flip_x {
                        adjusted.x = canvas_w - (adjusted.x + adjusted.w);
                        adjusted.align = match adjusted.align {
                            TextAlign::Left => TextAlign::Right,
                            TextAlign::Right => TextAlign::Left,
                            TextAlign::Center => TextAlign::Center,
                        };
                    }
                    if flip_y {
                        adjusted.y = canvas_h - (adjusted.y + adjusted.h);
                    }
                    render_calendar_strip(
                        surface,
                        &mut self.font_system,
                        &mut self.swash_cache,
                        &adjusted,
                        snap,
                        locale,
                        display,
                        &theme.palette,
                        eff_scale,
                    );
                }
                Layer::Barcode(bar) => {
                    let Some((resolved_tpl, _)) =
                        resolve_display_template(&bar.content, display, has_dedicated_sec, false)
                    else {
                        continue;
                    };
                    let text = format_tokens(&resolved_tpl, snap, locale);
                    let mut adjusted = (**bar).clone();
                    if flip_x {
                        adjusted.x = canvas_w - (adjusted.x + adjusted.w);
                    }
                    if flip_y {
                        adjusted.y = canvas_h - (adjusted.y + adjusted.h);
                    }
                    render_barcode(surface, &adjusted, &text, &theme.palette, eff_scale);
                }
            }
        }

        let op = global_opacity.clamp(0.05, 1.0);
        if op < 0.999 {
            for px in surface.data_mut().as_chunks_mut::<4>().0.iter_mut() {
                px[0] = (f32::from(px[0]) * op).round() as u8;
                px[1] = (f32::from(px[1]) * op).round() as u8;
                px[2] = (f32::from(px[2]) * op).round() as u8;
                px[3] = (f32::from(px[3]) * op).round() as u8;
            }
        }

        Ok(surface)
    }

    /// Draws an understated move-mode outline when the desktop clock is unlocked for dragging.
    pub fn draw_move_mode_frame(surface: &mut Pixmap) {
        let w = surface.width() as f32;
        let h = surface.height() as f32;
        if w < 24.0 || h < 24.0 {
            return;
        }
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..tiny_skia::Paint::default()
        };
        paint.set_color(tiny_skia::Color::from_rgba8(244, 244, 246, 220));
        let mut pb = tiny_skia::PathBuilder::new();
        let m = 2.0_f32;
        let arm = 18.0_f32.min(w * 0.2).min(h * 0.2);
        pb.move_to(m, m + arm);
        pb.line_to(m, m);
        pb.line_to(m + arm, m);
        pb.move_to(w - m - arm, m);
        pb.line_to(w - m, m);
        pb.line_to(w - m, m + arm);
        pb.move_to(w - m, h - m - arm);
        pb.line_to(w - m, h - m);
        pb.line_to(w - m - arm, h - m);
        pb.move_to(m + arm, h - m);
        pb.line_to(m, h - m);
        pb.line_to(m, h - m - arm);

        if let Some(path) = pb.finish() {
            let stroke = tiny_skia::Stroke {
                width: 2.0,
                ..tiny_skia::Stroke::default()
            };
            surface.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    /// Renders a scaled preview thumbnail of a theme for the Settings Gallery.
    pub fn render_thumbnail(
        &mut self,
        theme: &Theme,
        snap: &TimeSnapshot,
        locale: Locale,
        max_w: u32,
        max_h: u32,
    ) -> Result<Pixmap, RenderError> {
        let sx = max_w as f32 / theme.canvas.width.max(1) as f32;
        let sy = max_h as f32 / theme.canvas.height.max(1) as f32;
        let scale = sx.min(sy).clamp(0.35, 3.0);
        let frame = self.render_frame(theme, snap, locale, scale, 1.0)?;
        Ok(frame.clone())
    }
}

/// Prevents orphaned dividers, calendar pills, and status dots from floating when their
/// companion time or date elements are hidden.
fn should_render_shape(
    shape: &ShapeLayer,
    display: DisplayElements,
    has_any_time: bool,
    has_any_meta: bool,
) -> bool {
    if is_background_shape(shape) {
        return true;
    }

    // Calendar-only pill or header status markers.
    match shape.id.as_str() {
        "syne_pill" | "mono_dot" | "hanko_seal" | "tokyo_tag" | "vf_dot" => return has_any_meta,
        "red_led" => return has_any_meta || display.show_seconds,
        "sig_colon_top" | "sig_colon_bot" | "edge_rule" => {
            return display.show_hours && display.show_minutes;
        }
        "rib_left_rule" => return has_any_time && display.show_day,
        "rib_right_rule" => return has_any_time && display.show_date,
        "rail_spine" | "vf_tl_h" | "vf_tl_v" | "vf_tr_h" | "vf_tr_v" | "vf_bl_h" | "vf_bl_v"
        | "vf_br_h" | "vf_br_v" | "sa_dome" | "sa_orb"
        | "hc_top_arc" | "hc_bot_arc" | "hc_dot_l" | "hc_dot_r" | "lo_dome" | "lo_inner_ring"
        | "lo_orb" | "ca_dome" | "ca_inner_ring" | "ca_orb" | "vc_ring" | "ap_arc_white" | "ap_arc_blue" | "ap_dot_r"
        | "ap_dot_g" | "ap_dot_b" | "ef_top" | "ef_tl" | "ef_tr" | "ef_bl" | "ef_br"
        | "ef_bot" | "vk_line_tl" | "vk_line_br" => {
            return has_any_time || has_any_meta;
        }
        "td_tile_1" | "td_tile_2" | "td_tile_3" | "rb_bar_day" => return display.show_day,
        "rb_bar_date" => return display.show_date,
        "rb_bar_time" => return has_any_time,
        "fc_tile_tl" => return display.show_day || display.show_date,
        "fc_tile_mid" => return has_any_time,
        "fc_tile_br" => return display.show_date,
        "so_bar" => return has_any_meta,
        id if id.starts_with("fc_gl_") || id.starts_with("dbl_") => {
            return has_any_time || has_any_meta;
        }
        "pd_stem" => return has_any_time || display.show_date,
        "pd_circle" => return display.show_date,
        "tokyo_rule" => return has_any_time && (has_any_meta || display.show_seconds),
        _ => {}
    }

    // Dividers / accent rules separating time and calendar only make sense when both sides exist.
    let is_divider = shape.kind == ShapeKind::DividerLine
        || shape.w <= 6.0
        || shape.h <= 6.0
        || matches!(
            shape.id.as_str(),
            "elegance_rule"
                | "serif_rule"
                | "garamond_rule"
                | "outline_accent"
                | "split_bar"
                | "pill_div"
                | "sig_top_rule"
                | "dock_div"
                | "hz_rule"
        );
    if is_divider {
        return has_any_time && has_any_meta;
    }

    has_any_time || has_any_meta
}

fn reflow_shape_layer(
    shape: &ShapeLayer,
    theme_id: &str,
    display: DisplayElements,
    has_any_meta: bool,
    canvas_h: f32,
) -> ShapeLayer {
    let mut out = shape.clone();
    if theme_id == "sculptural_poster"
        && matches!(out.id.as_str(), "sig_colon_top" | "sig_colon_bot")
        && !has_any_meta
        && !display.show_seconds
    {
        let center_y = canvas_h * 0.5;
        out.y = if out.id == "sig_colon_top" {
            center_y - 23.0
        } else {
            center_y + 15.0
        };
    }
    out
}

/// Dynamically reflows and recenters text layers when companion elements (day/date/seconds/etc.)
/// are toggled off, preventing awkward off-center gaps or wrapped `HH:MM:SS` text.
#[allow(clippy::too_many_arguments)]
fn reflow_text_layer(
    layer: &TextLayer,
    theme_id: &str,
    display: DisplayElements,
    has_any_time: bool,
    has_any_meta: bool,
    font_mul: f32,
    canvas_w: f32,
    canvas_h: f32,
) -> TextLayer {
    let mut out = layer.clone();

    // 1. Scale inline HH:MM:SS cleanly and keep it vertically centered on its original slot.
    if (font_mul - 1.0).abs() > 0.01 && out.size >= 60.0 {
        let box_w = out.width.unwrap_or(canvas_w);
        let eff_mul = if box_w < 440.0 { 0.66 } else { font_mul };
        let old_size = out.size;
        let new_size = (old_size * eff_mul).round();
        out.y += (old_size - new_size) * 0.5;
        out.size = new_size;
    }

    // 2. Preset-specific clean layout reflow when parts are hidden.
    match (theme_id, out.id.as_str()) {
        // JustClock Signature (Outfit Dual-Weight): clean horizontal & vertical centering.
        ("justclock_signature", "sig_meta") => {
            if !has_any_time {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            }
        }
        ("justclock_signature", "sig_hour" | "sig_minute") => {
            if display.show_hours ^ display.show_minutes {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
            } else if !display.show_seconds {
                out.x += 14.0;
            }
            if !has_any_meta {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
            }
        }
        ("justclock_signature", "sig_sec") => {
            if !display.show_hours && !display.show_minutes {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
                out.size = 76.0;
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            } else if !has_any_meta {
                out.y = 48.0;
            }
        }

        // Editorial Glass: clean centering when day/date/time are toggled.
        ("editorial_glass", "eg_time") if !has_any_meta => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
        }
        ("editorial_glass", "eg_date") if !display.show_day => {
            out.y = if has_any_time { 164.0 } else { 98.0 };
        }
        ("editorial_glass", "eg_day") if !has_any_time => {
            out.y = if display.show_date { 72.0 } else { 86.0 };
        }

        // Sculptural Poster (Solid x Hollow): clean reflow when day/date/hours/minutes/seconds toggle.
        ("sculptural_poster", "sig_day") => {
            if !display.show_date {
                out.x = 34.0;
                out.width = Some((canvas_w - 68.0).max(120.0));
                out.align = TextAlign::Center;
            }
            if !has_any_time {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            }
        }
        ("sculptural_poster", "sig_date") => {
            if !display.show_day {
                out.x = 34.0;
                out.width = Some((canvas_w - 68.0).max(120.0));
                out.align = TextAlign::Center;
            }
            if !has_any_time {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            }
        }
        ("sculptural_poster", "sig_hour" | "sig_minute") => {
            if display.show_hours ^ display.show_minutes {
                out.x = 26.0;
                out.width = Some((canvas_w - 52.0).max(120.0));
                out.align = TextAlign::Center;
            }
            if !has_any_meta && !display.show_seconds {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
            }
        }
        ("sculptural_poster", "sig_sec_num") if !display.show_hours && !display.show_minutes => {
            out.x = 34.0;
            out.width = Some((canvas_w - 68.0).max(120.0));
            out.align = TextAlign::Center;
            out.y = if has_any_meta { 118.0 } else { 104.0 };
        }

        // Nordic Split: center time if calendar hidden; vertically center single calendar line.
        ("nordic_split", "split_time") if !has_any_meta => {
            out.x = 20.0;
            out.width = Some((canvas_w - 40.0).max(100.0));
            out.align = TextAlign::Center;
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
        }
        ("nordic_split", "split_day") => {
            if !has_any_time {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !display.show_date {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
            }
        }
        ("nordic_split", "split_date") => {
            if !has_any_time {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !display.show_day {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
            }
        }

        // Frosted Pill: recenter time or single calendar line inside pill.
        ("frosted_pill", "pill_time") if !has_any_meta => {
            if display.show_seconds {
                out.x = 40.0;
                out.width = Some(260.0);
                out.align = TextAlign::Center;
            } else {
                out.x = 24.0;
                out.width = Some((canvas_w - 48.0).max(100.0));
                out.align = TextAlign::Center;
            }
        }
        ("frosted_pill", "pill_day") if !display.show_date => {
            out.y = 40.0;
        }
        ("frosted_pill", "pill_date") if !display.show_day => {
            out.y = 41.0;
        }

        // Duotone Weight: center single numeral when only hour OR only minute is enabled.
        ("duotone_stack", "duo_hour" | "duo_minute") => {
            if display.show_hours ^ display.show_minutes {
                out.x = 20.0;
                out.width = Some((canvas_w - 40.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !has_any_meta && !display.show_seconds {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
            }
        }

        // StandBy Sculptural: recenter single stacked numeral.
        ("standby_giant", "standby_hour" | "standby_minute")
            if display.show_hours ^ display.show_minutes =>
        {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
        }

        // Rams Minimal Capsule: center horizontally when seconds ring is off.
        ("dieter_minimal", "capsule_time") => {
            if !display.show_seconds {
                out.x = 24.0;
                out.width = Some((canvas_w - 48.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !has_any_meta {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(14.0);
            }
        }
        ("dieter_minimal", "capsule_date") => {
            if !display.show_seconds {
                out.x = 24.0;
                out.width = Some((canvas_w - 48.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !has_any_time {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(14.0);
            }
        }

        // Mono Telemetry: recenter time cleanly when seconds or header are off.
        ("mono_telemetry", "mono_time") => {
            if !display.show_seconds {
                out.x = 24.0;
                out.width = Some((canvas_w - 48.0).max(100.0));
                out.align = TextAlign::Center;
            }
            if !has_any_meta && !display.show_seconds {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(18.0);
            }
        }
        ("mono_telemetry", "mono_sec") if !display.show_hours && !display.show_minutes => {
            out.x = 24.0;
            out.width = Some((canvas_w - 48.0).max(100.0));
            out.align = TextAlign::Center;
            out.size = 56.0;
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(18.0);
        }

        // Kyoto Paper & Ink / Phosphor Pixel: recenter time vertically if header hidden.
        ("kyoto_print", "kyoto_time") if !has_any_meta => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(14.0);
        }
        ("arcade_pixel", "pixel_time") if !has_any_meta && !display.show_seconds => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(14.0);
        }

        // Mond Minimal: balanced vertical rhythm when day or date is hidden.
        ("mond_classic", "mond_date") if !display.show_day => {
            out.y = if has_any_time { 56.0 } else { 94.0 };
        }
        ("mond_classic", "mond_day") if !display.show_date => {
            out.y = if has_any_time { 44.0 } else { 70.0 };
        }
        ("mond_classic", "mond_time") => {
            if !has_any_meta {
                out.size = (out.size * 1.9).min(68.0);
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            } else if !display.show_day {
                out.y = 94.0;
            } else if !display.show_date {
                out.y = 122.0;
            }
        }

        // Atelier Monolith: shift smoothly when day or date is hidden.
        ("monolith_atelier", "atelier_time") => {
            if !has_any_meta {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(10.0);
            } else if !display.show_day {
                out.y = (out.y - 16.0).max(12.0);
            } else if !display.show_date {
                out.y += 14.0;
            }
        }

        // Split Horizon: center single footer item or vertically center time when calendar hidden.
        ("split_horizon", "hz_time") if !has_any_meta => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(8.0);
        }
        ("split_horizon", "hz_day") => {
            if !display.show_date {
                out.x = 56.0;
                out.width = Some((canvas_w - 112.0).max(120.0));
                out.align = TextAlign::Center;
            }
            if !has_any_time {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            }
        }
        ("split_horizon", "hz_date") => {
            if !display.show_day {
                out.x = 56.0;
                out.width = Some((canvas_w - 112.0).max(120.0));
                out.align = TextAlign::Center;
            }
            if !has_any_time {
                out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
            }
        }

        // Dock Bar: center time or metadata when companion side is hidden.
        ("dock_capsule", "dock_time") if !has_any_meta => {
            out.x = 20.0;
            out.width = Some((canvas_w - 40.0).max(100.0));
            out.align = TextAlign::Center;
        }
        ("dock_capsule", "dock_meta") if !has_any_time => {
            out.x = 20.0;
            out.width = Some((canvas_w - 40.0).max(100.0));
            out.align = TextAlign::Center;
        }

        // Telemetry Strip: center single remaining block when time or meta hidden.
        ("ticker_strip", "strip_time") if !has_any_meta => {
            out.x = 20.0;
            out.width = Some((canvas_w - 40.0).max(100.0));
            out.align = TextAlign::Center;
        }
        ("ticker_strip", "strip_meta") if !has_any_time => {
            out.x = 20.0;
            out.width = Some((canvas_w - 40.0).max(100.0));
            out.align = TextAlign::Center;
        }

        // Zen Ring: vertically center time inside the ring when day & date are hidden.
        ("zen_ring", "zen_time") if !has_any_meta => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
        }

        // Centered single-column stacked presets: center time vertically when Day & Date are hidden.
        (
            "elegance_light" | "nordic_outline" | "vogue_serif" | "garamond_atelier"
            | "syne_kinetic" | "serif_whisper",
            "elegance_time" | "outline_time" | "serif_time" | "garamond_time" | "syne_time"
            | "sw_time",
        ) if !has_any_meta => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(10.0);
        }

        // When ALL time is hidden and only calendar remains, center the calendar vertically.
        (
            "elegance_light" | "nordic_outline" | "vogue_serif" | "garamond_atelier"
            | "syne_kinetic" | "monolith_atelier" | "braun_flip" | "serif_whisper",
            "elegance_date" | "outline_date" | "serif_date" | "garamond_date" | "syne_date"
            | "atelier_date" | "atelier_day" | "flip_date" | "sw_meta",
        ) if !has_any_time => {
            out.y = ((canvas_h - out.size * 1.16) * 0.5).max(12.0);
        }

        _ => {}
    }

    out
}

fn reflow_flip_layer(
    layer: &FlipCardLayer,
    display: DisplayElements,
    has_any_meta: bool,
    canvas_w: f32,
    canvas_h: f32,
) -> FlipCardLayer {
    let mut out = layer.clone();
    if display.show_hours ^ display.show_minutes {
        out.x = ((canvas_w - out.w) * 0.5).max(8.0);
    }
    if !has_any_meta && !display.show_seconds {
        out.y = ((canvas_h - out.h) * 0.5).max(8.0);
    }
    out
}

/// Preserves natural reading order for paired Hour+Minute and stacked Day+Date blocks during flips
/// so `21:14` never flips into `14:21` and `21 / 14` never flips into `14 / 21`.
#[derive(Default)]
struct FlipPlan {
    /// `(layer_id, group_dx)` for horizontal pairs preserved left-to-right under `flip_x`.
    horiz_shifts: Vec<(String, f32)>,
    /// `(layer_id, group_dy)` for vertical pairs preserved top-to-bottom under `flip_y`.
    vert_shifts: Vec<(String, f32)>,
}

impl FlipPlan {
    #[allow(clippy::too_many_arguments)]
    fn compute(
        theme: &Theme,
        display: DisplayElements,
        has_any_time: bool,
        has_any_meta: bool,
        canvas_w: f32,
        canvas_h: f32,
        flip_x: bool,
        flip_y: bool,
    ) -> Self {
        let mut plan = Self::default();
        if !flip_x && !flip_y {
            return plan;
        }

        // Collect (id, x, y, w, h) for separate hour, minute, day, and date layers after reflow.
        let mut hour_box: Option<(String, f32, f32, f32, f32)> = None;
        let mut min_box: Option<(String, f32, f32, f32, f32)> = None;
        let mut day_box: Option<(String, f32, f32, f32, f32)> = None;
        let mut date_box: Option<(String, f32, f32, f32, f32)> = None;

        for layer in &theme.layers {
            if !layer.visible() {
                continue;
            }
            match layer {
                Layer::Text(t) => {
                    let adj = reflow_text_layer(
                        t,
                        &theme.meta.id,
                        display,
                        has_any_time,
                        has_any_meta,
                        1.0,
                        canvas_w,
                        canvas_h,
                    );
                    let w = adj.width.unwrap_or_else(|| (canvas_w - adj.x).max(40.0));
                    let h = adj.size * 1.18;
                    let has_h = adj.content.contains("{hour_24}") || adj.content.contains("{hour_12}");
                    let has_m = adj.content.contains("{minute}");
                    let has_day = adj.content.contains("{day_");
                    let has_date = adj.content.contains("{date}") || adj.content.contains("{month_");
                    if has_h && !has_m {
                        hour_box = Some((adj.id, adj.x, adj.y, w, h));
                    } else if has_m && !has_h {
                        min_box = Some((adj.id, adj.x, adj.y, w, h));
                    } else if has_day && !has_date && !has_h && !has_m {
                        day_box = Some((adj.id, adj.x, adj.y, w, h));
                    } else if has_date && !has_day && !has_h && !has_m {
                        date_box = Some((adj.id, adj.x, adj.y, w, h));
                    }
                }
                Layer::FlipCard(f) => {
                    let adj = reflow_flip_layer(f, display, has_any_meta, canvas_w, canvas_h);
                    let has_h = adj.content.contains("{hour_24}") || adj.content.contains("{hour_12}");
                    let has_m = adj.content.contains("{minute}");
                    if has_h && !has_m {
                        hour_box = Some((adj.id, adj.x, adj.y, adj.w, adj.h));
                    } else if has_m && !has_h {
                        min_box = Some((adj.id, adj.x, adj.y, adj.w, adj.h));
                    }
                }
                _ => {}
            }
        }

        // Preserve Hour -> Minute reading order (never flip 21:14 -> 14:21 or 21/14 -> 14/21).
        if let (Some((hid, hx, hy, hw, hh)), Some((mid, mx, my, mw, mh))) = (hour_box, min_box) {
            let hcx = hx + hw * 0.5;
            let hcy = hy + hh * 0.5;
            let mcx = mx + mw * 0.5;
            let mcy = my + mh * 0.5;
            if (mcx - hcx).abs() >= (mcy - hcy).abs() {
                if flip_x {
                    let g_min_x = hx.min(mx);
                    let g_max_x = (hx + hw).max(mx + mw);
                    let g_w = g_max_x - g_min_x;
                    let dx = (canvas_w - (g_min_x + g_w)) - g_min_x;
                    plan.horiz_shifts.push((hid, dx));
                    plan.horiz_shifts.push((mid, dx));
                }
            } else if flip_y {
                let g_min_y = hy.min(my);
                let g_max_y = (hy + hh).max(my + mh);
                let g_h = g_max_y - g_min_y;
                let dy = (canvas_h - (g_min_y + g_h)) - g_min_y;
                plan.vert_shifts.push((hid, dy));
                plan.vert_shifts.push((mid, dy));
            }
        }

        // Preserve closely stacked Day above Date blocks under flip_y (e.g. Nordic Split, Vertical Edge).
        if flip_y
            && let (Some((did, dx, dy, dw, dh)), Some((dtid, dtx, dty, dtw, dth))) =
                (day_box, date_box)
        {
            let same_col = ((dx + dw * 0.5) - (dtx + dtw * 0.5)).abs() < 60.0;
            let close_v = (dty - dy).abs() < 72.0;
            if same_col && close_v {
                let g_min_y = dy.min(dty);
                let g_max_y = (dy + dh).max(dty + dth);
                let g_h = g_max_y - g_min_y;
                let shift_y = (canvas_h - (g_min_y + g_h)) - g_min_y;
                plan.vert_shifts.push((did, shift_y));
                plan.vert_shifts.push((dtid, shift_y));
            }
        }

        plan
    }

    fn horiz_group_dx(&self, id: &str) -> Option<f32> {
        self.horiz_shifts
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| *v)
    }

    fn vert_group_dy(&self, id: &str) -> Option<f32> {
        self.vert_shifts
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| *v)
    }
}

/// Mirrors a shape's layout & orientation across the canvas cleanly without distorting strokes.
fn apply_flip_shape(
    shape: &mut ShapeLayer,
    flip_x: bool,
    flip_y: bool,
    canvas_w: f32,
    canvas_h: f32,
) {
    if flip_x {
        shape.x = canvas_w - (shape.x + shape.w);
        if shape.kind == ShapeKind::OpenArc {
            shape.rotation_deg = (-(shape.rotation_deg + shape.radius)).rem_euclid(360.0);
        } else if shape.rotation_deg.abs() > 0.01 {
            shape.rotation_deg = -shape.rotation_deg;
        }
    }
    if flip_y {
        shape.y = canvas_h - (shape.y + shape.h);
        if shape.kind == ShapeKind::OpenArc {
            shape.rotation_deg = (180.0 - (shape.rotation_deg + shape.radius)).rem_euclid(360.0);
        } else if shape.kind == ShapeKind::SemiCircle || shape.rotation_deg.abs() > 0.01 {
            shape.rotation_deg = (180.0 - shape.rotation_deg).rem_euclid(360.0);
        }
    }
}

/// Mirrors text layout, alignment, and arc curvature across the canvas while keeping ALL text
/// 100% upright, readable left-to-right, and in natural Hour->Minute / Day->Date order.
fn apply_flip_text(
    text: &mut TextLayer,
    plan: &FlipPlan,
    flip_x: bool,
    flip_y: bool,
    canvas_w: f32,
    canvas_h: f32,
) {
    // Corner Block: preserve exact Swiss interlocking alignment across all 4 corners while
    // keeping vertical month reading top-to-bottom (+90 deg) and HH:MM stacked cleanly above SS.
    if text.id.starts_with("cbtr_") {
        if flip_x {
            let box_w = text.width.unwrap_or_else(|| (canvas_w - text.x).max(40.0));
            text.x = canvas_w - (text.x + box_w);
            text.align = match text.align {
                TextAlign::Left => TextAlign::Right,
                TextAlign::Right => TextAlign::Left,
                TextAlign::Center => TextAlign::Center,
            };
        }
        if flip_y {
            text.y = match text.id.as_str() {
                "cbtr_time" => 296.0,
                "cbtr_sec" => 318.0,
                "cbtr_day" => 302.0,
                "cbtr_date" => 112.0,
                "cbtr_month" => 142.0,
                _ => (canvas_h - (text.y + text.size * 1.18))
                    .clamp(0.0, (canvas_h - text.size).max(0.0)),
            };
        }
        return;
    }

    let is_vertical_rot = text.rotation_deg.abs() >= 60.0;

    if flip_x {
        if let Some(dx) = plan.horiz_group_dx(&text.id) {
            text.x += dx;
        } else {
            let box_w = text.width.unwrap_or_else(|| (canvas_w - text.x).max(40.0));
            text.x = canvas_w - (text.x + box_w);
            text.align = match text.align {
                TextAlign::Left => TextAlign::Right,
                TextAlign::Right => TextAlign::Left,
                TextAlign::Center => TextAlign::Center,
            };
            if text.rotation_deg.abs() > 0.01 {
                text.rotation_deg = -text.rotation_deg;
            }
        }
    }
    if flip_y {
        if let Some(dy) = plan.vert_group_dy(&text.id) {
            text.y = (text.y + dy).clamp(0.0, (canvas_h - text.size).max(0.0));
        } else {
            let est_h = text.size * 1.18;
            text.y = (canvas_h - (text.y + est_h)).clamp(0.0, (canvas_h - text.size).max(0.0));
        }
        // Vertical side-orbit text (rot = +/-90 deg) hugs a vertically-symmetric side dome:
        // do NOT invert its rotation or arc_radius under flip_y, or it would read upside-down.
        if !is_vertical_rot {
            if text.arc_radius.abs() > 1.0 {
                text.arc_radius = -text.arc_radius;
            }
            if text.rotation_deg.abs() > 0.01 {
                text.rotation_deg = -text.rotation_deg;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use justclock_core::builtin_presets;

    #[test]
    fn renders_all_builtin_presets_with_non_empty_pixels() {
        let fonts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("fonts");
        let mut renderer = ClockRenderer::new(&[fonts_dir.as_path()]);
        let snap = TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0);

        for preset in builtin_presets() {
            let res = renderer.render_frame(&preset, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {} failed to render", preset.meta.id);
            if let Ok(pix) = res {
                let non_empty = pix.data().iter().skip(3).step_by(4).any(|&a| a > 0);
                assert!(non_empty, "preset {} rendered completely empty", preset.meta.id);
            }
        }
    }

    #[test]
    fn hides_orphaned_dividers_and_pills_when_all_elements_disabled() {
        let fonts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("fonts");
        let mut renderer = ClockRenderer::new(&[fonts_dir.as_path()]);
        let snap = TimeSnapshot::from_parts(2026, 12, 16, 2, 23, 2, 2, 0);

        for id in [
            "justclock_signature",
            "editorial_glass",
            "sculptural_poster",
            "solar_arch",
            "halo_crest",
            "left_orbit",
            "corner_arc_tl",
            "edge_vertical",
            "sidebar_monolith",
            "tokyo_tower",
            "corner_whisper",
            "corner_frame",
            "top_ribbon",
            "ticker_strip",
            "zen_ring",
            "split_horizon",
            "serif_whisper",
            "elegance_light",
            "vogue_serif",
            "garamond_atelier",
            "nordic_outline",
            "nordic_split",
            "syne_kinetic",
        ] {
            let Some(mut theme) = builtin_presets().into_iter().find(|p| p.meta.id == id) else {
                panic!("missing preset {id}");
            };
            theme.display = DisplayElements {
                show_hours: false,
                show_minutes: false,
                show_seconds: false,
                show_day: false,
                show_date: false,
            };
            let pix = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(pix.is_ok());
            if let Ok(p) = pix {
                let any_visible = p.data().iter().skip(3).step_by(4).any(|&a| a > 0);
                assert!(
                    !any_visible,
                    "preset {id} left orphaned divider/decoration pixels when all elements hidden"
                );
            }
        }
    }

    #[test]
    fn flip_x_and_flip_y_render_cleanly_for_curved_and_edge_presets() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2026, 12, 17, 3, 21, 14, 38, 0);
        for id in ["solar_arch", "left_orbit", "corner_arc_tl", "halo_crest"] {
            let Some(base) = builtin_presets().into_iter().find(|p| p.meta.id == id) else {
                panic!("missing preset {id}");
            };
            for (fx, fy) in [(true, false), (false, true), (true, true)] {
                let mut theme = base.clone();
                theme.canvas.flip_x = fx;
                theme.canvas.flip_y = fy;
                let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
                assert!(res.is_ok(), "flipped preset {id} ({fx},{fy}) failed");
                if let Ok(pix) = res {
                    assert!(
                        pix.data().iter().skip(3).step_by(4).any(|&a| a > 0),
                        "flipped preset {id} ({fx},{fy}) rendered empty"
                    );
                }
            }
        }
        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_CA4_PREVIEW") {
            let Some(base) = builtin_presets()
                .into_iter()
                .find(|p| p.meta.id == "corner_arc_tl")
            else {
                panic!("missing corner_arc_tl");
            };
            let snap_ca = TimeSnapshot::from_parts(2026, 12, 20, 6, 3, 51, 24, 0);
            let pad = 20_u32;
            let cell = 288_u32;
            if let Some(mut sheet) = Pixmap::new(cell * 2 + pad * 3, cell * 2 + pad * 3) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 18, 24, 255));
                for (i, (fx, fy)) in [(false, false), (true, false), (false, true), (true, true)]
                    .into_iter()
                    .enumerate()
                {
                    let mut t = base.clone();
                    t.canvas.flip_x = fx;
                    t.canvas.flip_y = fy;
                    if let Ok(pix) = renderer.render_frame(&t, &snap_ca, Locale::En, 1.0, 1.0) {
                        let col = (i % 2) as u32;
                        let row = (i / 2) as u32;
                        let cx = (pad + col * (cell + pad)) as i32;
                        let cy = (pad + row * (cell + pad)) as i32;
                        if let Some(rect) = tiny_skia::Rect::from_xywh(
                            cx as f32,
                            cy as f32,
                            cell as f32,
                            cell as f32,
                        ) {
                            let mut bp = tiny_skia::Paint::default();
                            bp.set_color(tiny_skia::Color::from_rgba8(12, 74, 102, 255));
                            sheet.fill_rect(rect, &bp, Transform::identity(), None);
                        }
                        sheet.draw_pixmap(
                            cx,
                            cy,
                            pix.as_ref(),
                            &tiny_skia::PixmapPaint::default(),
                            Transform::identity(),
                            None,
                        );
                    }
                }
                let _ = sheet.save_png(out_path);
            }
        }
        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_SO2_PREVIEW") {
            let Some(base) = builtin_presets()
                .into_iter()
                .find(|p| p.meta.id == "left_orbit")
            else {
                panic!("missing left_orbit");
            };
            let snap_so = TimeSnapshot::from_parts(2026, 12, 20, 6, 4, 7, 24, 0);
            let pad = 20_u32;
            let cw = 248_u32;
            let ch = 360_u32;
            if let Some(mut sheet) = Pixmap::new(cw * 2 + pad * 3, ch + pad * 2) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 18, 24, 255));
                for (i, fx) in [false, true].into_iter().enumerate() {
                    let mut t = base.clone();
                    t.canvas.flip_x = fx;
                    if let Ok(pix) = renderer.render_frame(&t, &snap_so, Locale::En, 1.0, 1.0) {
                        let cx = (pad + (i as u32) * (cw + pad)) as i32;
                        let cy = pad as i32;
                        if let Some(rect) = tiny_skia::Rect::from_xywh(
                            cx as f32,
                            cy as f32,
                            cw as f32,
                            ch as f32,
                        ) {
                            let mut bp = tiny_skia::Paint::default();
                            bp.set_color(tiny_skia::Color::from_rgba8(14, 58, 84, 255));
                            sheet.fill_rect(rect, &bp, Transform::identity(), None);
                        }
                        sheet.draw_pixmap(
                            cx,
                            cy,
                            pix.as_ref(),
                            &tiny_skia::PixmapPaint::default(),
                            Transform::identity(),
                            None,
                        );
                    }
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn flip_preserves_hour_minute_reading_order_and_auto_fits_wide_fonts() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2026, 12, 17, 3, 21, 14, 38, 0);
        let presets = builtin_presets();

        // 1. Horizontal Hour+Minute presets keep Hour left of Minute under flip_x.
        for id in ["justclock_signature", "sculptural_poster"] {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id) else {
                panic!("missing preset {id}");
            };
            let plan = FlipPlan::compute(
                theme,
                theme.display,
                true,
                true,
                theme.canvas.width as f32,
                theme.canvas.height as f32,
                true,
                false,
            );
            let mut hx = 0.0_f32;
            let mut mx = 0.0_f32;
            for layer in &theme.layers {
                if let Layer::Text(t) = layer {
                    let mut adj = (**t).clone();
                    apply_flip_text(
                        &mut adj,
                        &plan,
                        true,
                        false,
                        theme.canvas.width as f32,
                        theme.canvas.height as f32,
                    );
                    if adj.content.contains("{hour_24}") {
                        hx = adj.x;
                    } else if adj.content.contains("{minute}") {
                        mx = adj.x;
                    }
                }
            }
            assert!(hx < mx, "preset {id} swapped Hour ({hx}) and Minute ({mx}) under flip_x");
        }

        // 2. Vertical Hour+Minute presets keep Hour above Minute & keep vertical curved text upright under flip_y.
        for id in ["left_orbit", "edge_vertical"] {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id) else {
                panic!("missing preset {id}");
            };
            let plan = FlipPlan::compute(
                theme,
                theme.display,
                true,
                true,
                theme.canvas.width as f32,
                theme.canvas.height as f32,
                false,
                true,
            );
            let mut hy: Option<f32> = None;
            let mut my: Option<f32> = None;
            for layer in &theme.layers {
                if let Layer::Text(t) = layer {
                    let mut adj = (**t).clone();
                    let orig_rot = adj.rotation_deg;
                    let orig_arc = adj.arc_radius;
                    apply_flip_text(
                        &mut adj,
                        &plan,
                        false,
                        true,
                        theme.canvas.width as f32,
                        theme.canvas.height as f32,
                    );
                    if adj.content.contains("{hour_24}") && !adj.content.contains("{minute}") {
                        hy = Some(adj.y);
                    } else if adj.content.contains("{minute}") && !adj.content.contains("{hour_24}")
                    {
                        my = Some(adj.y);
                    }
                    if orig_rot.abs() >= 60.0 {
                        assert!((adj.rotation_deg - orig_rot).abs() < 0.01);
                        assert!((adj.arc_radius - orig_arc).abs() < 0.01);
                    }
                }
            }
            if let (Some(h_y), Some(m_y)) = (hy, my) {
                assert!(h_y < m_y, "preset {id} swapped Hour ({h_y}) and Minute ({m_y}) under flip_y");
            }
        }

        // 3. Wide font + Bold + Seconds renders cleanly without vanishing or clipping.
        let Some(mut wide_theme) = presets.iter().find(|p| p.meta.id == "sidebar_monolith").cloned()
        else {
            panic!("missing sidebar_monolith");
        };
        wide_theme.set_primary_font("Silkscreen");
        wide_theme.set_primary_text_bold(true);
        wide_theme.set_show_seconds(true);
        let res = renderer.render_frame(&wide_theme, &snap, Locale::Id, 1.0, 1.0);
        assert!(res.is_ok());
        if let Ok(pix) = res {
            assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
        }
    }

    #[test]
    fn renders_vertical_calendar_in_en_id_and_flipped_layouts() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2023, 12, 15, 4, 12, 0, 0, 0);
        let Some(base) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "vertical_calendar")
        else {
            panic!("missing vertical_calendar preset");
        };

        for locale in [Locale::En, Locale::Id] {
            let res = renderer.render_frame(&base, &snap, locale, 1.0, 1.0);
            assert!(res.is_ok(), "vertical_calendar failed for {locale:?}");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                if locale == Locale::En
                    && let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_PREVIEW")
                    && let Some(mut bg) = Pixmap::new(pix.width(), pix.height())
                {
                    bg.fill(tiny_skia::Color::from_rgba8(10, 46, 54, 255));
                    bg.draw_pixmap(
                        0,
                        0,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    let _ = bg.save_png(out_path);
                }
            }
        }

        for (fx, fy) in [(true, false), (false, true), (true, true)] {
            let mut flipped = base.clone();
            flipped.canvas.flip_x = fx;
            flipped.canvas.flip_y = fy;
            let res = renderer.render_frame(&flipped, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok());
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
            }
        }

        let mut hidden = base;
        hidden.display = DisplayElements {
            show_hours: false,
            show_minutes: false,
            show_seconds: false,
            show_day: false,
            show_date: false,
        };
        let res = renderer.render_frame(&hidden, &snap, Locale::En, 1.0, 1.0);
        assert!(res.is_ok());
        if let Ok(pix) = res {
            assert!(!pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
        }
    }

    #[test]
    fn renders_orbit_rim_barcode_minimal_and_vintage_circle_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2026, 9, 14, 4, 10, 46, 8, 0);
        let presets = builtin_presets();

        let mut rendered: Vec<(String, Pixmap)> = Vec::new();
        for id in ["orbit_rim", "barcode_minimal", "vintage_circle"] {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((id.to_owned(), pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_NEW_PRESETS_PREVIEW") {
            let pad = 24_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(22, 30, 34, 255));
                let mut cx = pad as i32;
                for (id, pix) in &rendered {
                    let bg_col = match id.as_str() {
                        "orbit_rim" => tiny_skia::Color::from_rgba8(14, 16, 20, 255),
                        "barcode_minimal" => tiny_skia::Color::from_rgba8(214, 142, 152, 255),
                        _ => tiny_skia::Color::from_rgba8(82, 106, 96, 255),
                    };
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_orbital_hud_precision_dial_and_roman_skeleton_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        // 13:07:52 -> day_minutes = 787, seconds = 52 (matches reference Precision Dial!).
        let snap = TimeSnapshot::from_parts(2026, 9, 14, 0, 13, 7, 52, 0);
        let presets = builtin_presets();

        let mut rendered: Vec<(String, Pixmap)> = Vec::new();
        for id in ["orbital_hud", "precision_dial", "roman_skeleton"] {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((id.to_owned(), pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_ANALOG3_PREVIEW") {
            let pad = 24_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(300)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(20, 22, 26, 255));
                let mut cx = pad as i32;
                for (id, pix) in &rendered {
                    let bg_col = match id.as_str() {
                        "orbital_hud" => tiny_skia::Color::from_rgba8(98, 74, 70, 255),
                        "precision_dial" => tiny_skia::Color::from_rgba8(116, 88, 78, 255),
                        _ => tiny_skia::Color::from_rgba8(74, 42, 18, 255),
                    };
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_arc_pulse_tile_calendar_and_pin_drop_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "arc_pulse",
                TimeSnapshot::from_parts(2024, 9, 9, 0, 19, 5, 0, 0),
                tiny_skia::Color::from_rgba8(32, 33, 37, 255),
            ),
            (
                "tile_calendar",
                TimeSnapshot::from_parts(2025, 10, 23, 3, 20, 3, 0, 0),
                tiny_skia::Color::from_rgba8(54, 68, 56, 255),
            ),
            (
                "pin_drop",
                TimeSnapshot::from_parts(2022, 6, 29, 2, 20, 52, 0, 0),
                tiny_skia::Color::from_rgba8(96, 86, 232, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_DIGITAL3_PREVIEW") {
            let pad = 24_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(18, 20, 24, 255));
                let mut cx = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_ascii_matrix_following_live_digits() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2026, 12, 20, 6, 4, 40, 24, 0);
        let Some(theme) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "ascii_matrix")
        else {
            panic!("missing ascii_matrix preset");
        };
        let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
        assert!(res.is_ok());
        if let Ok(pix) = res {
            assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
            if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_ASCII_PREVIEW")
                && let Some(mut bg) = Pixmap::new(pix.width(), pix.height())
            {
                bg.fill(tiny_skia::Color::from_rgba8(6, 8, 9, 255));
                bg.draw_pixmap(
                    0,
                    0,
                    pix.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let _ = bg.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_airy_hairline_feather_thin_and_anurati_mond_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "airy_hairline",
                TimeSnapshot::from_parts(2024, 1, 12, 4, 3, 51, 4, 0),
                tiny_skia::Color::from_rgba8(136, 152, 166, 255),
            ),
            (
                "feather_thin",
                TimeSnapshot::from_parts(2024, 12, 1, 6, 7, 56, 0, 0),
                tiny_skia::Color::from_rgba8(44, 46, 54, 255),
            ),
            (
                "anurati_mond",
                TimeSnapshot::from_parts(2018, 9, 3, 0, 20, 54, 0, 0),
                tiny_skia::Color::from_rgba8(22, 24, 26, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_TYPO3_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered
                .iter()
                .map(|(_, p)| p.width())
                .max()
                .unwrap_or(400)
                + pad * 2;
            let total_h: u32 = rendered.iter().map(|(_, p)| p.height() + pad).sum::<u32>() + pad;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                let mut cy = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        pad as f32,
                        cy as f32,
                        (total_w - pad * 2) as f32,
                        pix.height() as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cx = ((total_w - pix.width()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cy += (pix.height() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_step_cascade_editorial_word_and_pipe_date_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "step_cascade",
                TimeSnapshot::from_parts(2015, 6, 24, 2, 10, 15, 0, 0),
                tiny_skia::Color::from_rgba8(28, 30, 36, 255),
            ),
            (
                "editorial_word",
                TimeSnapshot::from_parts(2018, 10, 29, 0, 23, 59, 0, 0),
                tiny_skia::Color::from_rgba8(32, 16, 24, 255),
            ),
            (
                "pipe_date",
                TimeSnapshot::from_parts(2020, 4, 9, 3, 12, 0, 0, 0),
                tiny_skia::Color::from_rgba8(74, 80, 86, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_ED3_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered
                .iter()
                .map(|(_, p)| p.width())
                .max()
                .unwrap_or(400)
                + pad * 2;
            let total_h: u32 = rendered.iter().map(|(_, p)| p.height() + pad).sum::<u32>() + pad;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 16, 20, 255));
                let mut cy = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        pad as f32,
                        cy as f32,
                        (total_w - pad * 2) as f32,
                        pix.height() as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cx = ((total_w - pix.width()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cy += (pix.height() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_pixel_stack_ember_accent_and_day_hero_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "pixel_stack",
                TimeSnapshot::from_parts(2020, 12, 7, 0, 19, 23, 0, 0),
                tiny_skia::Color::from_rgba8(98, 46, 52, 255),
            ),
            (
                "ember_accent",
                TimeSnapshot::from_parts(2020, 3, 7, 5, 20, 13, 0, 0),
                tiny_skia::Color::from_rgba8(32, 38, 52, 255),
            ),
            (
                "day_hero",
                TimeSnapshot::from_parts(2024, 4, 14, 6, 20, 18, 34, 0),
                tiny_skia::Color::from_rgba8(24, 52, 54, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_MIN3_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 16, 20, 255));
                let mut cx = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_bold_baseline_and_ghost_numeral_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "bold_baseline",
                TimeSnapshot::from_parts(2016, 2, 26, 4, 3, 16, 59, 0),
                tiny_skia::Color::from_rgba8(28, 30, 36, 255),
            ),
            (
                "ghost_numeral",
                TimeSnapshot::from_parts(2018, 10, 30, 1, 19, 40, 0, 0),
                tiny_skia::Color::from_rgba8(116, 120, 124, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_BG2_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 16, 20, 255));
                let mut cx = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_editorial_frame_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2022, 11, 4, 4, 18, 45, 0, 0);
        let Some(theme) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "editorial_frame")
        else {
            panic!("missing editorial_frame preset");
        };
        let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
        assert!(res.is_ok());
        if let Ok(pix) = res {
            assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
            if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_EF_PREVIEW")
                && let Some(mut bg) = Pixmap::new(pix.width(), pix.height())
            {
                bg.fill(tiny_skia::Color::from_rgba8(135, 142, 154, 255));
                bg.draw_pixmap(
                    0,
                    0,
                    pix.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let _ = bg.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_vertical_kinetic_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2024, 10, 6, 6, 20, 50, 0, 0);
        let Some(theme) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "vertical_kinetic")
        else {
            panic!("missing vertical_kinetic preset");
        };
        let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
        assert!(res.is_ok());
        if let Ok(pix) = res {
            assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
            if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_VK_PREVIEW")
                && let Some(mut bg) = Pixmap::new(pix.width(), pix.height())
            {
                bg.fill(tiny_skia::Color::from_rgba8(42, 102, 134, 255));
                bg.draw_pixmap(
                    0,
                    0,
                    pix.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let _ = bg.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_silk_hairline_and_duo_hairline_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "silk_hairline",
                TimeSnapshot::from_parts(2018, 12, 27, 3, 12, 24, 0, 0),
                tiny_skia::Color::from_rgba8(68, 48, 72, 255),
            ),
            (
                "duo_hairline",
                TimeSnapshot::from_parts(2018, 8, 31, 4, 9, 4, 0, 0),
                tiny_skia::Color::from_rgba8(110, 78, 78, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_HL2_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered
                .iter()
                .map(|(_, p)| p.width())
                .max()
                .unwrap_or(400)
                + pad * 2;
            let total_h: u32 = rendered.iter().map(|(_, p)| p.height() + pad).sum::<u32>() + pad;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                let mut cy = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        pad as f32,
                        cy as f32,
                        (total_w - pad * 2) as f32,
                        pix.height() as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cx = ((total_w - pix.width()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cy += (pix.height() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_amber_editorial_and_ink_blossom_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "amber_editorial",
                TimeSnapshot::from_parts(2024, 8, 22, 2, 12, 49, 0, 0),
                tiny_skia::Color::from_rgba8(146, 148, 124, 255),
            ),
            (
                "ink_blossom",
                TimeSnapshot::from_parts(2024, 5, 5, 5, 10, 5, 0, 0),
                tiny_skia::Color::from_rgba8(242, 234, 228, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_AI2_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                let mut cx = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_ribbon_bars_vertical_and_magenta_hairline_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "ribbon_bars",
                TimeSnapshot::from_parts(2018, 5, 7, 0, 13, 4, 47, 0),
                tiny_skia::Color::from_rgba8(226, 208, 194, 255),
            ),
            (
                "vertical_duo_hairline",
                TimeSnapshot::from_parts(2018, 6, 25, 0, 13, 19, 0, 0),
                tiny_skia::Color::from_rgba8(74, 118, 138, 255),
            ),
            (
                "magenta_hairline",
                TimeSnapshot::from_parts(2018, 6, 25, 0, 13, 22, 0, 0),
                tiny_skia::Color::from_rgba8(74, 118, 138, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_RVM3_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered.iter().map(|(_, p)| p.width() + pad).sum::<u32>() + pad;
            let total_h: u32 = rendered
                .iter()
                .map(|(_, p)| p.height())
                .max()
                .unwrap_or(200)
                + pad * 2;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                let mut cx = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        pad as f32,
                        pix.width() as f32,
                        (total_h - pad * 2) as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cy = ((total_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cx += (pix.width() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_four_corner_block_variants_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let Some(base) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "corner_block_tr")
        else {
            panic!("missing corner_block_tr");
        };
        let cases = [
            (
                (false, false),
                TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0),
                tiny_skia::Color::from_rgba8(64, 76, 88, 255),
            ),
            (
                (true, false),
                TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0),
                tiny_skia::Color::from_rgba8(64, 76, 88, 255),
            ),
            (
                (false, true),
                TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0),
                tiny_skia::Color::from_rgba8(54, 68, 82, 255),
            ),
            (
                (true, true),
                TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0),
                tiny_skia::Color::from_rgba8(54, 68, 82, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for ((fx, fy), snap, bg_col) in cases {
            let mut theme = base.clone();
            theme.canvas.flip_x = fx;
            theme.canvas.flip_y = fy;
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "corner_block ({fx},{fy}) failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_CB4_PREVIEW") {
            let pad = 20_u32;
            let cell_w = rendered.iter().map(|(_, p)| p.width()).max().unwrap_or(360);
            let cell_h = rendered.iter().map(|(_, p)| p.height()).max().unwrap_or(364);
            let total_w = cell_w * 2 + pad * 3;
            let total_h = cell_h * 2 + pad * 3;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                for (i, (bg_col, pix)) in rendered.iter().enumerate() {
                    let col = (i % 2) as u32;
                    let row = (i / 2) as u32;
                    let cx = (pad + col * (cell_w + pad)) as i32;
                    let cy = (pad + row * (cell_h + pad)) as i32;
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        cy as f32,
                        cell_w as f32,
                        cell_h as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_three_ascii_art_clock_presets_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let snap = TimeSnapshot::from_parts(2026, 12, 20, 6, 3, 25, 42, 0);
        let cases = [
            ("ascii_figlet", tiny_skia::Color::from_rgba8(10, 14, 12, 255)),
            ("ascii_slant", tiny_skia::Color::from_rgba8(12, 18, 26, 255)),
            ("ascii_ansi", tiny_skia::Color::from_rgba8(18, 16, 26, 255)),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_ASCII3_PREVIEW") {
            let pad = 20_u32;
            let total_w: u32 = rendered
                .iter()
                .map(|(_, p)| p.width())
                .max()
                .unwrap_or(580)
                + pad * 2;
            let total_h: u32 = rendered.iter().map(|(_, p)| p.height() + pad).sum::<u32>() + pad;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(8, 10, 14, 255));
                let mut cy = pad as i32;
                for (bg_col, pix) in &rendered {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        pad as f32,
                        cy as f32,
                        (total_w - pad * 2) as f32,
                        pix.height() as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let cx = ((total_w - pix.width()) / 2) as i32;
                    sheet.draw_pixmap(
                        cx,
                        cy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                    cy += (pix.height() + pad) as i32;
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_frosted_diagonal_and_sunset_overlap_cleanly() {
        let mut renderer = ClockRenderer::new(&[]);
        let presets = builtin_presets();
        let cases = [
            (
                "frosted_cascade",
                TimeSnapshot::from_parts(2026, 12, 20, 6, 12, 22, 0, 0),
                tiny_skia::Color::from_rgba8(102, 82, 122, 255),
            ),
            (
                "diagonal_blade",
                TimeSnapshot::from_parts(2018, 7, 26, 3, 10, 52, 42, 0),
                tiny_skia::Color::from_rgba8(152, 66, 134, 255),
            ),
            (
                "sunset_overlap",
                TimeSnapshot::from_parts(2018, 6, 15, 4, 13, 23, 0, 0),
                tiny_skia::Color::from_rgba8(54, 34, 72, 255),
            ),
        ];

        let mut rendered: Vec<(tiny_skia::Color, Pixmap)> = Vec::new();
        for (id, snap, bg_col) in cases {
            let Some(theme) = presets.iter().find(|p| p.meta.id == id).cloned() else {
                panic!("missing preset {id}");
            };
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok(), "preset {id} failed to render");
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push((bg_col, pix.clone()));
            }
        }

        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_FDS4_PREVIEW") {
            let pad = 20_u32;
            let cell_w = rendered.iter().map(|(_, p)| p.width()).max().unwrap_or(500);
            let cell_h = rendered.iter().map(|(_, p)| p.height()).max().unwrap_or(382);
            let total_w = cell_w * 2 + pad * 3;
            let total_h = cell_h * 2 + pad * 3;
            if let Some(mut sheet) = Pixmap::new(total_w, total_h) {
                sheet.fill(tiny_skia::Color::from_rgba8(16, 18, 22, 255));
                for (i, (bg_col, pix)) in rendered.iter().enumerate() {
                    let col = (i % 2) as u32;
                    let row = (i / 2) as u32;
                    let cx = (pad + col * (cell_w + pad)) as i32;
                    let cy = (pad + row * (cell_h + pad)) as i32;
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        cx as f32,
                        cy as f32,
                        cell_w as f32,
                        cell_h as f32,
                    ) {
                        let mut bp = tiny_skia::Paint::default();
                        bp.set_color(*bg_col);
                        sheet.fill_rect(rect, &bp, Transform::identity(), None);
                    }
                    let ox = cx + ((cell_w - pix.width()) / 2) as i32;
                    let oy = cy + ((cell_h - pix.height()) / 2) as i32;
                    sheet.draw_pixmap(
                        ox,
                        oy,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_viewfinder_corner_aligned_for_narrow_and_wide_digits() {
        let mut renderer = ClockRenderer::new(&[]);
        let Some(theme) = builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "corner_frame")
        else {
            panic!("missing corner_frame");
        };
        let snaps = [
            TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0),
            TimeSnapshot::from_parts(2026, 12, 28, 0, 23, 58, 59, 0),
        ];
        let mut rendered = Vec::new();
        for snap in snaps {
            let res = renderer.render_frame(&theme, &snap, Locale::En, 1.0, 1.0);
            assert!(res.is_ok());
            if let Ok(pix) = res {
                assert!(pix.data().iter().skip(3).step_by(4).any(|&a| a > 0));
                rendered.push(pix.clone());
            }
        }
        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_VF_PREVIEW") {
            let pad = 20_u32;
            let cw = rendered.iter().map(Pixmap::width).max().unwrap_or(288);
            let ch = rendered.iter().map(Pixmap::height).max().unwrap_or(122);
            if let Some(mut sheet) = Pixmap::new(cw * 2 + pad * 3, ch + pad * 2) {
                sheet.fill(tiny_skia::Color::from_rgba8(14, 16, 20, 255));
                for (i, pix) in rendered.iter().enumerate() {
                    let cx = (pad + (i as u32) * (cw + pad)) as i32;
                    sheet.draw_pixmap(
                        cx,
                        pad as i32,
                        pix.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                let _ = sheet.save_png(out_path);
            }
        }
    }

    #[test]
    fn renders_ribbon_bars_hue_cycle_rotating_colors_over_time_and_per_char() {
        let mut renderer = ClockRenderer::new(&[]);
        let snap = TimeSnapshot::from_parts(2026, 12, 20, 6, 9, 30, 15, 0);
        let example_toml = include_str!("../../../examples/ribbon_bars_hue_cycle.toml");
        let Ok(mut theme) = Theme::from_toml(example_toml) else {
            panic!("ribbon_bars_hue_cycle.toml must parse");
        };

        let frame_t0 = renderer
            .render_frame_at(&theme, &snap, Locale::En, 1.0, 1.0, 0.0)
            .cloned();
        let frame_t1 = renderer
            .render_frame_at(&theme, &snap, Locale::En, 1.0, 1.0, 1.6667)
            .cloned();
        assert!(frame_t0.is_ok() && frame_t1.is_ok());
        if let (Ok(p0), Ok(p1)) = (frame_t0, frame_t1) {
            assert_ne!(
                p0.data(),
                p1.data(),
                "hue_cycle frame pixels must visibly rotate over elapsed time"
            );

            // Inspect peak-saturation text pixels inside each of the 3 ribbon bands
            // (day y=18..64, date y=84..130, time y=150..196) to prove distinct RGB phases.
            let dominant_channel = |pix: &Pixmap, y0: u32, y1: u32| -> usize {
                let w = pix.width();
                let mut best_chroma = 0_i32;
                let mut best_ch = 0_usize;
                for y in y0..y1.min(pix.height()) {
                    for x in 18..w.saturating_sub(18) {
                        let idx = ((y * w + x) * 4) as usize;
                        let r = i32::from(pix.data()[idx]);
                        let g = i32::from(pix.data()[idx + 1]);
                        let b = i32::from(pix.data()[idx + 2]);
                        let max_c = r.max(g).max(b);
                        let min_c = r.min(g).min(b);
                        let chroma = max_c - min_c;
                        if chroma > best_chroma {
                            best_chroma = chroma;
                            best_ch = if r >= g && r >= b {
                                0
                            } else if g >= r && g >= b {
                                1
                            } else {
                                2
                            };
                        }
                    }
                }
                assert!(best_chroma > 120, "expected saturated RGB text pixels in band {y0}..{y1}");
                best_ch
            };

            // At t = 0.0s: offset 0° -> Red (0), 120° -> Green (1), 240° -> Blue (2).
            assert_eq!(dominant_channel(&p0, 18, 64), 0, "day text should start red");
            assert_eq!(dominant_channel(&p0, 84, 130), 1, "date text should start green");
            assert_eq!(dominant_channel(&p0, 150, 196), 2, "time text should start blue");

            // At t = 1.6667s (+120° at speed 0.2): Red->Green, Green->Blue, Blue->Red.
            assert_eq!(dominant_channel(&p1, 18, 64), 1, "day text should rotate to green");
            assert_eq!(dominant_channel(&p1, 84, 130), 2, "date text should rotate to blue");
            assert_eq!(dominant_channel(&p1, 150, 196), 0, "time text should rotate to red");
        }

        // Enable per_char = true on all text layers and verify clean non-empty rendering.
        for layer in &mut theme.layers {
            if let Layer::Text(t) = layer
                && let justclock_core::FillStyle::HueCycle { per_char, .. } = &mut t.fill
            {
                *per_char = true;
            }
        }
        let frame_pc = renderer.render_frame_at(&theme, &snap, Locale::En, 1.0, 1.0, 0.5);
        assert!(frame_pc.is_ok());
        if let Ok(p) = frame_pc {
            assert!(p.data().iter().skip(3).step_by(4).any(|&a| a > 200));
        }

        // Enable smooth Wave gradient + custom 3-color palette and verify clean animated output.
        for layer in &mut theme.layers {
            if let Layer::Text(t) = layer
                && let justclock_core::FillStyle::HueCycle {
                    wave,
                    per_char,
                    colors,
                    spread,
                    ..
                } = &mut t.fill
            {
                *wave = true;
                *per_char = false;
                *spread = 140.0;
                *colors = vec!["#FF4D8D".into(), "#7C3AED".into(), "#22D3EE".into()];
            }
        }
        let wave_a = renderer
            .render_frame_at(&theme, &snap, Locale::En, 1.0, 1.0, 0.0)
            .cloned();
        let wave_b = renderer
            .render_frame_at(&theme, &snap, Locale::En, 1.0, 1.0, 1.2)
            .cloned();
        assert!(wave_a.is_ok() && wave_b.is_ok());
        if let (Ok(pa), Ok(pb)) = (wave_a, wave_b) {
            assert_ne!(
                pa.data(),
                pb.data(),
                "smooth wave custom palette must animate across frames"
            );
        }
    }
}
