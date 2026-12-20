use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, TextureOptions, Vec2};
use justclock_core::{Theme, TimeSnapshot, save_user_theme};

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BG_SURFACE, BG_WELL, BORDER_ACTIVE, BORDER_HAIRLINE,
    STATUS_LIVE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::widgets::{pixmap_to_color_image, toggle_switch};
use super::{LiveCommand, SettingsApp};

impl SettingsApp {
    fn sync_code_from_active_theme(&mut self) {
        if self.code_synced_theme.as_ref() != Some(&self.config.active_theme) {
            if let Ok(raw) = self.config.active_theme.to_toml() {
                self.code_buffer = raw;
            }
            self.code_synced_theme = Some(self.config.active_theme.clone());
            self.code_error = None;
            self.code_dirty = false;
        }
    }

    fn apply_code_buffer(&mut self, ctx: &egui::Context, show_status: bool) -> bool {
        match Theme::from_toml(&self.code_buffer) {
            Ok(parsed) => {
                if let Err(err) = parsed.validate() {
                    self.code_error = Some(err.to_string());
                    return false;
                }
                self.config.active_theme = parsed.clone();
                self.code_synced_theme = Some(parsed);
                self.code_error = None;
                self.code_dirty = false;
                self.mark_style_dirty(ctx, true);
                if show_status {
                    self.set_status("Code applied");
                }
                true
            }
            Err(err) => {
                self.code_error = Some(err.to_string());
                false
            }
        }
    }

    fn save_code_as_custom_preset(&mut self, ctx: &egui::Context) {
        if !self.apply_code_buffer(ctx, false) {
            self.set_status("Fix code error before saving");
            return;
        }
        let mut custom = self.config.active_theme.clone();
        if self.builtin_ids.contains(&custom.meta.id) {
            let orig_name = self.builtin_default_names.get(&custom.meta.id).cloned();
            let base_id = format!("{}_custom", custom.meta.id);
            let mut candidate = base_id.clone();
            let mut suffix = 2_u32;
            while self.all_presets.iter().any(|p| p.meta.id == candidate) {
                candidate = format!("{base_id}_{suffix}");
                suffix += 1;
            }
            custom.meta.id = candidate;
            let unchanged_default_name = orig_name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(custom.meta.name.trim()));
            if unchanged_default_name && !custom.meta.name.ends_with("(Custom)") {
                custom.meta.name = format!("{} (Custom)", custom.meta.name);
            }
        }

        if save_user_theme(&self.paths.user_themes_dir, &custom).is_err() {
            self.set_status("Failed to save custom preset");
            return;
        }

        let custom_id = custom.meta.id.clone();
        let custom_name = custom.meta.name.clone();
        self.all_presets.retain(|p| p.meta.id != custom_id);
        self.all_presets.push(custom.clone());

        if let Some(renderer) = &mut self.renderer {
            let sample = TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0);
            let dpr = ctx.pixels_per_point().max(2.0);
            let tw = (320.0 * dpr).round() as u32;
            let th = (96.0 * dpr).round() as u32;
            if let Ok(pix) = renderer.render_thumbnail(
                &custom,
                &sample,
                self.config.desktop.locale,
                tw,
                th,
            ) {
                let tex = ctx.load_texture(
                    format!("thumb_{custom_id}"),
                    pixmap_to_color_image(&pix),
                    TextureOptions::LINEAR,
                );
                self.thumbnails.insert(custom_id, tex);
            }
        }
        self.config.active_theme = custom.clone();
        self.code_synced_theme = Some(custom);
        if let Ok(raw) = self.config.active_theme.to_toml() {
            self.code_buffer = raw;
        }
        self.code_dirty = false;
        self.code_error = None;
        self.ipc_tx.enqueue(LiveCommand::ReloadFonts);
        self.mark_style_dirty(ctx, true);
        self.set_status(format!("Saved '{custom_name}'"));
    }

    pub(super) fn ui_code_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.sync_code_from_active_theme();

        // Ctrl+S shortcut applies edits immediately.
        let ctrl_s = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S));
        if ctrl_s {
            self.apply_code_buffer(ctx, true);
        }

        // Toolbar row: Preset source switcher + Live Apply status on left, actions on right.
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);

            let current_name = self.config.active_theme.meta.name.clone();
            let current_id = self.config.active_theme.meta.id.clone();
            let presets_snapshot = self.all_presets.clone();
            let mut picked_preset: Option<Theme> = None;
            egui::ComboBox::from_id_salt("code_preset_picker")
                .selected_text(&current_name)
                .width(168.0)
                .show_ui(ui, |ui| {
                    for p in &presets_snapshot {
                        if ui
                            .selectable_label(p.meta.id == current_id, &p.meta.name)
                            .clicked()
                        {
                            picked_preset = Some(p.clone());
                        }
                    }
                });
            if let Some(next) = picked_preset {
                self.config.active_theme = next;
                self.selected_layer_idx = None;
                self.code_synced_theme = None;
                self.sync_code_from_active_theme();
                self.mark_style_dirty(ctx, true);
            }

            ui.add_space(8.0);
            ui.label(RichText::new("Live").size(12.0).color(TEXT_SECONDARY));
            if toggle_switch(ui, self.code_live_apply) {
                self.code_live_apply = !self.code_live_apply;
                if self.code_live_apply && self.code_dirty {
                    self.apply_code_buffer(ctx, false);
                }
            }

            ui.add_space(6.0);
            if self.code_error.is_some() {
                ui.label(
                    RichText::new("Error")
                        .size(12.0)
                        .strong()
                        .color(Color32::from_rgb(248, 113, 113)),
                );
            } else if self.code_dirty {
                ui.label(RichText::new("Edited").size(12.0).color(TEXT_SECONDARY));
            } else {
                ui.label(RichText::new("Synced").size(12.0).color(STATUS_LIVE));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                let apply_accent = self.code_dirty && self.code_error.is_none();
                let apply_btn = egui::Button::new(
                    RichText::new("Apply")
                        .size(12.0)
                        .strong()
                        .color(if apply_accent { ACCENT_INK } else { TEXT_PRIMARY }),
                )
                .fill(if apply_accent { ACCENT_FILL } else { BG_CONTROL })
                .stroke(Stroke::new(
                    1.0_f32,
                    if apply_accent {
                        ACCENT_FILL
                    } else {
                        BORDER_HAIRLINE
                    },
                ))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(72.0, 28.0));
                if ui
                    .add(apply_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Apply TOML changes now (Ctrl+S)")
                    .clicked()
                {
                    self.apply_code_buffer(ctx, true);
                }

                let save_btn = egui::Button::new(
                    RichText::new("Save Preset").size(12.0).color(TEXT_PRIMARY),
                )
                .fill(BG_CONTROL)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(96.0, 28.0));
                if ui
                    .add(save_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Save this code as a reusable custom preset in Designs")
                    .clicked()
                {
                    self.save_code_as_custom_preset(ctx);
                }

                let copy_btn = egui::Button::new(
                    RichText::new("Copy").size(12.0).color(TEXT_SECONDARY),
                )
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(60.0, 28.0));
                if ui
                    .add(copy_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Copy theme TOML to clipboard")
                    .clicked()
                {
                    ctx.copy_text(self.code_buffer.clone());
                    self.set_status("Copied theme code");
                }

                if self.code_dirty || self.code_error.is_some() {
                    let revert_btn = egui::Button::new(
                        RichText::new("Revert").size(12.0).color(TEXT_PRIMARY),
                    )
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_ACTIVE))
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(64.0, 28.0));
                    if ui
                        .add(revert_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(
                            "Discard unapplied or errored TOML edits and restore active theme",
                        )
                        .clicked()
                    {
                        self.code_synced_theme = None;
                        self.sync_code_from_active_theme();
                        self.set_status("Code reverted");
                    }
                }

                let reset_btn = egui::Button::new(
                    RichText::new("Reset").size(12.0).color(TEXT_SECONDARY),
                )
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(62.0, 28.0));
                if ui
                    .add(reset_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Restore original preset code")
                    .clicked()
                {
                    let active_id = self.config.active_theme.meta.id.clone();
                    if let Some(orig) = self
                        .all_presets
                        .iter()
                        .find(|p| p.meta.id == active_id)
                        .cloned()
                    {
                        self.config.active_theme = orig;
                        self.mark_style_dirty(ctx, true);
                    }
                    self.code_synced_theme = None;
                    self.sync_code_from_active_theme();
                    self.set_status("Code reset to preset default");
                }
            });
        });

        if let Some(err) = &self.code_error {
            ui.add_space(8.0);
            Frame::new()
                .fill(Color32::from_rgb(44, 22, 24))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(153, 52, 58)))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(err)
                            .size(11.5)
                            .monospace()
                            .color(Color32::from_rgb(252, 165, 165)),
                    );
                });
        }

        ui.add_space(10.0);

        // Main TOML code editor card.
        Frame::new()
            .fill(BG_WELL)
            .stroke(Stroke::new(
                1.0_f32,
                if self.code_error.is_some() {
                    Color32::from_rgb(153, 52, 58)
                } else {
                    BORDER_HAIRLINE
                },
            ))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let editor_h = (ui.available_height() - 42.0).clamp(240.0, 380.0);
                egui::ScrollArea::both()
                    .id_salt("theme_code_scroll")
                    .max_height(editor_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let resp = ui.add(
                            egui::TextEdit::multiline(&mut self.code_buffer)
                                .code_editor()
                                .font(egui::FontId::monospace(12.0))
                                .desired_width(f32::INFINITY)
                                .desired_rows(18)
                                .lock_focus(true)
                                .frame(false),
                        );
                        if resp.changed() {
                            self.code_dirty = true;
                            if self.code_live_apply {
                                self.apply_code_buffer(ctx, false);
                            } else {
                                self.code_error = Theme::from_toml(&self.code_buffer)
                                    .and_then(|t| t.validate().map(|()| t))
                                    .err()
                                    .map(|e| e.to_string());
                            }
                        }
                    });
            });

        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Tokens: {hour_24} {hour_12} {minute} {second} {day_upper} {date} {month_short} {year}  ·  Curved text: arc_radius = 160 / -160  ·  Flip: flip_x / flip_y",
            )
            .size(11.0)
            .monospace()
            .color(TEXT_MUTED),
        );
    }
}
