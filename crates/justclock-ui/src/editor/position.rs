use egui::{CornerRadius, RichText, Stroke, Vec2};
use justclock_core::{ScreenAnchor, ZOrderMode};

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BORDER_HAIRLINE, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::widgets::{
    behavior_toggle_row, row_divider, section_card, segmented_control, setting_row_compact,
};
use super::SettingsApp;

impl SettingsApp {
    pub(super) fn ui_position_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut pos_click = false;
        let mut pos_drag = false;
        let mut desktop_changed = false;

        ui.spacing_mut().item_spacing.x = 12.0;
        ui.columns(2, |cols| {
            section_card(&mut cols[0], "Screen Position", Some(368.0), |ui| {
                let d = &mut self.config.desktop;
                let labels = [
                    ["Top Left", "Top", "Top Right"],
                    ["Left", "Center", "Right"],
                    ["Bottom Left", "Bottom", "Bottom Right"],
                ];
                let avail_w = ui.available_width();
                let btn_w = ((avail_w - 12.0) / 3.0).max(80.0);
                for (r_idx, row) in ScreenAnchor::all_grid().into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (c_idx, anchor) in row.into_iter().enumerate() {
                            let active = d.anchor == anchor;
                            let btn = egui::Button::new(
                                RichText::new(labels[r_idx][c_idx])
                                    .size(12.0)
                                    .strong()
                                    .color(if active { ACCENT_INK } else { TEXT_PRIMARY }),
                            )
                            .fill(if active { ACCENT_FILL } else { BG_CONTROL })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    ACCENT_FILL
                                } else {
                                    BORDER_HAIRLINE
                                },
                            ))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(btn_w, 34.0));
                            if ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                d.anchor = anchor;
                                d.offset_x = 0;
                                d.offset_y = 0;
                                pos_click = true;
                            }
                        }
                    });
                    if r_idx < 2 {
                        ui.add_space(4.0);
                    }
                }

                ui.add_space(16.0);
                row_divider(ui);
                ui.add_space(16.0);

                // Stretch Offset X / Y sliders flush with the 3x3 anchor grid above.
                let slider_w = (avail_w - 72.0 - 74.0).max(120.0);
                setting_row_compact(ui, "Offset X", |ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    pos_drag |= ui
                        .add(egui::Slider::new(&mut d.offset_x, -1200..=1200).suffix(" px"))
                        .changed();
                });
                ui.add_space(10.0);
                setting_row_compact(ui, "Offset Y", |ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    pos_drag |= ui
                        .add(egui::Slider::new(&mut d.offset_y, -800..=800).suffix(" px"))
                        .changed();
                });
            });

            section_card(&mut cols[1], "Desktop & Behavior", Some(368.0), |ui| {
                let d = &mut self.config.desktop;

                ui.label(RichText::new("Window Layer").size(12.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                let seg_item_w = ((ui.available_width() - 16.0) / 3.0).max(80.0);
                if let Some(next_mode) = segmented_control(
                    ui,
                    d.z_order,
                    &[
                        (ZOrderMode::Desktop, "Desktop"),
                        (ZOrderMode::Normal, "Normal"),
                        (ZOrderMode::AlwaysOnTop, "Always on Top"),
                    ],
                    seg_item_w,
                ) {
                    d.z_order = next_mode;
                    desktop_changed = true;
                }

                if self.monitors.len() > 1 {
                    ui.add_space(12.0);
                    setting_row_compact(ui, "Display", |ui| {
                        egui::ComboBox::from_id_salt("monitor_combo")
                            .selected_text(
                                self.monitors
                                    .get(d.monitor_index)
                                    .cloned()
                                    .unwrap_or_else(|| "Primary".into()),
                            )
                            .width((ui.available_width() - 8.0).max(160.0))
                            .show_ui(ui, |ui| {
                                for (idx, name) in self.monitors.iter().enumerate() {
                                    if ui
                                        .selectable_value(&mut d.monitor_index, idx, name)
                                        .changed()
                                    {
                                        desktop_changed = true;
                                    }
                                }
                            });
                    });
                }

                ui.add_space(12.0);
                row_divider(ui);
                ui.add_space(10.0);

                desktop_changed |= behavior_toggle_row(
                    ui,
                    "Lock Position",
                    "Ignore clicks on the desktop clock",
                    &mut d.locked,
                );
                ui.add_space(8.0);
                row_divider(ui);
                ui.add_space(8.0);
                desktop_changed |= behavior_toggle_row(
                    ui,
                    "Show Clock",
                    "Display clock overlay on screen",
                    &mut d.visible,
                );
                ui.add_space(8.0);
                row_divider(ui);
                ui.add_space(8.0);
                let autostart_label = if cfg!(windows) {
                    "Start with Windows"
                } else {
                    "Start at Login"
                };
                desktop_changed |= behavior_toggle_row(
                    ui,
                    autostart_label,
                    "Launch automatically at sign-in",
                    &mut d.start_with_windows,
                );
                ui.add_space(8.0);
                row_divider(ui);
                ui.add_space(8.0);
                desktop_changed |= behavior_toggle_row(
                    ui,
                    "Hide in Fullscreen",
                    "Pause overlay during games or videos",
                    &mut d.hide_on_fullscreen,
                );
            });
        });

        if pos_click {
            self.mark_position_dirty(ctx, true);
        } else if pos_drag {
            self.mark_position_dirty(ctx, false);
        }
        if desktop_changed {
            self.mark_desktop_dirty(ctx);
        }
    }
}

