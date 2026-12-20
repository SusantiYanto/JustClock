use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, Vec2};
use justclock_core::Layer;

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BG_CONTROL_HOVER, BG_HEADER, BG_SURFACE, BG_WELL,
    BORDER_ACTIVE, BORDER_HAIRLINE, BORDER_SUBTLE, STATUS_LIVE, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::layout_geom::{
    center_layer_horizontal, center_layer_vertical, copy_layer_geometry, first_selectable_layer,
    fit_canvas_to_layers, labeled_drag, layer_friendly_label, layer_logical_rect, mini_action_btn,
    offset_layer_position, paint_preview_backdrop, resize_canvas_edge, snap_layer_to_center,
};
use super::widgets::{
    focus_text_edit_at_end, paint_loading_spinner, paint_texture_fitted, toggle_chip,
};
use super::{PreviewBackdrop, SettingsApp};

impl SettingsApp {
    pub(super) fn render_preview_strip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut dragged_any = false;
        let mut click_changed = false;
        let mut reset_layout_clicked = false;
        let mut reset_selected_layer = false;
        let mut reset_canvas_clicked = false;
        let mut toggled_edit = false;
        let mut header_rename_commit: Option<String> = None;

        // Clear transient center-snap guides & canvas drag accumulator unless dragging this frame.
        if !ui.input(|i| i.pointer.primary_down()) {
            self.snap_guide_x = false;
            self.snap_guide_y = false;
            self.canvas_drag_accum = Vec2::ZERO;
        }

        // Clamp stale selection index after switching presets.
        if self
            .selected_layer_idx
            .is_some_and(|i| i >= self.config.active_theme.layers.len())
        {
            self.selected_layer_idx = None;
        }

        // Keyboard micro-nudge (Arrow = 1px, Shift+Arrow = 8px, Escape = deselect) in Edit Layout mode.
        if self.edit_layout_mode
            && !ctx.wants_keyboard_input()
            && let Some(sel) = self.selected_layer_idx
        {
            let (dx_k, dy_k, esc) = ctx.input(|i| {
                let s = if i.modifiers.shift { 8.0 } else { 1.0 };
                let mut kx = 0.0_f32;
                let mut ky = 0.0_f32;
                if i.key_pressed(egui::Key::ArrowLeft) {
                    kx -= s;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    kx += s;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    ky -= s;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    ky += s;
                }
                (kx, ky, i.key_pressed(egui::Key::Escape))
            });
            if esc {
                self.selected_layer_idx = None;
            } else if dx_k.abs() > 0.01 || dy_k.abs() > 0.01 {
                let cw = self.config.active_theme.canvas.width.max(1) as f32;
                let ch = self.config.active_theme.canvas.height.max(1) as f32;
                let mx = if self.config.active_theme.canvas.flip_x {
                    -dx_k
                } else {
                    dx_k
                };
                let my = if self.config.active_theme.canvas.flip_y {
                    -dy_k
                } else {
                    dy_k
                };
                if let Some(layer_mut) = self.config.active_theme.layers.get_mut(sel) {
                    offset_layer_position(layer_mut, mx, my, cw, ch);
                    click_changed = true;
                }
            }
        }

        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(
                1.0_f32,
                if self.edit_layout_mode {
                    BORDER_ACTIVE
                } else {
                    BORDER_HAIRLINE
                },
            ))
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::same(0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                // 1. Unified Dark Studio Header Chrome (always crisp regardless of preview backdrop).
                Frame::new()
                    .fill(BG_HEADER)
                    .corner_radius(CornerRadius {
                        nw: 10,
                        ne: 10,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(Margin::symmetric(14, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(24.0);
                            ui.spacing_mut().item_spacing.x = 8.0;

                            // Live preview status indicator dot.
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                dot_r.center(),
                                3.5,
                                if self.connected_to_clock {
                                    STATUS_LIVE
                                } else {
                                    TEXT_MUTED
                                },
                            );

                            if self.renaming_header {
                                let edit_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.rename_buffer)
                                        .hint_text("Preset name (blank = default)")
                                        .desired_width(148.0),
                                );
                                if !edit_resp.has_focus() && !edit_resp.lost_focus() {
                                    focus_text_edit_at_end(
                                        ctx,
                                        edit_resp.id,
                                        self.rename_buffer.chars().count(),
                                    );
                                }
                                let cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                                let confirm = ctx.input(|i| i.key_pressed(egui::Key::Enter))
                                    || (edit_resp.lost_focus() && !cancel);
                                if cancel {
                                    self.renaming_header = false;
                                } else if confirm {
                                    self.renaming_header = false;
                                    header_rename_commit = Some(self.rename_buffer.clone());
                                }
                            } else {
                                let name_btn = egui::Button::new(
                                    RichText::new(&self.config.active_theme.meta.name)
                                        .size(12.5)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(0.0, 22.0));
                                if ui
                                    .add(name_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(
                                        "Click to rename preset (leave blank to restore default)",
                                    )
                                    .clicked()
                                {
                                    self.renaming_header = true;
                                    self.renaming_preset_id = None;
                                    self.rename_buffer =
                                        self.config.active_theme.meta.name.clone();
                                }
                            }

                            let dim_txt = format!(
                                "{}×{}",
                                self.config.active_theme.canvas.width,
                                self.config.active_theme.canvas.height
                            );
                            Frame::new()
                                .fill(BG_WELL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(6, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(dim_txt)
                                            .size(10.5)
                                            .monospace()
                                            .color(TEXT_MUTED),
                                    );
                                });

                            let meta_txt = format!(
                                "{}%  ·  {}%",
                                (self.config.desktop.scale * 100.0).round() as u32,
                                (self.config.desktop.opacity * 100.0).round() as u32
                            );
                            ui.label(
                                RichText::new(meta_txt)
                                    .size(11.0)
                                    .monospace()
                                    .color(TEXT_SECONDARY),
                            )
                            .on_hover_text("Desktop scale · opacity");

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;

                                    let edit_btn = egui::Button::new(
                                        RichText::new(if self.edit_layout_mode {
                                            "Done"
                                        } else {
                                            "Edit Layout"
                                        })
                                        .size(11.5)
                                        .strong()
                                        .color(if self.edit_layout_mode {
                                            ACCENT_INK
                                        } else {
                                            TEXT_PRIMARY
                                        }),
                                    )
                                    .fill(if self.edit_layout_mode {
                                        ACCENT_FILL
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if self.edit_layout_mode {
                                            ACCENT_FILL
                                        } else {
                                            BORDER_HAIRLINE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(
                                        if self.edit_layout_mode { 56.0 } else { 82.0 },
                                        24.0,
                                    ));
                                    if ui
                                        .add(edit_btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(
                                            "Open interactive layout editor (drag, snap, resize, rotate, curve)",
                                        )
                                        .clicked()
                                    {
                                        self.edit_layout_mode = !self.edit_layout_mode;
                                        if self.edit_layout_mode && self.selected_layer_idx.is_none()
                                        {
                                            self.selected_layer_idx =
                                                first_selectable_layer(&self.config.active_theme);
                                        }
                                        toggled_edit = true;
                                    }

                                    if self.edit_layout_mode {
                                        let reset_btn = egui::Button::new(
                                            RichText::new("Reset")
                                                .size(11.0)
                                                .color(TEXT_SECONDARY),
                                        )
                                        .fill(BG_SURFACE)
                                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(Vec2::new(48.0, 24.0));
                                        if ui
                                            .add(reset_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(
                                                "Reset all layer positions & transforms to preset defaults",
                                            )
                                            .clicked()
                                        {
                                            reset_layout_clicked = true;
                                        }

                                        let can_redo = !self.history_redo.is_empty();
                                        let redo_btn = egui::Button::new(
                                            RichText::new("Redo").size(11.0).color(if can_redo {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_MUTED
                                            }),
                                        )
                                        .fill(BG_SURFACE)
                                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(Vec2::new(44.0, 24.0));
                                        if ui
                                            .add_enabled(can_redo, redo_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Redo (Ctrl+Y)")
                                            .clicked()
                                        {
                                            self.redo_theme(ctx);
                                        }

                                        let can_undo = !self.history_undo.is_empty();
                                        let undo_btn = egui::Button::new(
                                            RichText::new("Undo").size(11.0).color(if can_undo {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_MUTED
                                            }),
                                        )
                                        .fill(BG_SURFACE)
                                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(Vec2::new(44.0, 24.0));
                                        if ui
                                            .add_enabled(can_undo, undo_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Undo (Ctrl+Z)")
                                            .clicked()
                                        {
                                            self.undo_theme(ctx);
                                        }

                                        let snap_btn = egui::Button::new(
                                            RichText::new("Snap")
                                                .size(11.0)
                                                .color(if self.layout_snap {
                                                    STATUS_LIVE
                                                } else {
                                                    TEXT_MUTED
                                                }),
                                        )
                                        .fill(if self.layout_snap {
                                            Color32::from_rgba_unmultiplied(52, 211, 153, 22)
                                        } else {
                                            BG_SURFACE
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if self.layout_snap {
                                                Color32::from_rgba_unmultiplied(52, 211, 153, 120)
                                            } else {
                                                BORDER_HAIRLINE
                                            },
                                        ))
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(Vec2::new(46.0, 24.0));
                                        if ui
                                            .add(snap_btn)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Toggle 4px grid & center-line magnetic snap")
                                            .clicked()
                                        {
                                            self.layout_snap = !self.layout_snap;
                                        }
                                    }

                                    // Compact studio backdrop switcher (`Dark | Dusk | Light | Grid`).
                                    Frame::new()
                                        .fill(BG_WELL)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::same(2))
                                        .show(ui, |ui| {
                                            // Parent layout is right-to-left, so iterate in reverse to read `Dark | Dusk | Light | Grid` left-to-right.
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                for mode in PreviewBackdrop::ALL.into_iter().rev() {
                                                    let active = self.preview_backdrop == mode;
                                                    let btn = egui::Button::new(
                                                        RichText::new(mode.label())
                                                            .size(10.5)
                                                            .color(if active {
                                                                TEXT_PRIMARY
                                                            } else {
                                                                TEXT_MUTED
                                                            }),
                                                    )
                                                    .fill(if active {
                                                        BG_CONTROL_HOVER
                                                    } else {
                                                        Color32::TRANSPARENT
                                                    })
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(4))
                                                    .min_size(Vec2::new(36.0, 20.0));
                                                    if ui
                                                        .add(btn)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .clicked()
                                                    {
                                                        self.preview_backdrop = mode;
                                                    }
                                                }
                                            });
                                        });
                                },
                            );
                        });
                    });

                // Hairline separator between studio chrome and stage canvas.
                let (sep_r, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(sep_r, 0.0, BORDER_SUBTLE);

                // 2. Live Preview & Interactive Stage Canvas.
                let w = ui.available_width();
                let stage_h = if self.edit_layout_mode { 208.0 } else { 118.0 };
                let (stage_rect, stage_resp) =
                    ui.allocate_exact_size(Vec2::new(w, stage_h), egui::Sense::click());
                paint_preview_backdrop(ui, stage_rect, self.preview_backdrop, !self.edit_layout_mode);

                if self.is_reloading() {
                    let center_rect =
                        Rect::from_center_size(stage_rect.center(), Vec2::new(180.0, 48.0));
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                        ui.vertical_centered(|ui| {
                            paint_loading_spinner(ui, ctx, 20.0);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Reloading fonts...")
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                        });
                    });
                } else if let Some(tex) = &self.preview_tex {
                    let rel_zoom = if self.edit_layout_mode {
                        1.0
                    } else {
                        (0.90 + (self.config.desktop.scale - 1.0) * 0.10).clamp(0.72, 1.0)
                    };
                    let target = stage_rect.shrink2(Vec2::new(18.0, 8.0));
                    let scaled_box =
                        Rect::from_center_size(target.center(), target.size() * rel_zoom);
                    if let Some(img_rect) =
                        paint_texture_fitted(ui, tex, scaled_box, self.preview_dpr)
                        && self.edit_layout_mode
                    {
                        let cw = self.config.active_theme.canvas.width.max(1) as f32;
                        let ch = self.config.active_theme.canvas.height.max(1) as f32;
                        let flip_x = self.config.active_theme.canvas.flip_x;
                        let flip_y = self.config.active_theme.canvas.flip_y;
                        let sx = img_rect.width() / cw;
                        let sy = img_rect.height() / ch;
                        let mut clicked_layer = false;

                        // Interactive Canvas Frame Resize Handles (straddling the outer border so inner layers never block them).
                        let br_rect = Rect::from_center_size(
                            img_rect.right_bottom() + Vec2::new(2.0, 2.0),
                            Vec2::splat(16.0),
                        );
                        let right_rect = Rect::from_min_max(
                            Pos2::new(img_rect.right() - 3.0, img_rect.top() + 8.0),
                            Pos2::new(img_rect.right() + 10.0, img_rect.bottom() - 8.0),
                        );
                        let left_rect = Rect::from_min_max(
                            Pos2::new(img_rect.left() - 10.0, img_rect.top() + 8.0),
                            Pos2::new(img_rect.left() + 3.0, img_rect.bottom() - 8.0),
                        );
                        let bottom_rect = Rect::from_min_max(
                            Pos2::new(img_rect.left() + 8.0, img_rect.bottom() - 3.0),
                            Pos2::new(img_rect.right() - 8.0, img_rect.bottom() + 10.0),
                        );
                        let top_rect = Rect::from_min_max(
                            Pos2::new(img_rect.left() + 8.0, img_rect.top() - 10.0),
                            Pos2::new(img_rect.right() - 8.0, img_rect.top() + 3.0),
                        );

                        let br_resp = ui
                            .interact(
                                br_rect,
                                ui.id().with("canvas_resize_br"),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                            .on_hover_text("Drag to resize desktop canvas width & height");
                        let right_resp = ui
                            .interact(
                                right_rect,
                                ui.id().with("canvas_resize_r"),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                            .on_hover_text("Drag to resize desktop canvas width");
                        let left_resp = ui
                            .interact(
                                left_rect,
                                ui.id().with("canvas_resize_l"),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                            .on_hover_text("Drag to expand/trim left side of desktop canvas");
                        let bottom_resp = ui
                            .interact(
                                bottom_rect,
                                ui.id().with("canvas_resize_b"),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                            .on_hover_text("Drag to resize desktop canvas height");
                        let top_resp = ui
                            .interact(
                                top_rect,
                                ui.id().with("canvas_resize_t"),
                                egui::Sense::click_and_drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                            .on_hover_text("Drag to expand/trim top side of desktop canvas");

                        let any_canvas_start = br_resp.drag_started()
                            || right_resp.drag_started()
                            || left_resp.drag_started()
                            || bottom_resp.drag_started()
                            || top_resp.drag_started()
                            || br_resp.clicked()
                            || right_resp.clicked()
                            || left_resp.clicked()
                            || bottom_resp.clicked()
                            || top_resp.clicked();
                        if any_canvas_start {
                            self.selected_layer_idx = None;
                            self.canvas_drag_accum = Vec2::ZERO;
                            clicked_layer = true;
                        }

                        let step = if self.layout_snap { 4.0_f32 } else { 1.0_f32 };
                        let mut canvas_dragged = false;
                        if br_resp.dragged() {
                            let d = br_resp.drag_delta();
                            self.canvas_drag_accum.x += d.x / sx.max(0.05);
                            self.canvas_drag_accum.y += d.y / sy.max(0.05);
                            let sx_step = (self.canvas_drag_accum.x / step).trunc() * step;
                            let sy_step = (self.canvas_drag_accum.y / step).trunc() * step;
                            if sx_step.abs() >= 1.0 || sy_step.abs() >= 1.0 {
                                self.canvas_drag_accum.x -= sx_step;
                                self.canvas_drag_accum.y -= sy_step;
                                if resize_canvas_edge(
                                    &mut self.config.active_theme,
                                    0.0,
                                    sx_step,
                                    0.0,
                                    sy_step,
                                ) {
                                    dragged_any = true;
                                }
                            }
                            canvas_dragged = true;
                        } else if right_resp.dragged() {
                            self.canvas_drag_accum.x += right_resp.drag_delta().x / sx.max(0.05);
                            let sx_step = (self.canvas_drag_accum.x / step).trunc() * step;
                            if sx_step.abs() >= 1.0 {
                                self.canvas_drag_accum.x -= sx_step;
                                if resize_canvas_edge(
                                    &mut self.config.active_theme,
                                    0.0,
                                    sx_step,
                                    0.0,
                                    0.0,
                                ) {
                                    dragged_any = true;
                                }
                            }
                            canvas_dragged = true;
                        } else if left_resp.dragged() {
                            self.canvas_drag_accum.x += left_resp.drag_delta().x / sx.max(0.05);
                            let sx_step = (self.canvas_drag_accum.x / step).trunc() * step;
                            if sx_step.abs() >= 1.0 {
                                self.canvas_drag_accum.x -= sx_step;
                                if resize_canvas_edge(
                                    &mut self.config.active_theme,
                                    -sx_step,
                                    0.0,
                                    0.0,
                                    0.0,
                                ) {
                                    dragged_any = true;
                                }
                            }
                            canvas_dragged = true;
                        } else if bottom_resp.dragged() {
                            self.canvas_drag_accum.y += bottom_resp.drag_delta().y / sy.max(0.05);
                            let sy_step = (self.canvas_drag_accum.y / step).trunc() * step;
                            if sy_step.abs() >= 1.0 {
                                self.canvas_drag_accum.y -= sy_step;
                                if resize_canvas_edge(
                                    &mut self.config.active_theme,
                                    0.0,
                                    0.0,
                                    0.0,
                                    sy_step,
                                ) {
                                    dragged_any = true;
                                }
                            }
                            canvas_dragged = true;
                        } else if top_resp.dragged() {
                            self.canvas_drag_accum.y += top_resp.drag_delta().y / sy.max(0.05);
                            let sy_step = (self.canvas_drag_accum.y / step).trunc() * step;
                            if sy_step.abs() >= 1.0 {
                                self.canvas_drag_accum.y -= sy_step;
                                if resize_canvas_edge(
                                    &mut self.config.active_theme,
                                    0.0,
                                    0.0,
                                    -sy_step,
                                    0.0,
                                ) {
                                    dragged_any = true;
                                }
                            }
                            canvas_dragged = true;
                        }

                        let canvas_selected = self.selected_layer_idx.is_none();
                        let canvas_hovered = br_resp.hovered()
                            || right_resp.hovered()
                            || left_resp.hovered()
                            || bottom_resp.hovered()
                            || top_resp.hovered();
                        let frame_col = if canvas_dragged {
                            STATUS_LIVE
                        } else if canvas_selected || canvas_hovered {
                            if self.preview_backdrop == PreviewBackdrop::Light {
                                Color32::from_rgba_unmultiplied(16, 16, 20, 210)
                            } else {
                                Color32::from_rgba_unmultiplied(244, 244, 246, 180)
                            }
                        } else if self.preview_backdrop == PreviewBackdrop::Light {
                            Color32::from_rgba_unmultiplied(24, 24, 28, 90)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 64)
                        };
                        ui.painter().rect_stroke(
                            img_rect,
                            CornerRadius::same(4),
                            Stroke::new(
                                if canvas_selected || canvas_hovered || canvas_dragged {
                                    1.4_f32
                                } else {
                                    1.0_f32
                                },
                                frame_col,
                            ),
                            egui::StrokeKind::Outside,
                        );

                        // Crisp studio resize pills along the 4 canvas edges + bottom-right corner handle.
                        let pill_col = |active: bool| {
                            if active {
                                STATUS_LIVE
                            } else if canvas_selected {
                                ACCENT_FILL
                            } else {
                                frame_col
                            }
                        };
                        // Right & Left edge pills
                        let r_pill = Rect::from_center_size(
                            Pos2::new(img_rect.right() + 1.0, img_rect.center().y),
                            Vec2::new(3.5, 20.0),
                        );
                        ui.painter().rect_filled(
                            r_pill,
                            CornerRadius::same(2),
                            pill_col(right_resp.hovered() || right_resp.dragged()),
                        );
                        let l_pill = Rect::from_center_size(
                            Pos2::new(img_rect.left() - 1.0, img_rect.center().y),
                            Vec2::new(3.5, 20.0),
                        );
                        ui.painter().rect_filled(
                            l_pill,
                            CornerRadius::same(2),
                            pill_col(left_resp.hovered() || left_resp.dragged()),
                        );
                        // Bottom & Top edge pills
                        let b_pill = Rect::from_center_size(
                            Pos2::new(img_rect.center().x, img_rect.bottom() + 1.0),
                            Vec2::new(22.0, 3.5),
                        );
                        ui.painter().rect_filled(
                            b_pill,
                            CornerRadius::same(2),
                            pill_col(bottom_resp.hovered() || bottom_resp.dragged()),
                        );
                        let t_pill = Rect::from_center_size(
                            Pos2::new(img_rect.center().x, img_rect.top() - 1.0),
                            Vec2::new(22.0, 3.5),
                        );
                        ui.painter().rect_filled(
                            t_pill,
                            CornerRadius::same(2),
                            pill_col(top_resp.hovered() || top_resp.dragged()),
                        );
                        // Bottom-Right corner grip
                        let br_grip = Rect::from_center_size(
                            img_rect.right_bottom() + Vec2::new(1.0, 1.0),
                            Vec2::splat(7.0),
                        );
                        ui.painter().rect(
                            br_grip,
                            CornerRadius::same(2),
                            pill_col(br_resp.hovered() || br_resp.dragged()),
                            Stroke::new(1.0_f32, BG_HEADER),
                            egui::StrokeKind::Outside,
                        );

                        if canvas_selected || canvas_hovered || canvas_dragged {
                            let badge = format!(
                                "Canvas · {}×{}",
                                self.config.active_theme.canvas.width,
                                self.config.active_theme.canvas.height
                            );
                            let galley = ui.painter().layout_no_wrap(
                                badge,
                                egui::FontId::monospace(10.0),
                                ACCENT_INK,
                            );
                            let bsz = galley.size() + Vec2::new(8.0, 3.0);
                            let bmin = Pos2::new(
                                img_rect
                                    .left()
                                    .clamp(stage_rect.left() + 4.0, stage_rect.right() - bsz.x - 4.0),
                                (img_rect.top() - bsz.y - 4.0).max(stage_rect.top() + 3.0),
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(bmin, bsz),
                                CornerRadius::same(3),
                                if canvas_dragged { STATUS_LIVE } else { ACCENT_FILL },
                            );
                            ui.painter()
                                .galley(bmin + Vec2::new(4.0, 1.5), galley, ACCENT_INK);
                        }

                        // Active smart center-alignment magnetic guide lines.
                        if self.snap_guide_x {
                            ui.painter().line_segment(
                                [
                                    Pos2::new(img_rect.center().x, img_rect.top() - 6.0),
                                    Pos2::new(img_rect.center().x, img_rect.bottom() + 6.0),
                                ],
                                Stroke::new(1.0_f32, STATUS_LIVE),
                            );
                        }
                        if self.snap_guide_y {
                            ui.painter().line_segment(
                                [
                                    Pos2::new(img_rect.left() - 6.0, img_rect.center().y),
                                    Pos2::new(img_rect.right() + 6.0, img_rect.center().y),
                                ],
                                Stroke::new(1.0_f32, STATUS_LIVE),
                            );
                        }

                        for idx in 0..self.config.active_theme.layers.len() {
                            let Some(layer_ref) = self.config.active_theme.layers.get(idx) else {
                                continue;
                            };
                            if !layer_ref.visible() {
                                continue;
                            }
                            if let Layer::Shape(s) = layer_ref
                                && (justclock_core::is_background_shape(s) || s.id == "ca_dome")
                            {
                                continue;
                            }

                            let (lx, ly, lw, lh) =
                                layer_logical_rect(layer_ref, cw, ch, flip_x, flip_y);
                            let raw_rect = Rect::from_min_size(
                                img_rect.min + Vec2::new(lx * sx, ly * sy),
                                Vec2::new((lw * sx).max(24.0), (lh * sy).max(18.0)),
                            );
                            let hit_rect = raw_rect.intersect(img_rect.expand(4.0));
                            if hit_rect.width() < 8.0 || hit_rect.height() < 8.0 {
                                continue;
                            }

                            let resp = ui
                                .interact(
                                    hit_rect,
                                    ui.id().with(("layout_drag_layer", idx)),
                                    egui::Sense::click_and_drag(),
                                )
                                .on_hover_cursor(if ui.input(|i| i.pointer.primary_down()) {
                                    egui::CursorIcon::Grabbing
                                } else {
                                    egui::CursorIcon::Grab
                                });

                            let is_sel = self.selected_layer_idx == Some(idx);
                            let active_vis = resp.hovered() || resp.dragged() || is_sel;
                            let stroke_col = if resp.dragged() || is_sel {
                                STATUS_LIVE
                            } else if resp.hovered() {
                                Color32::from_rgba_unmultiplied(244, 244, 246, 220)
                            } else {
                                Color32::from_rgba_unmultiplied(244, 244, 246, 46)
                            };
                            ui.painter().rect_stroke(
                                hit_rect,
                                CornerRadius::same(4),
                                Stroke::new(if active_vis { 1.4_f32 } else { 1.0_f32 }, stroke_col),
                                egui::StrokeKind::Inside,
                            );

                            // Pro Figma-style 4 corner selection anchors on the active layer.
                            if is_sel || resp.dragged() {
                                let hs = Vec2::splat(5.0);
                                for corner in [
                                    hit_rect.left_top(),
                                    hit_rect.right_top(),
                                    hit_rect.left_bottom(),
                                    hit_rect.right_bottom(),
                                ] {
                                    let hr = Rect::from_center_size(corner, hs);
                                    ui.painter().rect(
                                        hr,
                                        CornerRadius::same(1),
                                        ACCENT_FILL,
                                        Stroke::new(1.0_f32, STATUS_LIVE),
                                        egui::StrokeKind::Outside,
                                    );
                                }
                            }

                            if active_vis {
                                let label = layer_friendly_label(layer_ref);
                                let galley = ui.painter().layout_no_wrap(
                                    label.to_owned(),
                                    egui::FontId::proportional(10.0),
                                    ACCENT_INK,
                                );
                                let tag_sz = galley.size() + Vec2::new(8.0, 3.0);
                                let tag_min = Pos2::new(
                                    hit_rect
                                        .left()
                                        .clamp(stage_rect.left() + 4.0, stage_rect.right() - tag_sz.x - 4.0),
                                    (hit_rect.top() - tag_sz.y - 3.0).max(stage_rect.top() + 3.0),
                                );
                                let tag_rect = Rect::from_min_size(tag_min, tag_sz);
                                ui.painter().rect_filled(
                                    tag_rect,
                                    CornerRadius::same(3),
                                    if resp.dragged() || is_sel {
                                        STATUS_LIVE
                                    } else {
                                        ACCENT_FILL
                                    },
                                );
                                ui.painter().galley(
                                    tag_min + Vec2::new(4.0, 1.5),
                                    galley,
                                    ACCENT_INK,
                                );
                            }

                            if resp.clicked() || resp.drag_started() {
                                self.selected_layer_idx = Some(idx);
                                clicked_layer = true;
                            }
                            if resp.dragged() {
                                let delta = resp.drag_delta();
                                let mut dx = delta.x / sx.max(0.05);
                                let mut dy = delta.y / sy.max(0.05);
                                if flip_x {
                                    dx = -dx;
                                }
                                if flip_y {
                                    dy = -dy;
                                }
                                if let Some(layer_mut) =
                                    self.config.active_theme.layers.get_mut(idx)
                                {
                                    offset_layer_position(layer_mut, dx, dy, cw, ch);
                                    if self.layout_snap {
                                        let (gx, gy) = snap_layer_to_center(layer_mut, cw, ch);
                                        self.snap_guide_x = gx;
                                        self.snap_guide_y = gy;
                                    } else {
                                        self.snap_guide_x = false;
                                        self.snap_guide_y = false;
                                    }
                                    dragged_any = true;
                                }
                            }
                        }

                        if stage_resp.clicked() && !clicked_layer {
                            self.selected_layer_idx = None;
                        }
                    }
                }

                // 3. Pro Layer Strip & Selected-Layer Inspector (shown only in Edit Layout mode).
                if self.edit_layout_mode {
                    let (sep2, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 1.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(sep2, 0.0, BORDER_SUBTLE);

                    Frame::new()
                        .fill(BG_HEADER)
                        .corner_radius(CornerRadius {
                            nw: 0,
                            ne: 0,
                            sw: 10,
                            se: 10,
                        })
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            // Layer selector chip strip (`Canvas` + every layer, 1-click selectable).
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);

                                let canvas_sel = self.selected_layer_idx.is_none();
                                let canvas_btn = egui::Button::new(
                                    RichText::new(format!(
                                        "Canvas {}×{}",
                                        self.config.active_theme.canvas.width,
                                        self.config.active_theme.canvas.height
                                    ))
                                    .size(11.0)
                                    .color(if canvas_sel {
                                        ACCENT_INK
                                    } else {
                                        TEXT_PRIMARY
                                    }),
                                )
                                .fill(if canvas_sel { ACCENT_FILL } else { BG_WELL })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if canvas_sel {
                                        ACCENT_FILL
                                    } else {
                                        BORDER_HAIRLINE
                                    },
                                ))
                                .corner_radius(CornerRadius::same(5))
                                .min_size(Vec2::new(0.0, 22.0));
                                if ui
                                    .add(canvas_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Edit desktop bounding box size & padding")
                                    .clicked()
                                {
                                    self.selected_layer_idx = None;
                                }

                                ui.label(RichText::new("·").size(11.0).color(TEXT_MUTED));

                                for idx in 0..self.config.active_theme.layers.len() {
                                    let Some(layer) = self.config.active_theme.layers.get(idx)
                                    else {
                                        continue;
                                    };
                                    let selected = self.selected_layer_idx == Some(idx);
                                    let vis = layer.visible();
                                    let name = layer_friendly_label(layer);
                                    let chip_label = if vis {
                                        name.to_owned()
                                    } else {
                                        format!("{name} (off)")
                                    };
                                    let btn = egui::Button::new(
                                        RichText::new(chip_label).size(11.0).color(if selected {
                                            ACCENT_INK
                                        } else if vis {
                                            TEXT_PRIMARY
                                        } else {
                                            TEXT_MUTED
                                        }),
                                    )
                                    .fill(if selected {
                                        ACCENT_FILL
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if selected {
                                            ACCENT_FILL
                                        } else {
                                            BORDER_HAIRLINE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(5))
                                    .min_size(Vec2::new(0.0, 22.0));
                                    if ui
                                        .add(btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.selected_layer_idx = Some(idx);
                                    }
                                }
                            });

                            ui.add_space(6.0);

                            // Selected Layer Inspector Bar (X, Y, Size/W/H, Rot, Arc, Opacity, Center H/V, Visible).
                            let cw = self.config.active_theme.canvas.width.max(1) as f32;
                            let ch = self.config.active_theme.canvas.height.max(1) as f32;
                            if let Some(sel) = self.selected_layer_idx
                                && let Some(layer) = self.config.active_theme.layers.get_mut(sel)
                            {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);

                                    let mut vis = layer.visible();
                                    if toggle_chip(ui, vis, if vis { "Visible" } else { "Hidden" })
                                    {
                                        vis = !vis;
                                        layer.set_visible(vis);
                                        click_changed = true;
                                    }

                                    let mut inspector_drag = false;
                                    match layer {
                                        Layer::Text(t) => {
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "X",
                                                &mut t.x,
                                                0.5,
                                                -cw..=cw,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Y",
                                                &mut t.y,
                                                0.5,
                                                -ch..=ch,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Size",
                                                &mut t.size,
                                                0.5,
                                                8.0..=240.0,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Rot",
                                                &mut t.rotation_deg,
                                                1.0,
                                                -180.0..=180.0,
                                                "°",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Arc",
                                                &mut t.arc_radius,
                                                2.0,
                                                -420.0..=420.0,
                                                "",
                                            );
                                            let mut op = (t.opacity * 100.0).round();
                                            if labeled_drag(ui, "Op", &mut op, 1.0, 5.0..=100.0, "%")
                                            {
                                                t.opacity = (op / 100.0).clamp(0.05, 1.0);
                                                inspector_drag = true;
                                            }
                                        }
                                        Layer::Shape(s) => {
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "X",
                                                &mut s.x,
                                                0.5,
                                                -cw..=cw,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Y",
                                                &mut s.y,
                                                0.5,
                                                -ch..=ch,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "W",
                                                &mut s.w,
                                                0.5,
                                                1.0..=1200.0,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "H",
                                                &mut s.h,
                                                0.5,
                                                1.0..=1200.0,
                                                " px",
                                            );
                                            inspector_drag |= labeled_drag(
                                                ui,
                                                "Rot",
                                                &mut s.rotation_deg,
                                                1.0,
                                                -180.0..=180.0,
                                                "°",
                                            );
                                            let mut op = (s.opacity * 100.0).round();
                                            if labeled_drag(ui, "Op", &mut op, 1.0, 5.0..=100.0, "%")
                                            {
                                                s.opacity = (op / 100.0).clamp(0.05, 1.0);
                                                inspector_drag = true;
                                            }
                                        }
                                        Layer::FlipCard(f) => {
                                            inspector_drag |= labeled_drag(ui, "X", &mut f.x, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "Y", &mut f.y, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "Size", &mut f.size, 0.5, 16.0..=220.0, " px");
                                            inspector_drag |= labeled_drag(ui, "W", &mut f.w, 0.5, 32.0..=400.0, " px");
                                            inspector_drag |= labeled_drag(ui, "H", &mut f.h, 0.5, 32.0..=400.0, " px");
                                        }
                                        Layer::Analog(a) => {
                                            inspector_drag |= labeled_drag(ui, "CX", &mut a.cx, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "CY", &mut a.cy, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "R", &mut a.radius, 0.5, 24.0..=300.0, " px");
                                        }
                                        Layer::DotMatrix(d) => {
                                            inspector_drag |= labeled_drag(ui, "X", &mut d.x, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "Y", &mut d.y, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "Scale", &mut d.dot_spacing, 0.25, 4.0..=48.0, " px");
                                        }
                                        Layer::Progress(p) => {
                                            inspector_drag |= labeled_drag(ui, "X", &mut p.x, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "Y", &mut p.y, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "W", &mut p.w, 0.5, 16.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "H", &mut p.h, 0.5, 2.0..=ch, " px");
                                        }
                                        Layer::CalendarStrip(c) => {
                                            inspector_drag |= labeled_drag(ui, "X", &mut c.x, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "Y", &mut c.y, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "W", &mut c.w, 0.5, 36.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "H", &mut c.h, 0.5, 120.0..=ch, " px");
                                        }
                                        Layer::Barcode(b) => {
                                            inspector_drag |= labeled_drag(ui, "X", &mut b.x, 0.5, 0.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "Y", &mut b.y, 0.5, 0.0..=ch, " px");
                                            inspector_drag |= labeled_drag(ui, "W", &mut b.w, 0.5, 60.0..=cw, " px");
                                            inspector_drag |= labeled_drag(ui, "H", &mut b.h, 0.5, 24.0..=ch, " px");
                                        }
                                    }
                                    if inspector_drag {
                                        dragged_any = true;
                                    }

                                    // Quick Center H / Center V / Reset Layer actions.
                                    if mini_action_btn(ui, "Center H", "Align layer to horizontal center") {
                                        center_layer_horizontal(layer, cw);
                                        click_changed = true;
                                    }
                                    if mini_action_btn(ui, "Center V", "Align layer to vertical center") {
                                        center_layer_vertical(layer, ch);
                                        click_changed = true;
                                    }
                                    if mini_action_btn(ui, "Reset Layer", "Restore this layer's default geometry") {
                                        reset_selected_layer = true;
                                    }
                                });
                            } else {
                                // Canvas Inspector Bar: edit desktop bounding box (W, H, Pad, Fit Content, Reset Canvas).
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);

                                    let mut w_val = self.config.active_theme.canvas.width as f32;
                                    if labeled_drag(ui, "W", &mut w_val, 2.0, 120.0..=1600.0, " px")
                                    {
                                        self.config.active_theme.canvas.width =
                                            w_val.round().clamp(120.0, 1600.0) as u32;
                                        dragged_any = true;
                                    }
                                    let mut h_val = self.config.active_theme.canvas.height as f32;
                                    if labeled_drag(ui, "H", &mut h_val, 2.0, 80.0..=1200.0, " px")
                                    {
                                        self.config.active_theme.canvas.height =
                                            h_val.round().clamp(80.0, 1200.0) as u32;
                                        dragged_any = true;
                                    }
                                    let mut pad_val =
                                        self.config.active_theme.canvas.padding as f32;
                                    if labeled_drag(ui, "Pad", &mut pad_val, 1.0, 0.0..=64.0, " px")
                                    {
                                        self.config.active_theme.canvas.padding =
                                            pad_val.round().clamp(0.0, 64.0) as u32;
                                        dragged_any = true;
                                    }

                                    if mini_action_btn(
                                        ui,
                                        "Fit Content",
                                        "Auto-size desktop canvas around all visible layers",
                                    ) {
                                        fit_canvas_to_layers(&mut self.config.active_theme);
                                        click_changed = true;
                                        self.set_status("Canvas fitted to layers");
                                    }
                                    if mini_action_btn(
                                        ui,
                                        "Reset Canvas",
                                        "Restore preset's default canvas width, height & padding",
                                    ) {
                                        reset_canvas_clicked = true;
                                    }

                                    ui.label(
                                        RichText::new("Drag outer frame edges to resize")
                                            .size(10.5)
                                            .color(TEXT_MUTED),
                                    );
                                });
                            }
                        });
                }
            });

        if let Some(new_name) = header_rename_commit {
            let active_id = self.config.active_theme.meta.id.clone();
            self.commit_preset_rename(ctx, &active_id, &new_name);
        }
        if toggled_edit {
            self.preview_dirty = true;
            self.force_preview_now = true;
            ctx.request_repaint();
        }
        if reset_layout_clicked {
            let active_id = self.config.active_theme.meta.id.clone();
            if let Some(orig) = self
                .all_presets
                .iter()
                .find(|p| p.meta.id == active_id)
                .cloned()
            {
                self.config.active_theme.canvas.width = orig.canvas.width;
                self.config.active_theme.canvas.height = orig.canvas.height;
                self.config.active_theme.canvas.padding = orig.canvas.padding;
                for layer in &mut self.config.active_theme.layers {
                    if let Some(src) = orig.layers.iter().find(|o| o.id() == layer.id()) {
                        copy_layer_geometry(layer, src);
                    }
                }
                self.mark_style_dirty(ctx, true);
                self.set_status("Layout & canvas reset to defaults");
            }
        } else if reset_canvas_clicked {
            let active_id = self.config.active_theme.meta.id.clone();
            if let Some(orig) = self
                .all_presets
                .iter()
                .find(|p| p.meta.id == active_id)
                .cloned()
            {
                self.config.active_theme.canvas.width = orig.canvas.width;
                self.config.active_theme.canvas.height = orig.canvas.height;
                self.config.active_theme.canvas.padding = orig.canvas.padding;
                self.mark_style_dirty(ctx, true);
                self.set_status("Canvas size reset");
            }
        } else if reset_selected_layer
            && let Some(sel) = self.selected_layer_idx
        {
            let active_id = self.config.active_theme.meta.id.clone();
            if let Some(orig) = self
                .all_presets
                .iter()
                .find(|p| p.meta.id == active_id)
                .cloned()
                && let Some(layer) = self.config.active_theme.layers.get_mut(sel)
                && let Some(src) = orig.layers.iter().find(|o| o.id() == layer.id())
            {
                copy_layer_geometry(layer, src);
                self.mark_style_dirty(ctx, true);
                self.set_status("Layer geometry reset");
            }
        } else if click_changed {
            self.mark_style_dirty(ctx, true);
        } else if dragged_any {
            self.mark_style_dirty(ctx, false);
        }
    }
}

