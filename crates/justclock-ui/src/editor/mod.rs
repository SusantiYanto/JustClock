mod appearance;
mod code;
mod designs;
mod layout_geom;
mod position;
mod preview;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use justclock_core::{
    AppConfig, AppPaths, Locale, ScreenAnchor, Theme, TimeSnapshot, ZOrderMode, builtin_presets,
    load_user_themes, save_user_theme,
};
use justclock_render::ClockRenderer;
use serde::{Deserialize, Serialize};

use crate::style::{
    ACCENT_FILL, ACCENT_INK, BG_CONTROL, BG_HEADER, BG_WINDOW, BORDER_HAIRLINE, STATUS_LIVE,
    TEXT_PRIMARY, TEXT_SECONDARY, app_window_icon, apply_studio_theme,
};

use self::widgets::{paint_loading_spinner, pixmap_to_color_image};

/// Granular IPC messages so editing style/desktop never overwrites a dragged desktop position.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum LiveCommand {
    ApplyStyle {
        theme: Box<Theme>,
        scale: f32,
        opacity: f32,
        locale: Locale,
    },
    ApplyDesktop {
        z_order: ZOrderMode,
        locked: bool,
        visible: bool,
        monitor_index: usize,
        start_with_windows: bool,
        hide_on_fullscreen: bool,
    },
    ApplyPosition {
        anchor: ScreenAnchor,
        offset_x: i32,
        offset_y: i32,
    },
    RenamePreset {
        id: String,
        name: String,
    },
    ReloadFonts,
}

/// Host callbacks supplied by `justclock-app` so `justclock-ui` remains OS-agnostic.
pub struct EditorHost {
    pub connected_to_clock: bool,
    pub initial_tab: Option<String>,
    pub monitors: Vec<String>,
    pub on_live_command: Box<dyn Fn(LiveCommand) -> bool + Send + 'static>,
    pub on_open_folder: Box<dyn Fn(&std::path::Path)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum NavTab {
    Designs,
    Appearance,
    Position,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewBackdrop {
    Dark,
    Dusk,
    Light,
    Grid,
}

impl PreviewBackdrop {
    const ALL: [Self; 4] = [Self::Dark, Self::Dusk, Self::Light, Self::Grid];

    const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Dusk => "Dusk",
            Self::Light => "Light",
            Self::Grid => "Grid",
        }
    }
}

impl NavTab {
    const fn label(self) -> &'static str {
        match self {
            Self::Designs => "Designs",
            Self::Appearance => "Appearance",
            Self::Position => "Position",
            Self::Code => "Code",
        }
    }

    const fn all() -> [Self; 4] {
        [Self::Designs, Self::Appearance, Self::Position, Self::Code]
    }
}

/// Background coalescing IPC sender so rapid slider drags never block the UI thread,
/// while reporting live busy/connection state for instant spinner feedback when needed.
struct AsyncIpcSender {
    state: Arc<(Mutex<IpcQueueState>, Condvar)>,
    busy: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct IpcQueueState {
    latest_style: Option<LiveCommand>,
    latest_desktop: Option<LiveCommand>,
    latest_position: Option<LiveCommand>,
    pending_renames: Vec<LiveCommand>,
    reload_fonts: bool,
    shutdown: bool,
}

impl AsyncIpcSender {
    fn spawn(
        initial_connected: bool,
        callback: Box<dyn Fn(LiveCommand) -> bool + Send + 'static>,
    ) -> Self {
        let state = Arc::new((
            Mutex::new(IpcQueueState {
                latest_style: None,
                latest_desktop: None,
                latest_position: None,
                pending_renames: Vec::new(),
                reload_fonts: false,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let busy = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(initial_connected));
        let worker_state = Arc::clone(&state);
        let worker_busy = Arc::clone(&busy);
        let worker_connected = Arc::clone(&connected);
        let handle = std::thread::Builder::new()
            .name("justclock-ipc-tx".into())
            .spawn(move || {
                loop {
                    let (style, desktop, pos, renames, reload, done) = {
                        let Ok(mut guard) = worker_state.0.lock() else {
                            break;
                        };
                        while guard.latest_style.is_none()
                            && guard.latest_desktop.is_none()
                            && guard.latest_position.is_none()
                            && guard.pending_renames.is_empty()
                            && !guard.reload_fonts
                            && !guard.shutdown
                        {
                            worker_busy.store(false, Ordering::Release);
                            let Ok(g) = worker_state.1.wait(guard) else {
                                return;
                            };
                            guard = g;
                        }
                        let st = guard.latest_style.take();
                        let dk = guard.latest_desktop.take();
                        let ps = guard.latest_position.take();
                        let rn = std::mem::take(&mut guard.pending_renames);
                        let rf = std::mem::take(&mut guard.reload_fonts);
                        let shutdown = guard.shutdown;
                        (st, dk, ps, rn, rf, shutdown)
                    };

                    let mut any_sent = false;
                    let mut last_ok = worker_connected.load(Ordering::Acquire);
                    if reload {
                        last_ok = callback(LiveCommand::ReloadFonts);
                        any_sent = true;
                    }
                    for cmd in renames {
                        last_ok = callback(cmd);
                        any_sent = true;
                    }
                    if let Some(cmd) = style {
                        last_ok = callback(cmd);
                        any_sent = true;
                    }
                    if let Some(cmd) = desktop {
                        last_ok = callback(cmd);
                        any_sent = true;
                    }
                    if let Some(cmd) = pos {
                        last_ok = callback(cmd);
                        any_sent = true;
                    }
                    if any_sent {
                        worker_connected.store(last_ok, Ordering::Release);
                    }
                    if done {
                        worker_busy.store(false, Ordering::Release);
                        break;
                    }
                }
            })
            .ok();
        Self {
            state,
            busy,
            connected,
            handle,
        }
    }

    fn enqueue(&self, cmd: LiveCommand) {
        if let Ok(mut guard) = self.state.0.lock() {
            self.busy.store(true, Ordering::Release);
            match cmd {
                LiveCommand::ApplyStyle { .. } => guard.latest_style = Some(cmd),
                LiveCommand::ApplyDesktop { .. } => guard.latest_desktop = Some(cmd),
                LiveCommand::ApplyPosition { .. } => guard.latest_position = Some(cmd),
                LiveCommand::RenamePreset { .. } => guard.pending_renames.push(cmd),
                LiveCommand::ReloadFonts => guard.reload_fonts = true,
            }
            self.state.1.notify_one();
        }
    }

    fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
}

impl Drop for AsyncIpcSender {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.shutdown = true;
            self.state.1.notify_one();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub fn run_settings_editor(
    config: AppConfig,
    paths: AppPaths,
    host: EditorHost,
) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("JustClock — Settings")
            .with_icon(app_window_icon())
            .with_inner_size([880.0, 680.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "JustClock",
        options,
        Box::new(move |cc| {
            apply_studio_theme(&cc.egui_ctx);
            Ok(Box::new(SettingsApp::new(config, paths, host)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe failed: {e}"))
}

struct SettingsApp {
    config: AppConfig,
    paths: AppPaths,
    connected_to_clock: bool,
    monitors: Vec<String>,
    on_open_folder: Box<dyn Fn(&std::path::Path)>,
    ipc_tx: AsyncIpcSender,
    tab: NavTab,
    renderer: Option<ClockRenderer>,
    font_families: Vec<String>,
    font_search: String,
    design_search: String,
    builtin_ids: HashSet<String>,
    builtin_default_names: HashMap<String, String>,
    all_presets: Vec<Theme>,
    renaming_preset_id: Option<String>,
    renaming_header: bool,
    rename_buffer: String,
    thumbnails: HashMap<String, TextureHandle>,
    next_thumb_idx: usize,
    loading_started_at: Instant,
    reloading_until: Option<Instant>,
    sync_started_at: Option<Instant>,
    preview_tex: Option<TextureHandle>,
    preview_dpr: f32,
    thumb_dpr: f32,
    preview_dirty: bool,
    force_preview_now: bool,
    last_preview_render: Instant,
    last_time_key: (u32, u32, u32),
    dirty_style: bool,
    dirty_desktop: bool,
    dirty_position: bool,
    force_ipc_now: bool,
    last_ipc_push: Instant,
    status_note: Option<(String, Instant)>,
    code_buffer: String,
    code_synced_theme: Option<Theme>,
    code_error: Option<String>,
    code_dirty: bool,
    code_live_apply: bool,
    edit_layout_mode: bool,
    selected_layer_idx: Option<usize>,
    preview_backdrop: PreviewBackdrop,
    layout_snap: bool,
    snap_guide_x: bool,
    snap_guide_y: bool,
    canvas_drag_accum: Vec2,
    last_config_poll: Instant,
    last_config_mtime: Option<std::time::SystemTime>,
    history_undo: Vec<Theme>,
    history_redo: Vec<Theme>,
    last_committed_theme: Theme,
}

impl SettingsApp {
    fn new(config: AppConfig, paths: AppPaths, host: EditorHost) -> Self {
        let builtins = builtin_presets();
        let builtin_ids: HashSet<String> = builtins.iter().map(|p| p.meta.id.clone()).collect();
        let builtin_default_names: HashMap<String, String> = builtins
            .iter()
            .map(|p| (p.meta.id.clone(), p.meta.name.clone()))
            .collect();
        let mut all_presets = builtins;
        for custom in load_user_themes(&paths.user_themes_dir) {
            if !all_presets.iter().any(|p| p.meta.id == custom.meta.id) {
                all_presets.push(custom);
            }
        }
        for preset in &mut all_presets {
            let resolved = config
                .display_preset_name(&preset.meta.id, &preset.meta.name)
                .to_owned();
            preset.meta.name = resolved;
        }
        let ipc_tx = AsyncIpcSender::spawn(host.connected_to_clock, host.on_live_command);

        let initial_tab = match host.initial_tab.as_deref() {
            Some("appearance") => NavTab::Appearance,
            Some("position") => NavTab::Position,
            Some("code") => NavTab::Code,
            _ => NavTab::Designs,
        };
        let initial_code = config.active_theme.to_toml().unwrap_or_default();
        let initial_synced = Some(config.active_theme.clone());
        let initial_committed = config.active_theme.clone();
        let initial_mtime = std::fs::metadata(&paths.config_file)
            .ok()
            .and_then(|m| m.modified().ok());

        Self {
            config,
            paths,
            connected_to_clock: host.connected_to_clock,
            monitors: host.monitors,
            on_open_folder: host.on_open_folder,
            ipc_tx,
            tab: initial_tab,
            renderer: None,
            font_families: Vec::new(),
            font_search: String::new(),
            design_search: String::new(),
            builtin_ids,
            builtin_default_names,
            all_presets,
            renaming_preset_id: None,
            renaming_header: false,
            rename_buffer: String::new(),
            thumbnails: HashMap::new(),
            next_thumb_idx: 0,
            loading_started_at: Instant::now(),
            reloading_until: None,
            sync_started_at: None,
            preview_tex: None,
            preview_dpr: 2.0,
            thumb_dpr: 2.0,
            preview_dirty: true,
            force_preview_now: true,
            last_preview_render: Instant::now() - Duration::from_secs(1),
            last_time_key: (99, 99, 99),
            dirty_style: false,
            dirty_desktop: false,
            dirty_position: false,
            force_ipc_now: false,
            last_ipc_push: Instant::now() - Duration::from_secs(1),
            status_note: None,
            code_buffer: initial_code,
            code_synced_theme: initial_synced,
            code_error: None,
            code_dirty: false,
            code_live_apply: true,
            edit_layout_mode: false,
            selected_layer_idx: None,
            preview_backdrop: PreviewBackdrop::Dark,
            layout_snap: true,
            snap_guide_x: false,
            snap_guide_y: false,
            canvas_drag_accum: Vec2::ZERO,
            last_config_poll: Instant::now(),
            last_config_mtime: initial_mtime,
            history_undo: Vec::new(),
            history_redo: Vec::new(),
            last_committed_theme: initial_committed,
        }
    }

    fn is_initial_loading(&self) -> bool {
        self.renderer.is_none()
    }

    /// Renames any built-in or custom preset (persisting in `config.preset_names` and user `.toml`
    /// if custom), and pushes live updates to the overlay & System Tray immediately.
    pub(super) fn commit_preset_rename(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        raw_name: &str,
    ) {
        let trimmed = raw_name.trim();
        let is_builtin = self.builtin_ids.contains(id);
        let default_name = self.builtin_default_names.get(id).cloned();

        // For custom presets, ignore an empty rename rather than blanking the preset title.
        if !is_builtin && trimmed.is_empty() {
            return;
        }

        self.config
            .set_preset_name(id, trimmed, default_name.as_deref());

        let final_name = self
            .config
            .display_preset_name(
                id,
                default_name.as_deref().unwrap_or(trimmed),
            )
            .to_owned();

        let mut custom_to_save: Option<Theme> = None;
        for preset in &mut self.all_presets {
            if preset.meta.id == id {
                preset.meta.name = final_name.clone();
                if !is_builtin {
                    custom_to_save = Some(preset.clone());
                }
            }
        }
        if let Some(custom_theme) = custom_to_save {
            let _ = save_user_theme(&self.paths.user_themes_dir, &custom_theme);
        }

        if self.config.active_theme.meta.id == id {
            self.config.active_theme.meta.name = final_name.clone();
            self.code_synced_theme = None;
            self.mark_style_dirty(ctx, true);
        }

        self.ipc_tx.enqueue(LiveCommand::RenamePreset {
            id: id.to_owned(),
            name: trimmed.to_owned(),
        });
        if !self.connected_to_clock {
            let _ = self.config.save_atomic(&self.paths.config_file);
        }

        if is_builtin && default_name.as_deref() == Some(final_name.as_str()) {
            self.set_status(format!("Restored name '{final_name}'"));
        } else {
            self.set_status(format!("Renamed to '{final_name}'"));
        }
    }

    /// Commits a settled theme change to the bounded Undo stack (`Ctrl+Z` / `Ctrl+Y`).
    fn maybe_commit_theme_history(&mut self, pointer_down: bool) {
        if pointer_down || self.config.active_theme == self.last_committed_theme {
            return;
        }
        let prev = std::mem::replace(
            &mut self.last_committed_theme,
            self.config.active_theme.clone(),
        );
        self.history_undo.push(prev);
        if self.history_undo.len() > 40 {
            let excess = self.history_undo.len() - 40;
            self.history_undo.drain(0..excess);
        }
        self.history_redo.clear();
    }

    fn undo_theme(&mut self, ctx: &egui::Context) -> bool {
        let Some(prev) = self.history_undo.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.config.active_theme, prev.clone());
        self.history_redo.push(cur);
        self.last_committed_theme = prev;
        self.code_synced_theme = None;
        self.mark_style_dirty(ctx, true);
        self.set_status("Undid change");
        true
    }

    fn redo_theme(&mut self, ctx: &egui::Context) -> bool {
        let Some(next) = self.history_redo.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.config.active_theme, next.clone());
        self.history_undo.push(cur);
        self.last_committed_theme = next;
        self.code_synced_theme = None;
        self.mark_style_dirty(ctx, true);
        self.set_status("Redid change");
        true
    }

    /// Pulls updated desktop coordinates / lock / z-order from `config.toml` if the user dragged
    /// the clock on desktop or toggled tray switches while Settings was open.
    fn poll_external_desktop_sync(&mut self) {
        if self.dirty_position
            || self.dirty_desktop
            || self.dirty_style
            || self.ipc_tx.is_busy()
            || self.last_ipc_push.elapsed() < Duration::from_millis(850)
            || self.last_config_poll.elapsed() < Duration::from_millis(400)
        {
            return;
        }
        self.last_config_poll = Instant::now();
        let Ok(meta) = std::fs::metadata(&self.paths.config_file) else {
            return;
        };
        let Ok(mtime) = meta.modified() else {
            return;
        };
        if self.last_config_mtime == Some(mtime) {
            return;
        }
        self.last_config_mtime = Some(mtime);
        let disk = AppConfig::load_or_default(&self.paths.config_file);
        self.config.desktop.anchor = disk.desktop.anchor;
        self.config.desktop.offset_x = disk.desktop.offset_x;
        self.config.desktop.offset_y = disk.desktop.offset_y;
        self.config.desktop.locked = disk.desktop.locked;
        self.config.desktop.z_order = disk.desktop.z_order;
    }

    fn is_reloading(&self) -> bool {
        self.reloading_until
            .is_some_and(|until| Instant::now() < until)
    }

    /// True whenever IPC delivery or heavy rendering takes noticeable time (>35ms) or during reload.
    fn is_applying(&self) -> bool {
        if self.is_reloading() {
            return true;
        }
        if self.ipc_tx.is_busy() {
            return self
                .sync_started_at
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(35));
        }
        false
    }

    fn mark_style_dirty(&mut self, ctx: &egui::Context, immediate: bool) {
        self.preview_dirty = true;
        self.dirty_style = true;
        if immediate || self.last_preview_render.elapsed() >= Duration::from_millis(12) {
            self.force_preview_now = true;
        }
        if immediate || self.last_ipc_push.elapsed() >= Duration::from_millis(12) {
            self.force_ipc_now = true;
        }
        ctx.request_repaint();
    }

    fn mark_desktop_dirty(&mut self, ctx: &egui::Context) {
        self.dirty_desktop = true;
        self.force_ipc_now = true;
        ctx.request_repaint();
    }

    fn mark_position_dirty(&mut self, ctx: &egui::Context, immediate: bool) {
        self.dirty_position = true;
        if immediate {
            self.force_ipc_now = true;
        }
        ctx.request_repaint();
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_note = Some((msg.into(), Instant::now()));
    }

    fn flush_live_updates(&mut self, ctx: Option<&egui::Context>, force: bool) {
        let has_dirty = self.dirty_style || self.dirty_desktop || self.dirty_position;
        if !has_dirty {
            return;
        }
        let elapsed_ms = self.last_ipc_push.elapsed().as_millis();
        let ready = force || self.force_ipc_now || elapsed_ms >= 12;
        if !ready {
            if let Some(c) = ctx {
                let wait = 12_u64.saturating_sub(elapsed_ms as u64).max(1);
                c.request_repaint_after(Duration::from_millis(wait));
            }
            return;
        }

        self.force_ipc_now = false;
        if self.sync_started_at.is_none() || !self.ipc_tx.is_busy() {
            self.sync_started_at = Some(Instant::now());
        }
        if self.dirty_style {
            self.dirty_style = false;
            self.ipc_tx.enqueue(LiveCommand::ApplyStyle {
                theme: Box::new(self.config.active_theme.clone()),
                scale: self.config.desktop.scale,
                opacity: self.config.desktop.opacity,
                locale: self.config.desktop.locale,
            });
        }
        if self.dirty_desktop {
            self.dirty_desktop = false;
            self.ipc_tx.enqueue(LiveCommand::ApplyDesktop {
                z_order: self.config.desktop.z_order,
                locked: self.config.desktop.locked,
                visible: self.config.desktop.visible,
                monitor_index: self.config.desktop.monitor_index,
                start_with_windows: self.config.desktop.start_with_windows,
                hide_on_fullscreen: self.config.desktop.hide_on_fullscreen,
            });
        }
        if self.dirty_position {
            self.dirty_position = false;
            self.ipc_tx.enqueue(LiveCommand::ApplyPosition {
                anchor: self.config.desktop.anchor,
                offset_x: self.config.desktop.offset_x,
                offset_y: self.config.desktop.offset_y,
            });
        }

        self.last_ipc_push = Instant::now();
        self.connected_to_clock = self.ipc_tx.is_connected();
        if !self.connected_to_clock {
            let _ = self.config.save_atomic(&self.paths.config_file);
        }
        // Refresh our observed mtime window so our own save isn't misread as an external drag.
        self.last_config_poll = Instant::now();
        if let Ok(mtime) = std::fs::metadata(&self.paths.config_file).and_then(|m| m.modified()) {
            self.last_config_mtime = Some(mtime);
        }
        if let Some(c) = ctx
            && self.ipc_tx.is_busy()
        {
            c.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn tick_loading_pipeline(&mut self, ctx: &egui::Context) {
        if self.renderer.is_none() {
            if self.loading_started_at.elapsed() >= Duration::from_millis(20) {
                let renderer = ClockRenderer::new(&[self.paths.user_fonts_dir.as_path()]);
                self.font_families = renderer.font_families();
                self.renderer = Some(renderer);
                self.preview_dirty = true;
                self.force_preview_now = true;
            }
            ctx.request_repaint();
            return;
        }

        // Render 3 HD HiDPI preset thumbnails per frame progressively in the background without blocking UI.
        let dpr = ctx.pixels_per_point().max(2.0);
        self.thumb_dpr = dpr;
        let thumb_w = (320.0 * dpr).round() as u32;
        let thumb_h = (96.0 * dpr).round() as u32;
        for _ in 0..3 {
            if self.next_thumb_idx >= self.all_presets.len() {
                break;
            }
            let sample = TimeSnapshot::from_parts(2026, 12, 16, 2, 21, 14, 24, 0);
            if let Some(preset) = self.all_presets.get(self.next_thumb_idx)
                && let Some(renderer) = &mut self.renderer
                && !self.thumbnails.contains_key(&preset.meta.id)
                && let Ok(pix) = renderer.render_thumbnail(
                    preset,
                    &sample,
                    self.config.desktop.locale,
                    thumb_w,
                    thumb_h,
                )
            {
                let tex = ctx.load_texture(
                    format!("thumb_{}", preset.meta.id),
                    pixmap_to_color_image(&pix),
                    TextureOptions::LINEAR,
                );
                self.thumbnails.insert(preset.meta.id.clone(), tex);
            }
            self.next_thumb_idx += 1;
        }
        if self.next_thumb_idx < self.all_presets.len() {
            ctx.request_repaint();
        }
    }

    /// Dirty-flagged live preview renderer: immediate on clicks, smooth ~50Hz on drag, 0% idle CPU.
    fn update_live_preview(&mut self, ctx: &egui::Context) {
        if self.renderer.is_none() {
            return;
        }

        let snap = TimeSnapshot::now();
        let needs_sec = self.config.active_theme.needs_seconds_tick();
        let has_anim = self.config.active_theme.has_animated_fill();
        let time_key = if needs_sec {
            (snap.hour_24, snap.minute, snap.second)
        } else {
            (snap.hour_24, snap.minute, 0)
        };
        if time_key != self.last_time_key
            || (has_anim && self.last_preview_render.elapsed() >= Duration::from_millis(16))
        {
            self.last_time_key = time_key;
            self.preview_dirty = true;
        }

        if self.is_reloading() || self.ipc_tx.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if has_anim && !self.is_initial_loading() {
            self.sync_started_at = None;
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if !self.is_initial_loading() {
            self.sync_started_at = None;
            ctx.request_repaint_after(Duration::from_millis(if needs_sec { 500 } else { 1000 }));
        }

        if !self.preview_dirty && self.preview_tex.is_some() {
            return;
        }
        let elapsed_ms = self.last_preview_render.elapsed().as_millis();
        if self.preview_tex.is_some() && !self.force_preview_now && elapsed_ms < 12 {
            let wait = 12_u64.saturating_sub(elapsed_ms as u64).max(1);
            ctx.request_repaint_after(Duration::from_millis(wait));
            return;
        }

        self.preview_dirty = false;
        self.force_preview_now = false;
        self.last_preview_render = Instant::now();

        let dpr = ctx.pixels_per_point().max(2.0);
        self.preview_dpr = dpr;
        let target_h = if self.edit_layout_mode { 206.0 } else { 112.0 };
        let sx = (640.0 * dpr) / self.config.active_theme.canvas.width.max(1) as f32;
        let sy = (target_h * dpr) / self.config.active_theme.canvas.height.max(1) as f32;
        let preview_scale = sx.min(sy).clamp(0.50, 2.5);

        let Some(renderer) = &mut self.renderer else {
            return;
        };
        if let Ok(pix) = renderer.render_frame(
            &self.config.active_theme,
            &snap,
            self.config.desktop.locale,
            preview_scale,
            self.config.desktop.opacity,
        ) {
            let img = pixmap_to_color_image(pix);
            if let Some(tex) = &mut self.preview_tex {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.preview_tex =
                    Some(ctx.load_texture("live_preview", img, TextureOptions::LINEAR));
            }
        }
    }
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.connected_to_clock = self.ipc_tx.is_connected();
        self.poll_external_desktop_sync();
        self.tick_loading_pipeline(ctx);
        self.update_live_preview(ctx);

        // Global Undo / Redo shortcuts (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`) when not editing text.
        if !ctx.wants_keyboard_input() {
            let (do_undo, do_redo) = ctx.input(|i| {
                let cmd = i.modifiers.command || i.modifiers.ctrl;
                let undo = cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Z);
                let redo = cmd
                    && (i.key_pressed(egui::Key::Y)
                        || (i.modifiers.shift && i.key_pressed(egui::Key::Z)));
                (undo, redo)
            });
            if do_undo {
                self.undo_theme(ctx);
            } else if do_redo {
                self.redo_theme(ctx);
            }
        }

        // 1. Balanced 3-slot Top Navigation Bar (Brand left · Tabs dead-center · Action right).
        egui::TopBottomPanel::top("top_nav")
            .exact_height(56.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(BG_HEADER)
                    .inner_margin(Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                // Clean bottom-only hairline divider.
                ui.painter().line_segment(
                    [
                        Pos2::new(panel_rect.left() - 20.0, panel_rect.bottom() + 9.5),
                        Pos2::new(panel_rect.right() + 20.0, panel_rect.bottom() + 9.5),
                    ],
                    Stroke::new(1.0_f32, BORDER_HAIRLINE),
                );

                ui.horizontal_centered(|ui| {
                    let total_w = ui.available_width();
                    let seg_w = 344.0_f32;
                    let side_w = ((total_w - seg_w - 16.0) * 0.5).max(110.0);

                    // Left slot: Brand + live connection dot.
                    ui.allocate_ui_with_layout(
                        Vec2::new(side_w, 34.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(side_w);
                            ui.label(
                                RichText::new("JustClock")
                                    .size(15.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            if self.connected_to_clock {
                                let (dot_rect, dot_resp) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                                ui.painter()
                                    .circle_filled(dot_rect.center(), 3.5, STATUS_LIVE);
                                dot_resp.on_hover_text("Connected to desktop clock");
                            }
                        },
                    );

                    // Center slot: Optically centered segmented tab bar.
                    Frame::new()
                        .fill(BG_WINDOW)
                        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for tab in NavTab::all() {
                                    let active = self.tab == tab;
                                    let btn = egui::Button::new(
                                        RichText::new(tab.label())
                                            .size(12.5)
                                            .strong()
                                            .color(if active {
                                                ACCENT_INK
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    )
                                    .fill(if active {
                                        ACCENT_FILL
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(82.0, 26.0));
                                    if ui
                                        .add(btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.tab = tab;
                                    }
                                }
                            });
                        });

                    // Right slot: Move/Lock action button + live Applying spinner / status note.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let unlocked = !self.config.desktop.locked;
                        let drag_btn = egui::Button::new(
                            RichText::new(if unlocked {
                                "Lock Position"
                            } else {
                                "Move Clock"
                            })
                            .size(12.5)
                            .strong()
                            .color(if unlocked { ACCENT_INK } else { TEXT_PRIMARY }),
                        )
                        .fill(if unlocked { ACCENT_FILL } else { BG_CONTROL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if unlocked {
                                ACCENT_FILL
                            } else {
                                BORDER_HAIRLINE
                            },
                        ))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(108.0, 30.0));

                        if ui
                            .add(drag_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.config.desktop.locked = !self.config.desktop.locked;
                            self.mark_desktop_dirty(ctx);
                            self.set_status(if self.config.desktop.locked {
                                "Position locked"
                            } else {
                                "Drag clock on desktop"
                            });
                        }

                        if self.is_applying() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(if self.is_reloading() {
                                    "Loading..."
                                } else {
                                    "Applying..."
                                })
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                            );
                            paint_loading_spinner(ui, ctx, 14.0);
                        } else if let Some((msg, at)) = &self.status_note
                            && at.elapsed().as_secs() < 3
                        {
                            ui.add_space(6.0);
                            ui.label(RichText::new(msg).size(11.5).color(TEXT_SECONDARY));
                        }
                    });
                });
            });

        // 2. Startup Loading State -> Live Preview + Active Tab.
        if self.is_initial_loading() {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(BG_WINDOW))
                .show(ctx, |ui| {
                    self.render_loading_state(ui, ctx);
                });
        } else {
            egui::TopBottomPanel::top("preview_strip")
                .resizable(false)
                .frame(Frame::new().fill(BG_WINDOW).inner_margin(Margin {
                    left: 20,
                    right: 20,
                    top: 12,
                    bottom: 6,
                }))
                .show(ctx, |ui| {
                    self.render_preview_strip(ui, ctx);
                });

            egui::CentralPanel::default()
                .frame(Frame::new().fill(BG_WINDOW).inner_margin(Margin {
                    left: 20,
                    right: 20,
                    top: 8,
                    bottom: 16,
                }))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("settings_tab_scroll", self.tab))
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.tab {
                            NavTab::Designs => self.ui_designs_tab(ui, ctx),
                            NavTab::Appearance => self.ui_appearance_tab(ui, ctx),
                            NavTab::Position => self.ui_position_tab(ui, ctx),
                            NavTab::Code => self.ui_code_tab(ui, ctx),
                        });
                });
        }

        // Record settled theme changes into the Undo stack (1 step per drag/click).
        let pointer_down = ctx.input(|i| i.pointer.primary_down());
        self.maybe_commit_theme_history(pointer_down);

        // Immediately refresh preview & dispatch live IPC on the same frame after any user input.
        if self.preview_dirty && self.force_preview_now {
            self.update_live_preview(ctx);
        }
        self.flush_live_updates(Some(ctx), false);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_live_updates(None, true);
    }
}

impl SettingsApp {
    fn render_loading_state(&self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let total = self.all_presets.len().max(1);
        let done = self.next_thumb_idx.min(total);
        let frac = if self.renderer.is_none() {
            0.08
        } else {
            0.12 + 0.88 * (done as f32 / total as f32)
        };

        let avail = ui.available_size();
        let center_rect = Rect::from_center_size(
            ui.min_rect().min + avail * 0.5,
            Vec2::new(260.0, 110.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
            ui.vertical_centered(|ui| {
                paint_loading_spinner(ui, ctx, 28.0);
                ui.add_space(14.0);
                let label = if self.renderer.is_none() {
                    "Loading fonts...".to_owned()
                } else {
                    format!("Preparing designs ({done}/{total})")
                };
                ui.label(RichText::new(label).size(13.0).color(TEXT_PRIMARY));
                ui.add_space(10.0);

                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(180.0, 3.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(2), BG_CONTROL);
                let fill_rect = Rect::from_min_size(
                    bar_rect.min,
                    Vec2::new(bar_rect.width() * frac.clamp(0.0, 1.0), bar_rect.height()),
                );
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(2), ACCENT_FILL);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::layout_geom::{
        center_layer_horizontal, center_layer_vertical, copy_layer_geometry, fit_canvas_to_layers,
        resize_canvas_edge, snap_layer_to_center,
    };
    use super::widgets::{collect_unfocused_typed_text, focus_text_edit_at_end};
    use super::*;
    use crate::style::BG_SURFACE;
    use justclock_core::Layer;

    #[test]
    fn per_tab_scroll_area_preserves_offset_across_tab_switches() {
        let ctx = egui::Context::default();
        let mut active_tab = NavTab::Designs;

        let run_frame = |ctx: &egui::Context,
                         tab: NavTab,
                         apply_offset: bool,
                         content_h: f32|
         -> f32 {
            let mut y_off = 0.0_f32;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 320.0))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut sa = egui::ScrollArea::vertical()
                        .id_salt(("settings_tab_scroll", tab))
                        .auto_shrink([false, false]);
                    if apply_offset {
                        sa = sa.vertical_scroll_offset(420.0);
                    }
                    let out = sa.show(ui, |ui| {
                        ui.allocate_space(Vec2::new(560.0, content_h));
                    });
                    y_off = out.state.offset.y;
                });
            });
            y_off
        };

        // 1. Scroll Designs down to 420px.
        let _ = run_frame(&ctx, active_tab, true, 1800.0);
        let after_designs = run_frame(&ctx, active_tab, false, 1800.0);
        assert!((after_designs - 420.0).abs() < 1.0);

        // 2. Switch to short Position tab (should not disturb Designs' saved scroll).
        active_tab = NavTab::Position;
        let pos_off = run_frame(&ctx, active_tab, false, 200.0);
        assert!(pos_off < 1.0);

        // 3. Switch back to Designs — exact 420px scroll offset must be restored.
        active_tab = NavTab::Designs;
        let observed_offset = run_frame(&ctx, active_tab, false, 1800.0);
        assert!(
            (observed_offset - 420.0).abs() < 1.0,
            "expected Designs scroll offset 420.0 after returning from Position, got {observed_offset}"
        );
    }

    #[test]
    fn studio_edit_layout_snap_center_and_reset_geometry() {
        let Some(orig) = justclock_core::builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "ribbon_bars")
        else {
            panic!("ribbon_bars preset should exist");
        };
        let cw = orig.canvas.width as f32;
        let ch = orig.canvas.height as f32;
        let Some(orig_layer) = orig.layers.iter().find(|l| matches!(l, Layer::Text(_))) else {
            panic!("expected at least one text layer");
        };
        let mut layer = orig_layer.clone();

        // Center horizontally & vertically.
        center_layer_horizontal(&mut layer, cw);
        center_layer_vertical(&mut layer, ch);
        let (gx, gy) = snap_layer_to_center(&mut layer, cw, ch);
        assert!(gx, "centered layer should engage horizontal snap guide");
        assert!(gy, "centered layer should engage vertical snap guide");

        // Mutate extra transform fields and verify copy_layer_geometry restores all of them.
        if let Layer::Text(t) = &mut layer {
            t.visible = false;
            t.size = 99.0;
            t.rotation_deg = 25.0;
            t.arc_radius = 140.0;
            t.opacity = 0.4;
        }
        copy_layer_geometry(&mut layer, orig_layer);
        if let (Layer::Text(restored), Layer::Text(expected)) = (&layer, orig_layer) {
            assert_eq!(restored.visible, expected.visible);
            assert!((restored.x - expected.x).abs() < 0.01);
            assert!((restored.y - expected.y).abs() < 0.01);
            assert!((restored.size - expected.size).abs() < 0.01);
            assert!((restored.rotation_deg - expected.rotation_deg).abs() < 0.01);
            assert!((restored.arc_radius - expected.arc_radius).abs() < 0.01);
            assert!((restored.opacity - expected.opacity).abs() < 0.01);
        } else {
            panic!("layer type mismatch");
        }
    }

    #[test]
    fn preview_strip_auto_fits_panel_height_without_clipping_and_orders_backdrops() {
        let ctx = egui::Context::default();
        let mut panel_rect = Rect::NOTHING;
        let mut stage_rect = Rect::NOTHING;
        let mut dark_x = 0.0_f32;
        let mut dusk_x = 0.0_f32;
        let mut light_x = 0.0_f32;
        let mut grid_x = 0.0_f32;

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(820.0, 680.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            let out = egui::TopBottomPanel::top("preview_strip")
                .resizable(false)
                .frame(Frame::new().fill(BG_WINDOW).inner_margin(Margin {
                    left: 20,
                    right: 20,
                    top: 12,
                    bottom: 6,
                }))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(BG_SURFACE)
                        .inner_margin(Margin::same(0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            Frame::new()
                                .fill(BG_HEADER)
                                .inner_margin(Margin::symmetric(14, 7))
                                .show(ui, |ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.horizontal(|ui| {
                                                for mode in PreviewBackdrop::ALL.into_iter().rev() {
                                                    let resp = ui.button(mode.label());
                                                    match mode {
                                                        PreviewBackdrop::Dark => {
                                                            dark_x = resp.rect.left();
                                                        }
                                                        PreviewBackdrop::Dusk => {
                                                            dusk_x = resp.rect.left();
                                                        }
                                                        PreviewBackdrop::Light => {
                                                            light_x = resp.rect.left();
                                                        }
                                                        PreviewBackdrop::Grid => {
                                                            grid_x = resp.rect.left();
                                                        }
                                                    }
                                                }
                                            });
                                        },
                                    );
                                });
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 118.0),
                                egui::Sense::hover(),
                            );
                            stage_rect = r;
                        });
                });
            panel_rect = out.response.rect;
        });

        assert!(
            panel_rect.bottom() >= stage_rect.bottom(),
            "TopBottomPanel ({}) must not clip preview stage bottom ({})",
            panel_rect.bottom(),
            stage_rect.bottom()
        );
        assert!(
            dark_x < dusk_x && dusk_x < light_x && light_x < grid_x,
            "backdrop pills must read Dark | Dusk | Light | Grid left-to-right, got ({dark_x}, {dusk_x}, {light_x}, {grid_x})"
        );
    }

    #[test]
    fn canvas_resize_and_fit_content_preserve_layer_alignment() {
        let Some(mut theme) = justclock_core::builtin_presets()
            .into_iter()
            .find(|p| p.meta.id == "ribbon_bars")
        else {
            panic!("ribbon_bars preset should exist");
        };
        let orig_w = theme.canvas.width;
        let orig_h = theme.canvas.height;
        let first_x_before = match theme.layers.first() {
            Some(Layer::Shape(s)) => s.x,
            Some(Layer::Text(t)) => t.x,
            _ => 0.0,
        };

        // Expanding right & bottom increases canvas dimensions without shifting layers.
        assert!(resize_canvas_edge(&mut theme, 0.0, 40.0, 0.0, 24.0));
        assert_eq!(theme.canvas.width, orig_w + 40);
        assert_eq!(theme.canvas.height, orig_h + 24);
        let first_x_after_right = match theme.layers.first() {
            Some(Layer::Shape(s)) => s.x,
            Some(Layer::Text(t)) => t.x,
            _ => 0.0,
        };
        assert!((first_x_after_right - first_x_before).abs() < 0.01);

        // Expanding left shifts layers right by the exact delta so visual elements stay anchored.
        assert!(resize_canvas_edge(&mut theme, 20.0, 0.0, 0.0, 0.0));
        assert_eq!(theme.canvas.width, orig_w + 60);
        let first_x_after_left = match theme.layers.first() {
            Some(Layer::Shape(s)) => s.x,
            Some(Layer::Text(t)) => t.x,
            _ => 0.0,
        };
        assert!((first_x_after_left - (first_x_before + 20.0)).abs() < 0.01);

        // Fit Content wraps visible layers cleanly within safe bounds.
        fit_canvas_to_layers(&mut theme);
        assert!(theme.canvas.width >= 120 && theme.canvas.width <= 1600);
        assert!(theme.canvas.height >= 80 && theme.canvas.height <= 1200);
    }

    #[test]
    fn typing_when_unfocused_auto_populates_and_focuses_search_input() {
        let ctx = egui::Context::default();
        let mut query = String::new();

        let run = |query: &mut String, text: &str| -> egui::Id {
            let mut search_id = egui::Id::NULL;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 320.0))),
                events: vec![egui::Event::Text(text.to_owned())],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let combo_id = ui.make_persistent_id(egui::Id::new("all_fonts_combo"));
                    let popup_id = combo_id.with("popup");
                    let typed = collect_unfocused_typed_text(ctx);
                    let mut just_opened = false;
                    if !typed.is_empty() && !ui.memory(|m| m.is_popup_open(popup_id)) {
                        query.push_str(&typed);
                        ui.memory_mut(|m| m.open_popup(popup_id));
                        just_opened = true;
                    }
                    egui::ComboBox::from_id_salt("all_fonts_combo")
                        .selected_text("Outfit")
                        .show_ui(ui, |ui| {
                            let resp = ui.add(egui::TextEdit::singleline(query));
                            search_id = resp.id;
                            if !resp.has_focus() && (just_opened || !typed.is_empty()) {
                                if !just_opened {
                                    query.push_str(&typed);
                                }
                                focus_text_edit_at_end(ctx, resp.id, query.chars().count());
                            }
                        });
                });
            });
            search_id
        };

        // Frame 1: popup closed & unfocused -> typing "j" opens popup, populates "j", and focuses TextEdit.
        let search_id = run(&mut query, "j");
        assert_eq!(query, "j");
        assert!(ctx.memory(|m| m.has_focus(search_id)));

        // Frame 2: TextEdit now has focus -> typing "et" appends cleanly via egui without duplication.
        let _ = run(&mut query, "et");
        assert_eq!(query, "jet");
    }

    #[test]
    fn undo_redo_history_tracks_and_restores_theme_changes() {
        let ctx = egui::Context::default();
        let cfg = AppConfig::default();
        let paths = AppPaths::resolve();
        let host = EditorHost {
            connected_to_clock: false,
            initial_tab: None,
            monitors: vec!["Display 1".into()],
            on_live_command: Box::new(|_| false),
            on_open_folder: Box::new(|_| {}),
        };
        let mut app = SettingsApp::new(cfg, paths, host);
        let orig_w = app.config.active_theme.canvas.width;

        // While dragging (pointer_down = true), intermediate steps are not committed yet.
        app.config.active_theme.canvas.width = orig_w + 20;
        app.maybe_commit_theme_history(true);
        assert!(app.history_undo.is_empty());

        // Once drag settles (pointer_down = false), one clean undo entry is recorded.
        app.config.active_theme.canvas.width = orig_w + 50;
        app.maybe_commit_theme_history(false);
        assert_eq!(app.history_undo.len(), 1);

        assert!(app.undo_theme(&ctx));
        assert_eq!(app.config.active_theme.canvas.width, orig_w);
        assert_eq!(app.history_redo.len(), 1);

        assert!(app.redo_theme(&ctx));
        assert_eq!(app.config.active_theme.canvas.width, orig_w + 50);
    }

    #[test]
    fn commit_preset_rename_updates_active_theme_list_and_restores_default() {
        let ctx = egui::Context::default();
        let cfg = AppConfig::default();
        let tmp_dir = std::env::temp_dir().join("justclock_ui_rename_test");
        let paths = AppPaths {
            config_file: tmp_dir.join("config.toml"),
            user_themes_dir: tmp_dir.join("themes"),
            user_fonts_dir: tmp_dir.join("fonts"),
            bundled_assets_dir: tmp_dir.join("assets"),
        };
        let host = EditorHost {
            connected_to_clock: false,
            initial_tab: None,
            monitors: vec!["Display 1".into()],
            on_live_command: Box::new(|_| false),
            on_open_folder: Box::new(|_| {}),
        };
        let mut app = SettingsApp::new(cfg, paths, host);
        let id = app.config.active_theme.meta.id.clone();
        let orig_name = app.config.active_theme.meta.name.clone();

        app.commit_preset_rename(&ctx, &id, "Jam Utama");
        assert_eq!(app.config.active_theme.meta.name, "Jam Utama");
        assert_eq!(
            app.all_presets
                .iter()
                .find(|p| p.meta.id == id)
                .map(|p| p.meta.name.as_str()),
            Some("Jam Utama")
        );

        // Blank rename on a built-in preset restores its original name cleanly.
        app.commit_preset_rename(&ctx, &id, "");
        assert_eq!(app.config.active_theme.meta.name, orig_name);
        assert!(app.config.preset_names.is_empty());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

