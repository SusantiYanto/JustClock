use egui::{Color32, CornerRadius, Frame, Margin, Rect, RichText, Stroke, TextureOptions, Vec2};
use justclock_core::{
    Theme, TimeSnapshot, delete_user_theme, import_preset_from_path, save_user_theme,
};

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BG_SURFACE, BG_WELL, BORDER_ACTIVE, BORDER_HAIRLINE,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::widgets::{
    collect_unfocused_typed_text, focus_text_edit_at_end, paint_loading_spinner,
    paint_texture_fitted, pixmap_to_color_image,
};
use super::{LiveCommand, NavTab, SettingsApp};

impl SettingsApp {
    pub(super) fn ui_designs_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let imported_count = self
            .all_presets
            .iter()
            .filter(|p| !self.builtin_ids.contains(&p.meta.id))
            .count();

        // Compact Search + Import / Export toolbar aligned to 8pt grid.
        let typed_design = if self.renaming_header || self.renaming_preset_id.is_some() {
            String::new()
        } else {
            collect_unfocused_typed_text(ctx)
        };
        let query = self.design_search.trim().to_lowercase();
        let filtered_presets: Vec<Theme> = if query.is_empty() {
            self.all_presets.clone()
        } else {
            self.all_presets
                .iter()
                .filter(|p| {
                    let is_custom = !self.builtin_ids.contains(&p.meta.id);
                    let orig_name_match = self
                        .builtin_default_names
                        .get(&p.meta.id)
                        .is_some_and(|n| n.to_lowercase().contains(&query));
                    p.meta.name.to_lowercase().contains(&query)
                        || orig_name_match
                        || p.meta.description.to_lowercase().contains(&query)
                        || p.meta.id.to_lowercase().contains(&query)
                        || (is_custom && ("custom".contains(&query) || "imported".contains(&query)))
                })
                .cloned()
                .collect()
        };

        ui.horizontal(|ui| {
            ui.set_min_height(30.0);

            Frame::new()
                .fill(BG_WELL)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let design_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.design_search)
                                .hint_text("Search designs...")
                                .desired_width(172.0)
                                .frame(false),
                        );
                        if !design_resp.has_focus() && !typed_design.is_empty() {
                            self.design_search.push_str(&typed_design);
                            focus_text_edit_at_end(
                                ctx,
                                design_resp.id,
                                self.design_search.chars().count(),
                            );
                        }
                        if design_resp.has_focus() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                            self.design_search.clear();
                            design_resp.surrender_focus();
                        }
                        if !self.design_search.is_empty()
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
                            self.design_search.clear();
                        }
                    });
                });

            ui.add_space(6.0);
            let count_label = if !query.is_empty() {
                format!("{} matching", filtered_presets.len())
            } else if imported_count > 0 {
                format!(
                    "{} built-in  ·  {} imported",
                    self.builtin_ids.len(),
                    imported_count
                )
            } else {
                format!("{} built-in designs", self.builtin_ids.len())
            };
            ui.label(RichText::new(count_label).size(12.0).color(TEXT_SECONDARY));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                let export_btn = egui::Button::new(
                    RichText::new("Export .toml")
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                )
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(96.0, 30.0));

                if ui
                    .add(export_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Save current clock design as a .toml preset")
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("JustClock Preset", &["toml"])
                        .set_file_name(format!("{}.toml", self.config.active_theme.meta.id))
                        .save_file()
                    && let Ok(raw) = self.config.active_theme.to_toml()
                    && std::fs::write(&path, raw).is_ok()
                {
                    self.set_status("Preset exported");
                }

                let import_btn = egui::Button::new(
                    RichText::new("Import Preset...")
                        .size(12.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                )
                .fill(BG_CONTROL)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(124.0, 30.0));

                if ui
                    .add(import_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(
                        "Import Rainmeter (.rmskin, .ini, .zip), JustClock (.toml), or JSON preset",
                    )
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter(
                            "Clock Presets (Rainmeter, TOML, JSON)",
                            &["rmskin", "ini", "toml", "json", "zip"],
                        )
                        .pick_file()
                {
                    match import_preset_from_path(&path, &self.paths.user_fonts_dir) {
                        Ok(res) => {
                            let _ = save_user_theme(&self.paths.user_themes_dir, &res.theme);
                            if res.imported_fonts > 0
                                && let Some(renderer) = &mut self.renderer
                            {
                                renderer.reload_fonts(&[self.paths.user_fonts_dir.as_path()]);
                                self.font_families = renderer.font_families();
                            }
                            self.ipc_tx.enqueue(LiveCommand::ReloadFonts);

                            let imported_name = res.theme.meta.name.clone();
                            let imported_id = res.theme.meta.id.clone();
                            self.all_presets.retain(|p| p.meta.id != imported_id);
                            self.all_presets.insert(0, res.theme.clone());
                            if let Some(renderer) = &mut self.renderer {
                                let sample =
                                    TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0);
                                let dpr = ctx.pixels_per_point().max(2.0);
                                let tw = (320.0 * dpr).round() as u32;
                                let th = (96.0 * dpr).round() as u32;
                                if let Ok(pix) = renderer.render_thumbnail(
                                    &res.theme,
                                    &sample,
                                    self.config.desktop.locale,
                                    tw,
                                    th,
                                ) {
                                    let tex = ctx.load_texture(
                                        format!("thumb_{imported_id}"),
                                        pixmap_to_color_image(&pix),
                                        TextureOptions::LINEAR,
                                    );
                                    self.thumbnails.insert(imported_id.clone(), tex);
                                }
                            }
                            self.next_thumb_idx = self.all_presets.len();
                            self.config.active_theme = res.theme;
                            self.mark_style_dirty(ctx, true);

                            if res.imported_fonts > 0 {
                                self.set_status(format!(
                                    "Imported '{imported_name}' (+{} fonts)",
                                    res.imported_fonts
                                ));
                            } else {
                                self.set_status(format!("Imported '{imported_name}'"));
                            }
                        }
                        Err(e) => {
                            self.set_status(format!("Import error: {e}"));
                        }
                    }
                }
            });
        });

        ui.add_space(12.0);

        let presets = filtered_presets;
        let active_id = self.config.active_theme.meta.id.clone();
        let mut delete_id: Option<String> = None;
        let mut rename_commit: Option<(String, String)> = None;

        if presets.is_empty() {
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "No designs match \"{}\"",
                                self.design_search.trim()
                            ))
                            .size(13.0)
                            .color(TEXT_SECONDARY),
                        );
                        ui.add_space(8.0);
                        let clear_btn = egui::Button::new(
                            RichText::new("Clear Search").size(12.0).color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(104.0, 28.0));
                        if ui
                            .add(clear_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.design_search.clear();
                        }
                    });
                });
            return;
        }

        for row in presets.chunks(2) {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.columns(2, |cols| {
                for (col_idx, preset) in row.iter().enumerate() {
                    let is_same_id = preset.meta.id == active_id;
                    let is_exact_match = is_same_id && self.config.active_theme == *preset;
                    let is_custom = !self.builtin_ids.contains(&preset.meta.id);
                    let is_light_card = preset.meta.id == "kyoto_print";
                    let col_ui = &mut cols[col_idx];

                    Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(
                            if is_same_id { 1.5_f32 } else { 1.0_f32 },
                            if is_same_id {
                                BORDER_ACTIVE
                            } else {
                                BORDER_HAIRLINE
                            },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(12))
                        .show(col_ui, |ui| {
                            ui.vertical(|ui| {
                                let well_w = ui.available_width();
                                let well_bg = if is_light_card {
                                    Color32::from_rgb(220, 215, 206)
                                } else {
                                    BG_WELL
                                };
                                let (well_rect, well_resp) = ui.allocate_exact_size(
                                    Vec2::new(well_w, 96.0),
                                    egui::Sense::click(),
                                );
                                let well_resp =
                                    well_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter()
                                    .rect_filled(well_rect, CornerRadius::same(6), well_bg);
                                if let Some(tex) = self.thumbnails.get(&preset.meta.id) {
                                    paint_texture_fitted(ui, tex, well_rect.shrink(8.0), self.thumb_dpr);
                                } else {
                                    let spinner_box = Rect::from_center_size(
                                        well_rect.center(),
                                        Vec2::splat(20.0),
                                    );
                                    ui.allocate_new_ui(
                                        egui::UiBuilder::new().max_rect(spinner_box),
                                        |ui| {
                                            paint_loading_spinner(ui, ctx, 14.0);
                                        },
                                    );
                                }

                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    let is_renaming_this =
                                        self.renaming_preset_id.as_deref()
                                            == Some(preset.meta.id.as_str());
                                    if is_renaming_this {
                                        let edit_resp = ui.add(
                                            egui::TextEdit::singleline(&mut self.rename_buffer)
                                                .hint_text("Preset name")
                                                .desired_width(142.0),
                                        );
                                        if !edit_resp.has_focus() && !edit_resp.lost_focus() {
                                            focus_text_edit_at_end(
                                                ctx,
                                                edit_resp.id,
                                                self.rename_buffer.chars().count(),
                                            );
                                        }
                                        let cancel =
                                            ctx.input(|i| i.key_pressed(egui::Key::Escape));
                                        let confirm = ctx.input(|i| i.key_pressed(egui::Key::Enter))
                                            || (edit_resp.lost_focus() && !cancel);
                                        if cancel {
                                            self.renaming_preset_id = None;
                                        } else if confirm {
                                            self.renaming_preset_id = None;
                                            rename_commit = Some((
                                                preset.meta.id.clone(),
                                                self.rename_buffer.clone(),
                                            ));
                                        }
                                    } else {
                                        let name_btn = egui::Button::new(
                                            RichText::new(&preset.meta.name)
                                                .size(13.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(4))
                                        .min_size(Vec2::new(0.0, 24.0));
                                        if ui
                                            .add(name_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(
                                                "Click to rename preset (leave blank to restore default)",
                                            )
                                            .clicked()
                                        {
                                            self.renaming_preset_id = Some(preset.meta.id.clone());
                                            self.renaming_header = false;
                                            self.rename_buffer = preset.meta.name.clone();
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let badge_label = if is_exact_match {
                                                "Active"
                                            } else if is_same_id {
                                                "Reset"
                                            } else {
                                                "Use"
                                            };
                                            let badge = egui::Button::new(
                                                RichText::new(badge_label)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(if is_exact_match {
                                                        ACCENT_INK
                                                    } else {
                                                        TEXT_PRIMARY
                                                    }),
                                            )
                                            .fill(if is_exact_match {
                                                ACCENT_FILL
                                            } else {
                                                BG_CONTROL
                                            })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if is_exact_match {
                                                    ACCENT_FILL
                                                } else {
                                                    BORDER_HAIRLINE
                                                },
                                            ))
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(Vec2::new(62.0, 26.0));

                                            let badge_resp = ui
                                                .add(badge)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            let badge_resp = if is_same_id && !is_exact_match {
                                                badge_resp.on_hover_text(
                                                    "Reset customizations back to preset default",
                                                )
                                            } else {
                                                badge_resp
                                            };

                                            if badge_resp.clicked() || well_resp.clicked() {
                                                self.config.active_theme = preset.clone();
                                                self.selected_layer_idx = None;
                                                self.mark_style_dirty(ctx, true);
                                                self.set_status(format!(
                                                    "Applied {}",
                                                    preset.meta.name
                                                ));
                                            }

                                            let code_btn = egui::Button::new(
                                                RichText::new("Code")
                                                    .size(11.0)
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .fill(BG_SURFACE)
                                            .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(Vec2::new(46.0, 26.0));
                                            if ui
                                                .add(code_btn)
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(
                                                    "View and edit this preset's TOML source code",
                                                )
                                                .clicked()
                                            {
                                                if !is_same_id {
                                                    self.config.active_theme = preset.clone();
                                                    self.selected_layer_idx = None;
                                                    self.mark_style_dirty(ctx, true);
                                                }
                                                self.code_synced_theme = None;
                                                self.tab = NavTab::Code;
                                            }

                                            if is_custom
                                                && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Remove")
                                                                .size(11.5)
                                                                .color(TEXT_SECONDARY),
                                                        )
                                                        .fill(Color32::TRANSPARENT)
                                                        .stroke(Stroke::NONE),
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    )
                                                    .clicked()
                                            {
                                                delete_id = Some(preset.meta.id.clone());
                                            }
                                        },
                                    );
                                });
                            });
                        });
                }
            });
            ui.add_space(12.0);
        }

        if let Some((rid, new_name)) = rename_commit {
            self.commit_preset_rename(ctx, &rid, &new_name);
        }

        if let Some(id) = delete_id {
            delete_user_theme(&self.paths.user_themes_dir, &id);
            self.config.preset_names.remove(&id);
            self.all_presets.retain(|p| p.meta.id != id);
            self.thumbnails.remove(&id);
            self.ipc_tx.enqueue(LiveCommand::ReloadFonts);
            self.set_status("Removed imported preset");
        }
    }
}

