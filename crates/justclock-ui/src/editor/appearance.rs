use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};
use justclock_core::{Layer, Locale, Rgba, TextFillMode, builtin_colorways, builtin_presets};

use crate::style::{
    BG_CONTROL, BG_SURFACE, BORDER_HAIRLINE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::layout_geom::mini_action_btn;
use super::widgets::{
    collect_unfocused_typed_text, color32_to_hex, focus_text_edit_at_end, hex_to_color32,
    paint_palette_chip, section_card, segmented_control, setting_row, toggle_chip, toggle_switch,
};
use super::{LiveCommand, SettingsApp};

impl SettingsApp {
    pub(super) fn ui_appearance_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut click_changed = false;
        let mut drag_changed = false;

        // 1. Typography.
        section_card(ui, "Typography", None, |ui| {
            let current_font = self.config.active_theme.primary_font();

            setting_row(ui, "Font Family", |ui| {
                let combo_id = ui.make_persistent_id(egui::Id::new("all_fonts_combo"));
                let popup_id = combo_id.with("popup");
                let typed_font = if self.renaming_header || self.renaming_preset_id.is_some() {
                    String::new()
                } else {
                    collect_unfocused_typed_text(ctx)
                };
                let mut just_typed_open = false;
                if !typed_font.is_empty() && !ui.memory(|m| m.is_popup_open(popup_id)) {
                    self.font_search.push_str(&typed_font);
                    ui.memory_mut(|m| m.open_popup(popup_id));
                    just_typed_open = true;
                }

                egui::ComboBox::from_id_salt("all_fonts_combo")
                    .selected_text(&current_font)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        let mut picked_via_enter = false;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let search_resp = ui.add(
                                egui::TextEdit::singleline(&mut self.font_search)
                                    .hint_text("Search fonts...")
                                    .desired_width(214.0),
                            );
                            if !search_resp.has_focus() && !just_typed_open && !typed_font.is_empty()
                            {
                                self.font_search.push_str(&typed_font);
                                focus_text_edit_at_end(
                                    ctx,
                                    search_resp.id,
                                    self.font_search.chars().count(),
                                );
                            } else if !search_resp.has_focus()
                                && (just_typed_open || !ui.input(|i| i.pointer.any_down()))
                            {
                                focus_text_edit_at_end(
                                    ctx,
                                    search_resp.id,
                                    self.font_search.chars().count(),
                                );
                            }
                            if search_resp.has_focus()
                                && ctx.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                picked_via_enter = true;
                            }
                            if !self.font_search.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×").size(13.0).color(TEXT_SECONDARY),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .min_size(Vec2::new(16.0, 16.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                self.font_search.clear();
                                search_resp.request_focus();
                            }
                        });
                        ui.separator();
                        let q = self.font_search.to_lowercase();
                        let mut first_match: Option<String> = None;
                        for fam in &self.font_families {
                            if !q.is_empty() && !fam.to_lowercase().contains(&q) {
                                continue;
                            }
                            if first_match.is_none() {
                                first_match = Some(fam.clone());
                            }
                            if ui.selectable_label(current_font == *fam, fam).clicked() {
                                self.config.active_theme.set_primary_font(fam);
                                self.font_search.clear();
                                click_changed = true;
                            }
                        }
                        if picked_via_enter && let Some(fam) = first_match {
                            self.config.active_theme.set_primary_font(&fam);
                            self.font_search.clear();
                            click_changed = true;
                            ui.memory_mut(|m| m.close_popup());
                        }
                    });

                let folder_btn = egui::Button::new(
                    RichText::new("Fonts Folder").size(12.0).color(TEXT_PRIMARY),
                )
                .fill(BG_CONTROL)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(98.0, 28.0));
                if ui
                    .add(folder_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&self.paths.user_fonts_dir);
                    (self.on_open_folder)(&self.paths.user_fonts_dir);
                }

                let reload_btn = egui::Button::new(
                    RichText::new("Reload").size(12.0).color(TEXT_SECONDARY),
                )
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(68.0, 28.0));
                if ui
                    .add(reload_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(renderer) = &mut self.renderer {
                        renderer.reload_fonts(&[self.paths.user_fonts_dir.as_path()]);
                        self.font_families = renderer.font_families();
                    }
                    self.ipc_tx.enqueue(LiveCommand::ReloadFonts);
                    self.reloading_until = Some(Instant::now() + Duration::from_millis(260));
                    self.preview_dirty = true;
                    self.force_preview_now = true;
                    ctx.request_repaint();
                    self.set_status(format!("{} fonts loaded", self.font_families.len()));
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Text Style", |ui| {
                let bold = self.config.active_theme.primary_text_is_bold();
                if toggle_chip(ui, bold, "Bold") {
                    self.config.active_theme.set_primary_text_bold(!bold);
                    click_changed = true;
                }
                let italic = self.config.active_theme.primary_text_is_italic();
                if toggle_chip(ui, italic, "Italic") {
                    self.config.active_theme.set_primary_text_italic(!italic);
                    click_changed = true;
                }
                let upper = self.config.active_theme.primary_text_is_uppercase();
                if toggle_chip(ui, upper, "Uppercase") {
                    self.config.active_theme.set_primary_text_uppercase(!upper);
                    click_changed = true;
                }
                let shadow = self.config.active_theme.primary_text_has_shadow();
                if toggle_chip(ui, shadow, "Shadow") {
                    self.config.active_theme.set_primary_text_shadow(!shadow);
                    click_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Letter Spacing", |ui| {
                ui.spacing_mut().slider_width = 260.0;
                let mut spacing = self.config.active_theme.primary_text_letter_spacing();
                if ui
                    .add(
                        egui::Slider::new(&mut spacing, -4.0..=20.0)
                            .suffix(" px")
                            .fixed_decimals(1),
                    )
                    .changed()
                {
                    self.config.active_theme.set_primary_text_letter_spacing(spacing);
                    drag_changed = true;
                }
            });
        });

        ui.add_space(12.0);

        // 2. Colors & Effects (contextual controls dynamically follow active Fill Mode).
        section_card(ui, "Colors & Effects", None, |ui| {
            let fill_mode = self.config.active_theme.primary_text_fill_mode();

            setting_row(ui, "Fill Mode", |ui| {
                if let Some(next) = segmented_control(
                    ui,
                    fill_mode,
                    &[
                        (TextFillMode::Solid, "Solid"),
                        (TextFillMode::Gradient, "Gradient"),
                        (TextFillMode::HueCycle, "RGB Cycle"),
                        (TextFillMode::Outline, "Outline"),
                    ],
                    76.0,
                ) {
                    match next {
                        TextFillMode::Solid => {
                            self.config.active_theme.set_primary_text_solid();
                        }
                        TextFillMode::Gradient => {
                            let (s, e, a) = self.config.active_theme.primary_text_gradient();
                            self.config.active_theme.set_primary_text_gradient(s, e, a);
                        }
                        TextFillMode::HueCycle => {
                            let cfg = self.config.active_theme.primary_text_hue_cycle_config();
                            self.config
                                .active_theme
                                .set_primary_text_hue_cycle_config(&cfg);
                        }
                        TextFillMode::Outline => {
                            self.config.active_theme.set_primary_text_outline();
                        }
                    }
                    click_changed = true;
                }
            });

            // Mode-specific primary controls directly below Fill Mode.
            match fill_mode {
                TextFillMode::Solid => {
                    ui.add_space(8.0);
                    setting_row(ui, "Colors", |ui| {
                        for (token, label) in [
                            ("primary", "Primary"),
                            ("accent", "Accent"),
                            ("secondary", "Date"),
                        ] {
                            let hex = self
                                .config
                                .active_theme
                                .palette
                                .get_hex(token)
                                .unwrap_or("#FFFFFF")
                                .to_owned();
                            let mut c32 = hex_to_color32(&hex);
                            Frame::new()
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui.color_edit_button_srgba(&mut c32).changed() {
                                            let new_hex = color32_to_hex(c32);
                                            self.config
                                                .active_theme
                                                .set_palette_color(token, new_hex);
                                            drag_changed = true;
                                        }
                                        ui.label(
                                            RichText::new(label).size(12.0).color(TEXT_PRIMARY),
                                        );
                                    });
                                });
                        }
                    });
                }
                TextFillMode::Gradient => {
                    ui.add_space(8.0);
                    let (start_hex, end_hex, mut angle) =
                        self.config.active_theme.primary_text_gradient();
                    let mut start_c = hex_to_color32(&start_hex);
                    let mut end_c = hex_to_color32(&end_hex);
                    let mut grad_changed = false;
                    setting_row(ui, "Gradient", |ui| {
                        grad_changed |= ui.color_edit_button_srgba(&mut start_c).changed();
                        ui.label(RichText::new("Start").size(12.0).color(TEXT_SECONDARY));
                        if mini_action_btn(ui, "Swap", "Swap start and end gradient colors") {
                            std::mem::swap(&mut start_c, &mut end_c);
                            grad_changed = true;
                            click_changed = true;
                        }
                        grad_changed |= ui.color_edit_button_srgba(&mut end_c).changed();
                        ui.label(RichText::new("End").size(12.0).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        ui.spacing_mut().slider_width = 136.0;
                        grad_changed |= ui
                            .add(
                                egui::Slider::new(&mut angle, 0.0..=360.0)
                                    .suffix("°")
                                    .fixed_decimals(0),
                            )
                            .changed();
                    });
                    if grad_changed {
                        self.config.active_theme.set_primary_text_gradient(
                            color32_to_hex(start_c),
                            color32_to_hex(end_c),
                            angle,
                        );
                        drag_changed = true;
                    }

                    ui.add_space(8.0);
                    setting_row(ui, "Other Colors", |ui| {
                        for (token, label) in [("accent", "Accent"), ("secondary", "Date")] {
                            let hex = self
                                .config
                                .active_theme
                                .palette
                                .get_hex(token)
                                .unwrap_or("#FFFFFF")
                                .to_owned();
                            let mut c32 = hex_to_color32(&hex);
                            Frame::new()
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui.color_edit_button_srgba(&mut c32).changed() {
                                            let new_hex = color32_to_hex(c32);
                                            self.config
                                                .active_theme
                                                .set_palette_color(token, new_hex);
                                            drag_changed = true;
                                        }
                                        ui.label(
                                            RichText::new(label).size(12.0).color(TEXT_PRIMARY),
                                        );
                                    });
                                });
                        }
                    });
                }
                TextFillMode::HueCycle => {
                    let mut cfg = self.config.active_theme.primary_text_hue_cycle_config();
                    let mut hue_changed = false;

                    #[derive(Clone, Copy, PartialEq, Eq)]
                    enum RgbFlow {
                        Solid,
                        Wave,
                        PerChar,
                    }
                    let cur_flow = if cfg.wave {
                        RgbFlow::Wave
                    } else if cfg.per_char {
                        RgbFlow::PerChar
                    } else {
                        RgbFlow::Solid
                    };

                    ui.add_space(8.0);
                    setting_row(ui, "Flow Style", |ui| {
                        if let Some(next_flow) = segmented_control(
                            ui,
                            cur_flow,
                            &[
                                (RgbFlow::Wave, "Smooth Wave"),
                                (RgbFlow::PerChar, "Per-Char"),
                                (RgbFlow::Solid, "Solid Cycle"),
                            ],
                            92.0,
                        ) {
                            match next_flow {
                                RgbFlow::Wave => {
                                    cfg.wave = true;
                                    cfg.per_char = false;
                                    if cfg.spread < 45.0 {
                                        cfg.spread = 120.0;
                                    }
                                }
                                RgbFlow::PerChar => {
                                    cfg.wave = false;
                                    cfg.per_char = true;
                                    if cfg.spread > 70.0 {
                                        cfg.spread = 25.0;
                                    }
                                }
                                RgbFlow::Solid => {
                                    cfg.wave = false;
                                    cfg.per_char = false;
                                }
                            }
                            hue_changed = true;
                            click_changed = true;
                        }
                    });

                    ui.add_space(8.0);
                    const RGB_PRESETS: [(&str, &[&str]); 7] = [
                        ("Spectrum", &[]),
                        ("Aurora", &["#34D399", "#22D3EE", "#818CF8"]),
                        ("Sunset", &["#FB7185", "#F59E0B", "#C084FC"]),
                        ("Synthwave", &["#F43F5E", "#EC4899", "#38BDF8"]),
                        ("Ocean", &["#06B6D4", "#3B82F6", "#6366F1"]),
                        ("Ember", &["#EF4444", "#F97316", "#FACC15"]),
                        ("Pastel", &["#F9A8D4", "#C4B5FD", "#93C5FD"]),
                    ];
                    let is_custom = !cfg.colors.is_empty()
                        && !RGB_PRESETS.iter().any(|(_, stops)| {
                            stops.len() == cfg.colors.len()
                                && stops
                                    .iter()
                                    .zip(cfg.colors.iter())
                                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
                        });

                    setting_row(ui, "RGB Palette", |ui| {
                        for (name, stops) in RGB_PRESETS {
                            let active = if stops.is_empty() {
                                cfg.colors.is_empty()
                            } else {
                                stops.len() == cfg.colors.len()
                                    && stops
                                        .iter()
                                        .zip(cfg.colors.iter())
                                        .all(|(a, b)| a.eq_ignore_ascii_case(b))
                            };
                            let (c1, c2) = if stops.len() >= 2 {
                                (
                                    Rgba::parse_hex(stops[0]).unwrap_or(Rgba::WHITE),
                                    Rgba::parse_hex(stops[stops.len() - 1]).unwrap_or(Rgba::WHITE),
                                )
                            } else {
                                (Rgba::rgb(255, 82, 118), Rgba::rgb(56, 189, 248))
                            };
                            if paint_palette_chip(ui, name, name, c1, c2, active) {
                                cfg.colors = stops.iter().map(|s| (*s).to_owned()).collect();
                                hue_changed = true;
                                click_changed = true;
                            }
                        }
                        if toggle_chip(ui, is_custom, "Custom") {
                            if cfg.colors.len() < 2 {
                                cfg.colors = vec!["#FF4D8D".into(), "#22D3EE".into()];
                            }
                            hue_changed = true;
                            click_changed = true;
                        }
                    });

                    if !cfg.colors.is_empty() {
                        ui.add_space(8.0);
                        setting_row(ui, "Cycle Colors", |ui| {
                            let mut remove_idx: Option<usize> = None;
                            let count = cfg.colors.len();
                            for (i, hex) in cfg.colors.iter_mut().enumerate() {
                                let mut c32 = hex_to_color32(hex);
                                Frame::new()
                                    .fill(BG_CONTROL)
                                    .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(7, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            if ui.color_edit_button_srgba(&mut c32).changed() {
                                                *hex = color32_to_hex(c32);
                                                hue_changed = true;
                                            }
                                            ui.label(
                                                RichText::new(format!("C{}", i + 1))
                                                    .size(11.5)
                                                    .color(TEXT_PRIMARY),
                                            );
                                            if count > 2
                                                && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("×")
                                                                .size(11.5)
                                                                .color(TEXT_MUTED),
                                                        )
                                                        .fill(Color32::TRANSPARENT)
                                                        .stroke(Stroke::NONE)
                                                        .min_size(Vec2::new(14.0, 14.0)),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text("Remove color stop")
                                                    .clicked()
                                            {
                                                remove_idx = Some(i);
                                            }
                                        });
                                    });
                            }
                            if let Some(rm) = remove_idx {
                                cfg.colors.remove(rm);
                                hue_changed = true;
                                click_changed = true;
                            }
                            if cfg.colors.len() < 5
                                && mini_action_btn(ui, "+ Color", "Add another custom cycle color (up to 5)")
                            {
                                const EXTRA_DEFAULTS: [&str; 5] = [
                                    "#FF4D8D", "#7C3AED", "#22D3EE", "#34D399", "#F59E0B",
                                ];
                                let next_hex =
                                    EXTRA_DEFAULTS[cfg.colors.len() % EXTRA_DEFAULTS.len()];
                                cfg.colors.push(next_hex.into());
                                hue_changed = true;
                                click_changed = true;
                            }
                        });
                    } else {
                        ui.add_space(8.0);
                        setting_row(ui, "Spectrum Tone", |ui| {
                            ui.label(RichText::new("Sat").size(11.5).color(TEXT_SECONDARY));
                            ui.spacing_mut().slider_width = 110.0;
                            let mut sat_pct = (cfg.saturation * 100.0).round();
                            if ui
                                .add(
                                    egui::Slider::new(&mut sat_pct, 20.0..=100.0)
                                        .suffix("%")
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                cfg.saturation = (sat_pct / 100.0).clamp(0.2, 1.0);
                                hue_changed = true;
                            }
                            ui.add_space(10.0);
                            ui.label(RichText::new("Light").size(11.5).color(TEXT_SECONDARY));
                            let mut lit_pct = (cfg.lightness * 100.0).round();
                            if ui
                                .add(
                                    egui::Slider::new(&mut lit_pct, 35.0..=85.0)
                                        .suffix("%")
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                cfg.lightness = (lit_pct / 100.0).clamp(0.35, 0.85);
                                hue_changed = true;
                            }
                        });
                    }

                    ui.add_space(8.0);
                    setting_row(ui, "Motion", |ui| {
                        ui.label(RichText::new("Speed").size(11.5).color(TEXT_SECONDARY));
                        ui.spacing_mut().slider_width = 92.0;
                        hue_changed |= ui
                            .add(
                                egui::Slider::new(&mut cfg.speed, 0.05..=1.5)
                                    .suffix("×")
                                    .fixed_decimals(2),
                            )
                            .changed();

                        if cfg.wave || cfg.per_char {
                            ui.add_space(6.0);
                            ui.label(RichText::new("Spread").size(11.5).color(TEXT_SECONDARY));
                            ui.spacing_mut().slider_width = 80.0;
                            let range = if cfg.wave { 30.0..=300.0 } else { 8.0..=90.0 };
                            hue_changed |= ui
                                .add(
                                    egui::Slider::new(&mut cfg.spread, range)
                                        .suffix("°")
                                        .fixed_decimals(0),
                                )
                                .changed();
                        }

                        ui.add_space(6.0);
                        if toggle_chip(ui, cfg.reverse, "Reverse") {
                            cfg.reverse = !cfg.reverse;
                            hue_changed = true;
                            click_changed = true;
                        }
                        if toggle_chip(ui, cfg.all_texts, "All Texts") {
                            cfg.all_texts = !cfg.all_texts;
                            hue_changed = true;
                            click_changed = true;
                        }
                    });

                    if hue_changed {
                        self.config
                            .active_theme
                            .set_primary_text_hue_cycle_config(&cfg);
                        drag_changed = true;
                    }
                }
                TextFillMode::Outline => {
                    ui.add_space(8.0);
                    let (out_hex, mut out_w, mut out_echo) =
                        self.config.active_theme.primary_text_outline_style();
                    let mut out_c = hex_to_color32(&out_hex);
                    let mut out_changed = false;
                    setting_row(ui, "Outline Style", |ui| {
                        out_changed |= ui.color_edit_button_srgba(&mut out_c).changed();
                        ui.add_space(6.0);
                        ui.label(RichText::new("Width").size(11.5).color(TEXT_SECONDARY));
                        ui.spacing_mut().slider_width = 110.0;
                        out_changed |= ui
                            .add(
                                egui::Slider::new(&mut out_w, 0.8..=8.0)
                                    .suffix(" px")
                                    .fixed_decimals(1),
                            )
                            .changed();
                        ui.add_space(8.0);
                        ui.label(RichText::new("Echo").size(11.5).color(TEXT_SECONDARY));
                        ui.spacing_mut().slider_width = 90.0;
                        out_changed |= ui
                            .add(
                                egui::Slider::new(&mut out_echo, 0.0..=6.0)
                                    .suffix(" px")
                                    .fixed_decimals(1),
                            )
                            .changed();
                    });
                    if out_changed {
                        self.config.active_theme.set_primary_text_outline_style(
                            color32_to_hex(out_c),
                            out_w,
                            out_echo,
                        );
                        drag_changed = true;
                    }

                    ui.add_space(8.0);
                    setting_row(ui, "Other Colors", |ui| {
                        for (token, label) in [("accent", "Accent"), ("secondary", "Date")] {
                            let hex = self
                                .config
                                .active_theme
                                .palette
                                .get_hex(token)
                                .unwrap_or("#FFFFFF")
                                .to_owned();
                            let mut c32 = hex_to_color32(&hex);
                            Frame::new()
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui.color_edit_button_srgba(&mut c32).changed() {
                                            let new_hex = color32_to_hex(c32);
                                            self.config
                                                .active_theme
                                                .set_palette_color(token, new_hex);
                                            drag_changed = true;
                                        }
                                        ui.label(
                                            RichText::new(label).size(12.0).color(TEXT_PRIMARY),
                                        );
                                    });
                                });
                        }
                    });
                }
            }

            // Optional Accent Stroke (hidden in Outline mode since Outline Style already controls stroke).
            if fill_mode != TextFillMode::Outline {
                ui.add_space(8.0);
                let (mut stroke_on, stroke_hex, mut stroke_w) =
                    self.config.active_theme.primary_text_stroke();
                let mut stroke_c = hex_to_color32(&stroke_hex);
                let mut stroke_changed = false;
                setting_row(ui, "Text Stroke", |ui| {
                    if toggle_switch(ui, stroke_on) {
                        stroke_on = !stroke_on;
                        stroke_changed = true;
                    }
                    if stroke_on {
                        ui.add_space(6.0);
                        stroke_changed |= ui.color_edit_button_srgba(&mut stroke_c).changed();
                        ui.add_space(6.0);
                        ui.spacing_mut().slider_width = 180.0;
                        stroke_changed |= ui
                            .add(
                                egui::Slider::new(&mut stroke_w, 0.5..=6.0)
                                    .suffix(" px")
                                    .fixed_decimals(1),
                            )
                            .changed();
                    } else {
                        ui.label(RichText::new("Off").size(12.0).color(TEXT_MUTED));
                    }
                });
                if stroke_changed {
                    self.config.active_theme.set_primary_text_stroke(
                        stroke_on,
                        color32_to_hex(stroke_c),
                        stroke_w,
                    );
                    drag_changed = true;
                }
            }

            ui.add_space(8.0);
            let (mut glow_on, glow_hex, mut glow_inten) =
                self.config.active_theme.primary_text_glow();
            let mut glow_c = hex_to_color32(&glow_hex);
            let mut glow_changed = false;
            setting_row(ui, "Text Glow", |ui| {
                if toggle_switch(ui, glow_on) {
                    glow_on = !glow_on;
                    glow_changed = true;
                }
                if glow_on {
                    ui.add_space(6.0);
                    glow_changed |= ui.color_edit_button_srgba(&mut glow_c).changed();
                    ui.add_space(6.0);
                    ui.spacing_mut().slider_width = 180.0;
                    let mut pct = (glow_inten * 100.0).round();
                    if ui
                        .add(
                            egui::Slider::new(&mut pct, 20.0..=150.0)
                                .suffix("%")
                                .fixed_decimals(0),
                        )
                        .changed()
                    {
                        glow_inten = (pct / 100.0).clamp(0.15, 1.5);
                        glow_changed = true;
                    }
                } else {
                    ui.label(RichText::new("Off").size(12.0).color(TEXT_MUTED));
                }
            });
            if glow_changed {
                self.config.active_theme.set_primary_text_glow(
                    glow_on,
                    color32_to_hex(glow_c),
                    glow_inten,
                );
                drag_changed = true;
            }

            // Static Palettes apply to Solid / Gradient / Outline (RGB Cycle has its own RGB Palette row above).
            if fill_mode != TextFillMode::HueCycle {
                ui.add_space(8.0);
                let active_pri = self
                    .config
                    .active_theme
                    .palette
                    .resolve("@primary")
                    .unwrap_or(Rgba::WHITE);
                let active_acc = self
                    .config
                    .active_theme
                    .palette
                    .resolve("@accent")
                    .unwrap_or(Rgba::WHITE);
                setting_row(ui, "Palettes", |ui| {
                    for cw in builtin_colorways() {
                        let primary = cw.palette.resolve("@primary").unwrap_or(Rgba::WHITE);
                        let accent = cw.palette.resolve("@accent").unwrap_or(Rgba::WHITE);
                        let is_active = primary.r == active_pri.r
                            && primary.g == active_pri.g
                            && primary.b == active_pri.b
                            && accent.r == active_acc.r
                            && accent.g == active_acc.g
                            && accent.b == active_acc.b;
                        if paint_palette_chip(ui, cw.name, cw.mood, primary, accent, is_active) {
                            self.config.active_theme.apply_palette(cw.palette);
                            click_changed = true;
                        }
                    }
                });
            }
        });

        ui.add_space(12.0);

        // 3. Background Card / Surface.
        section_card(ui, "Background", None, |ui| {
            let mut bg_on = self.config.active_theme.has_visible_background();
            let has_surface_widget = self
                .config
                .active_theme
                .layers
                .iter()
                .any(|l| matches!(l, Layer::FlipCard(_) | Layer::Analog(_)));
            let (bg_hex, mut bg_opacity, mut bg_radius, mut has_border, border_hex) =
                self.config.active_theme.background_style();
            let mut bg_c = hex_to_color32(&bg_hex);
            let mut border_c = hex_to_color32(&border_hex);
            let mut bg_style_changed = false;

            setting_row(ui, "Show Backdrop", |ui| {
                if toggle_switch(ui, bg_on) {
                    bg_on = !bg_on;
                    self.config.active_theme.set_background_enabled(bg_on);
                    click_changed = true;
                }
                if bg_on || has_surface_widget {
                    ui.add_space(10.0);
                    bg_style_changed |= ui.color_edit_button_srgba(&mut bg_c).changed();
                    ui.label(
                        RichText::new(if bg_on { "Fill" } else { "Card / Dial Fill" })
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                }
                if bg_on {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Border").size(12.0).color(TEXT_SECONDARY));
                    if toggle_switch(ui, has_border) {
                        has_border = !has_border;
                        bg_style_changed = true;
                    }
                    if has_border {
                        bg_style_changed |= ui.color_edit_button_srgba(&mut border_c).changed();
                    }
                }
            });

            if bg_on {
                ui.add_space(8.0);
                setting_row(ui, "Opacity", |ui| {
                    ui.spacing_mut().slider_width = 260.0;
                    let mut op_pct = (bg_opacity * 100.0).round();
                    if ui
                        .add(
                            egui::Slider::new(&mut op_pct, 0.0..=100.0)
                                .suffix("%")
                                .fixed_decimals(0),
                        )
                        .changed()
                    {
                        bg_opacity = (op_pct / 100.0).clamp(0.0, 1.0);
                        bg_style_changed = true;
                    }
                });

                ui.add_space(8.0);
                setting_row(ui, "Corner Radius", |ui| {
                    ui.spacing_mut().slider_width = 260.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut bg_radius, 0.0..=48.0)
                                .suffix(" px")
                                .fixed_decimals(0),
                        )
                        .changed()
                    {
                        bg_style_changed = true;
                    }
                });
            }

            if bg_style_changed {
                self.config.active_theme.set_background_style(
                    color32_to_hex(bg_c),
                    bg_opacity,
                    bg_radius,
                    has_border,
                    color32_to_hex(border_c),
                );
                drag_changed = true;
            }
        });

        ui.add_space(12.0);

        // 4. Display, Format & Size.
        section_card(ui, "Display & Format", None, |ui| {
            setting_row(ui, "Elements", |ui| {
                let disp = &mut self.config.active_theme.display;
                if toggle_chip(ui, disp.show_hours, "Hours") {
                    disp.show_hours = !disp.show_hours;
                    click_changed = true;
                }
                if toggle_chip(ui, disp.show_minutes, "Minutes") {
                    disp.show_minutes = !disp.show_minutes;
                    click_changed = true;
                }
                if toggle_chip(ui, disp.show_seconds, "Seconds") {
                    disp.show_seconds = !disp.show_seconds;
                    click_changed = true;
                }
                if toggle_chip(ui, disp.show_day, "Day") {
                    disp.show_day = !disp.show_day;
                    click_changed = true;
                }
                if toggle_chip(ui, disp.show_date, "Date") {
                    disp.show_date = !disp.show_date;
                    click_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Flip Layout", |ui| {
                let fx = self.config.active_theme.canvas.flip_x;
                if toggle_chip(ui, fx, "Flip Horizontal") {
                    self.config.active_theme.canvas.flip_x = !fx;
                    click_changed = true;
                }
                let fy = self.config.active_theme.canvas.flip_y;
                if toggle_chip(ui, fy, "Flip Vertical") {
                    self.config.active_theme.canvas.flip_y = !fy;
                    click_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Time Format", |ui| {
                let use_24h = self.config.active_theme.is_24h();
                if let Some(next_24h) = segmented_control(
                    ui,
                    use_24h,
                    &[(true, "24-Hour"), (false, "12-Hour")],
                    88.0,
                ) {
                    self.config.active_theme.set_24h(next_24h);
                    click_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Date Language", |ui| {
                if let Some(next_loc) = segmented_control(
                    ui,
                    self.config.desktop.locale,
                    &[(Locale::En, "English"), (Locale::Id, "Indonesia")],
                    88.0,
                ) {
                    self.config.desktop.locale = next_loc;
                    click_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Size", |ui| {
                ui.spacing_mut().slider_width = 260.0;
                let mut size_pct = (self.config.desktop.scale * 100.0).round();
                if ui
                    .add(
                        egui::Slider::new(&mut size_pct, 50.0..=220.0)
                            .suffix("%")
                            .fixed_decimals(0),
                    )
                    .changed()
                {
                    self.config.desktop.scale = (size_pct / 100.0).clamp(0.5, 2.2);
                    drag_changed = true;
                }
            });

            ui.add_space(8.0);
            setting_row(ui, "Opacity", |ui| {
                ui.spacing_mut().slider_width = 260.0;
                let mut op_pct = (self.config.desktop.opacity * 100.0).round();
                if ui
                    .add(
                        egui::Slider::new(&mut op_pct, 20.0..=100.0)
                            .suffix("%")
                            .fixed_decimals(0),
                    )
                    .changed()
                {
                    self.config.desktop.opacity = (op_pct / 100.0).clamp(0.2, 1.0);
                    drag_changed = true;
                }
            });
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let reset_btn = egui::Button::new(
                    RichText::new("Reset Style").size(12.0).color(TEXT_SECONDARY),
                )
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(104.0, 28.0));
                if ui
                    .add(reset_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Restore this preset's default font, colors, effects, backdrop, and layout")
                    .clicked()
                {
                    let active_id = self.config.active_theme.meta.id.clone();
                    let restored = self
                        .all_presets
                        .iter()
                        .find(|p| p.meta.id == active_id)
                        .cloned()
                        .or_else(|| {
                            builtin_presets()
                                .into_iter()
                                .find(|p| p.meta.id == active_id)
                        })
                        .unwrap_or_else(justclock_core::default_preset);
                    self.config.active_theme = restored;
                    self.config.desktop.scale = 1.0;
                    self.config.desktop.opacity = 1.0;
                    self.code_buffer = self.config.active_theme.to_toml().unwrap_or_default();
                    self.code_dirty = false;
                    self.code_error = None;
                    self.set_status("Style reset to preset defaults");
                    click_changed = true;
                }
            });
        });

        if click_changed {
            self.mark_style_dirty(ctx, true);
        } else if drag_changed {
            self.mark_style_dirty(ctx, false);
        }
    }
}

