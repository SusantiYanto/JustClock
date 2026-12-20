#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::{Child, Command};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use justclock_core::{
    AppConfig, AppPaths, Theme, TimeSnapshot, ZOrderMode, builtin_presets, compute_next_wake,
    load_user_themes,
};
use justclock_platform::{
    MonitorInfo, PlatformEvent, PlatformOverlayHost, SingleInstanceGuard, TrayState,
    enable_dpi_awareness, enumerate_monitors, find_running_overlay_hwnd,
    focus_existing_settings_window, is_fullscreen_app_active, open_folder_in_file_manager,
    send_ipc_payload, set_start_with_windows, signal_existing_instance_open_settings,
};
use justclock_render::ClockRenderer;
use justclock_ui::{EditorHost, LiveCommand, run_settings_editor};

fn main() -> Result<()> {
    #[cfg(debug_assertions)]
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .without_time()
        .init();

    enable_dpi_awareness();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--settings") {
        let target_hwnd = parse_hwnd_arg(&args);
        let initial_tab = parse_tab_arg(&args);
        return run_settings_subprocess(target_hwnd, initial_tab);
    }

    run_desktop_clock()
}

fn parse_hwnd_arg(args: &[String]) -> isize {
    args.windows(2)
        .find(|pair| pair[0] == "--target-hwnd")
        .and_then(|pair| pair[1].parse::<isize>().ok())
        .unwrap_or(0)
}

fn parse_tab_arg(args: &[String]) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == "--tab")
        .map(|pair| pair[1].clone())
}

fn run_settings_subprocess(target_hwnd: isize, initial_tab: Option<String>) -> Result<()> {
    let resolved_hwnd = if target_hwnd != 0 {
        target_hwnd
    } else {
        find_running_overlay_hwnd()
    };
    let paths = AppPaths::resolve();
    let _ = paths.ensure_user_dirs();
    let config = AppConfig::load_or_default(&paths.config_file);
    let monitors: Vec<String> = enumerate_monitors()
        .into_iter()
        .map(|m| {
            format!(
                "Display {} ({}x{}, {}%){}",
                m.index + 1,
                m.bounds.w,
                m.bounds.h,
                (m.dpi_scale * 100.0).round() as u32,
                if m.is_primary { " - Primary" } else { "" }
            )
        })
        .collect();

    let host = EditorHost {
        connected_to_clock: resolved_hwnd != 0,
        initial_tab,
        monitors,
        on_live_command: Box::new(move |cmd| {
            let Ok(payload) = serde_json::to_string(&cmd) else {
                return false;
            };
            if resolved_hwnd != 0 && send_ipc_payload(resolved_hwnd, &payload).is_ok() {
                return true;
            }
            let fresh_hwnd = find_running_overlay_hwnd();
            fresh_hwnd != 0 && send_ipc_payload(fresh_hwnd, &payload).is_ok()
        }),
        on_open_folder: Box::new(|dir| {
            open_folder_in_file_manager(dir);
        }),
    };

    run_settings_editor(config, paths, host)
}

fn run_desktop_clock() -> Result<()> {
    let _guard = match SingleInstanceGuard::acquire() {
        Ok(g) => g,
        Err(justclock_platform::PlatformError::AlreadyRunning) => {
            let _ = signal_existing_instance_open_settings();
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };

    let paths = AppPaths::resolve();
    paths
        .ensure_user_dirs()
        .context("failed to initialize JustClock user directories")?;

    let mut config = AppConfig::load_or_default(&paths.config_file);
    let _ = config.save_atomic(&paths.config_file);
    if config.desktop.start_with_windows {
        // Keep portable HKCU Run path synchronized if the executable was moved to another folder.
        let _ = set_start_with_windows(true);
    }

    let mut renderer = ClockRenderer::new(&[paths.user_fonts_dir.as_path()]);
    let mut all_presets = load_all_presets(&paths, &config);

    let mut cached_monitors = enumerate_monitors();
    let mut last_monitor_refresh = Instant::now();
    let active_monitor = select_monitor(&cached_monitors, config.desktop.monitor_index);
    let eff_scale = config.desktop.scale * active_monitor.dpi_scale;
    let init_w = ((config.active_theme.canvas.width as f32) * eff_scale).round() as u32;
    let init_h = ((config.active_theme.canvas.height as f32) * eff_scale).round() as u32;
    let (init_pos_w, init_pos_h) = if cfg!(target_os = "macos") {
        (
            ((config.active_theme.canvas.width as f32) * config.desktop.scale).round() as i32,
            ((config.active_theme.canvas.height as f32) * config.desktop.scale).round() as i32,
        )
    } else {
        (init_w as i32, init_h as i32)
    };
    let (init_x, init_y) = config.desktop.anchor.resolve_position(
        active_monitor.bounds,
        init_pos_w,
        init_pos_h,
        config.desktop.offset_x,
        config.desktop.offset_y,
    );

    let mut host = PlatformOverlayHost::create(
        init_x,
        init_y,
        init_w,
        init_h,
        config.desktop.z_order,
        config.desktop.locked,
        build_tray_state(&config, &all_presets),
    )
    .context("failed to create native desktop overlay window")?;

    config.desktop.visible = true;
    host.set_visible(config.desktop.visible);

    let mut settings_child: Option<Child> = None;
    let mut settings_spawned_at = Instant::now() - Duration::from_secs(10);
    let mut last_time_key: (u32, u32, u32) = (99, 99, 99);
    let mut force_redraw = true;
    let mut hidden_by_fullscreen = false;
    let mut session_locked = false;
    let mut config_dirty = false;
    let mut last_config_save = Instant::now();
    let mut last_anim_frame = Instant::now() - Duration::from_secs(1);

    loop {
        if let Some(child) = &mut settings_child
            && child.try_wait().ok().flatten().is_some()
        {
            settings_child = None;
        }

        if last_monitor_refresh.elapsed() >= Duration::from_secs(15) {
            cached_monitors = enumerate_monitors();
            last_monitor_refresh = Instant::now();
        }

        let monitor = select_monitor(&cached_monitors, config.desktop.monitor_index);
        let eff_scale = (config.desktop.scale * monitor.dpi_scale).clamp(0.4, 3.5);

        let fs_hide = !session_locked
            && config.desktop.hide_on_fullscreen
            && is_fullscreen_app_active(monitor.bounds, host.raw_hwnd());
        let effective_visible = config.desktop.visible && !fs_hide && !session_locked;
        if fs_hide != hidden_by_fullscreen {
            hidden_by_fullscreen = fs_hide;
            host.set_visible(effective_visible);
            if effective_visible {
                force_redraw = true;
            }
        }

        let snap = TimeSnapshot::now();
        let needs_seconds = config.active_theme.needs_seconds_tick();
        let has_anim = config.active_theme.has_animated_fill();
        // ~30 fps (33ms) yields silky ~2°/frame hue steps while halving DWM/CPU overhead vs 60fps.
        const ANIM_INTERVAL: Duration = Duration::from_millis(33);
        let anim_due = has_anim && last_anim_frame.elapsed() >= ANIM_INTERVAL;
        let time_key = if needs_seconds {
            (snap.hour_24, snap.minute, snap.second)
        } else {
            (snap.hour_24, snap.minute, 0)
        };

        if effective_visible && (force_redraw || time_key != last_time_key || anim_due) {
            force_redraw = false;
            last_time_key = time_key;
            last_anim_frame = Instant::now();
            if let Ok(frame) = renderer.render_frame(
                &config.active_theme,
                &snap,
                config.desktop.locale,
                eff_scale,
                config.desktop.opacity,
            ) {
                let (pos_w, pos_h) = if cfg!(target_os = "macos") {
                    let s = monitor.dpi_scale.max(1.0);
                    (
                        (frame.width() as f32 / s).round() as i32,
                        (frame.height() as f32 / s).round() as i32,
                    )
                } else {
                    (frame.width() as i32, frame.height() as i32)
                };
                let (px, py) = config.desktop.anchor.resolve_position(
                    monitor.bounds,
                    pos_w,
                    pos_h,
                    config.desktop.offset_x,
                    config.desktop.offset_y,
                );
                host.set_position(px, py);
                if !config.desktop.locked {
                    let mut framed = frame.clone();
                    ClockRenderer::draw_move_mode_frame(&mut framed);
                    let _ = host.present_premultiplied_rgba(
                        framed.width(),
                        framed.height(),
                        framed.data(),
                    );
                } else {
                    let _ = host.present_premultiplied_rgba(
                        frame.width(),
                        frame.height(),
                        frame.data(),
                    );
                }
            }
        }

        if config_dirty && last_config_save.elapsed() >= Duration::from_millis(250) {
            config_dirty = false;
            last_config_save = Instant::now();
            let _ = config.save_atomic(&paths.config_file);
        }

        let mut wake_dur = if session_locked {
            Duration::from_secs(10)
        } else if !effective_visible {
            Duration::from_secs(if config.desktop.hide_on_fullscreen { 2 } else { 5 })
        } else if has_anim {
            ANIM_INTERVAL
                .saturating_sub(last_anim_frame.elapsed())
                .max(Duration::from_millis(1))
        } else if config_dirty {
            Duration::from_millis(260)
        } else {
            compute_next_wake(&snap, needs_seconds)
        };
        if !session_locked && config.desktop.hide_on_fullscreen {
            wake_dur = wake_dur.min(Duration::from_millis(1500));
        }

        let (keep_running, events) = host.wait_and_pump(wake_dur);
        if !keep_running {
            break;
        }

        for ev in events {
            match ev {
                PlatformEvent::OpenSettings => {
                    if let Some(child) = &mut settings_child
                        && child.try_wait().ok().flatten().is_some()
                    {
                        settings_child = None;
                    }
                    if settings_child.is_some()
                        && !focus_existing_settings_window()
                        && settings_spawned_at.elapsed() >= Duration::from_millis(1200)
                    {
                        settings_child = None;
                    }
                    if settings_child.is_none() {
                        if config_dirty {
                            config_dirty = false;
                            let _ = config.save_atomic(&paths.config_file);
                        }
                        if let Ok(exe) = std::env::current_exe()
                            && let Ok(child) = Command::new(exe)
                                .arg("--settings")
                                .arg("--target-hwnd")
                                .arg(host.raw_hwnd().to_string())
                                .spawn()
                        {
                            settings_child = Some(child);
                            settings_spawned_at = Instant::now();
                        }
                    }
                }
                PlatformEvent::QuickSelectPreset(preset_id) => {
                    if let Some(found) = all_presets.iter().find(|p| p.meta.id == preset_id) {
                        config.active_theme = found.clone();
                        config_dirty = true;
                        host.update_tray_state(build_tray_state(&config, &all_presets));
                        force_redraw = true;
                    }
                }
                PlatformEvent::ToggleLock => {
                    config.desktop.locked = !config.desktop.locked;
                    host.set_locked(config.desktop.locked);
                    config_dirty = true;
                    host.update_tray_state(build_tray_state(&config, &all_presets));
                    force_redraw = true;
                }
                PlatformEvent::ToggleAlwaysOnTop => {
                    config.desktop.z_order = match config.desktop.z_order {
                        ZOrderMode::AlwaysOnTop => ZOrderMode::Desktop,
                        ZOrderMode::Desktop | ZOrderMode::Normal => ZOrderMode::AlwaysOnTop,
                    };
                    host.apply_z_order(config.desktop.z_order);
                    config_dirty = true;
                    host.update_tray_state(build_tray_state(&config, &all_presets));
                    force_redraw = true;
                }
                PlatformEvent::ToggleAutostart => {
                    config.desktop.start_with_windows = !config.desktop.start_with_windows;
                    if set_start_with_windows(config.desktop.start_with_windows).is_err() {
                        config.desktop.start_with_windows = !config.desktop.start_with_windows;
                    }
                    config_dirty = true;
                    host.update_tray_state(build_tray_state(&config, &all_presets));
                }
                PlatformEvent::DisplayChanged => {
                    cached_monitors = enumerate_monitors();
                    last_monitor_refresh = Instant::now();
                    force_redraw = true;
                }
                PlatformEvent::TaskbarRecreated => {
                    host.apply_z_order(config.desktop.z_order);
                    force_redraw = true;
                }
                PlatformEvent::SessionLockChanged(locked) => {
                    session_locked = locked;
                    if !locked {
                        force_redraw = true;
                    }
                }
                PlatformEvent::WindowMoved { x, y } => {
                    let pos_scale = if cfg!(target_os = "macos") {
                        config.desktop.scale
                    } else {
                        eff_scale
                    };
                    let clock_w =
                        ((config.active_theme.canvas.width as f32) * pos_scale).round() as i32;
                    let clock_h =
                        ((config.active_theme.canvas.height as f32) * pos_scale).round() as i32;
                    let (base_x, base_y) = config.desktop.anchor.resolve_position(
                        monitor.bounds,
                        clock_w,
                        clock_h,
                        0,
                        0,
                    );
                    let mut new_ox = x - base_x;
                    let mut new_oy = y - base_y;

                    if new_ox.abs() <= 14 {
                        new_ox = 0;
                    }
                    if new_oy.abs() <= 14 {
                        new_oy = 0;
                    }
                    config.desktop.offset_x = new_ox;
                    config.desktop.offset_y = new_oy;
                    // Flush immediately so an open Settings window can pick up the dragged offset cleanly.
                    config_dirty = false;
                    last_config_save = Instant::now();
                    let _ = config.save_atomic(&paths.config_file);
                    force_redraw = true;
                }
                PlatformEvent::IpcPayload(raw_json) => {
                    if let Ok(cmd) = serde_json::from_str::<LiveCommand>(&raw_json) {
                        match cmd {
                            LiveCommand::ApplyStyle {
                                theme,
                                scale,
                                opacity,
                                locale,
                            } => {
                                config.active_theme = *theme;
                                config.desktop.scale = scale;
                                config.desktop.opacity = opacity;
                                config.desktop.locale = locale;
                                config_dirty = true;
                                host.update_tray_state(build_tray_state(&config, &all_presets));
                                force_redraw = true;
                            }
                            LiveCommand::ApplyDesktop {
                                z_order,
                                locked,
                                visible,
                                monitor_index,
                                start_with_windows,
                                hide_on_fullscreen,
                            } => {
                                if config.desktop.z_order != z_order {
                                    config.desktop.z_order = z_order;
                                    host.apply_z_order(z_order);
                                }
                                if config.desktop.locked != locked {
                                    config.desktop.locked = locked;
                                    host.set_locked(locked);
                                }
                                if config.desktop.hide_on_fullscreen != hide_on_fullscreen {
                                    config.desktop.hide_on_fullscreen = hide_on_fullscreen;
                                    if !hide_on_fullscreen && hidden_by_fullscreen {
                                        hidden_by_fullscreen = false;
                                        host.set_visible(visible);
                                    }
                                }
                                if config.desktop.visible != visible {
                                    config.desktop.visible = visible;
                                    host.set_visible(visible && !hidden_by_fullscreen);
                                }
                                if config.desktop.start_with_windows != start_with_windows {
                                    config.desktop.start_with_windows = start_with_windows;
                                    let _ = set_start_with_windows(start_with_windows);
                                }
                                config.desktop.monitor_index = monitor_index;
                                config_dirty = true;
                                host.update_tray_state(build_tray_state(&config, &all_presets));
                                force_redraw = true;
                            }
                            LiveCommand::ApplyPosition {
                                anchor,
                                offset_x,
                                offset_y,
                            } => {
                                config.desktop.anchor = anchor;
                                config.desktop.offset_x = offset_x;
                                config.desktop.offset_y = offset_y;
                                config_dirty = true;
                                force_redraw = true;
                            }
                            LiveCommand::ReloadFonts => {
                                renderer.reload_fonts(&[paths.user_fonts_dir.as_path()]);
                                all_presets = load_all_presets(&paths, &config);
                                host.update_tray_state(build_tray_state(&config, &all_presets));
                                force_redraw = true;
                            }
                            LiveCommand::RenamePreset { id, name } => {
                                let default_name = builtin_presets()
                                    .into_iter()
                                    .find(|p| p.meta.id == id)
                                    .map(|p| p.meta.name);
                                config.set_preset_name(&id, &name, default_name.as_deref());
                                let resolved = config
                                    .display_preset_name(
                                        &id,
                                        default_name.as_deref().unwrap_or(name.trim()),
                                    )
                                    .to_owned();
                                for p in &mut all_presets {
                                    if p.meta.id == id {
                                        p.meta.name = resolved.clone();
                                    }
                                }
                                config_dirty = false;
                                last_config_save = Instant::now();
                                let _ = config.save_atomic(&paths.config_file);
                                host.update_tray_state(build_tray_state(&config, &all_presets));
                            }
                        }
                    }
                }
                PlatformEvent::Exit => {
                    if config_dirty {
                        let _ = config.save_atomic(&paths.config_file);
                    }
                    if let Some(mut child) = settings_child.take() {
                        let _ = child.kill();
                    }
                    return Ok(());
                }
            }
        }
    }

    if config_dirty {
        let _ = config.save_atomic(&paths.config_file);
    }
    if let Some(mut child) = settings_child.take() {
        let _ = child.kill();
    }
    Ok(())
}

fn select_monitor(monitors: &[MonitorInfo], index: usize) -> MonitorInfo {
    monitors
        .get(index)
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
        .cloned()
        .unwrap_or(MonitorInfo {
            index: 0,
            name: "Primary".into(),
            bounds: justclock_core::RectI32 {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work_area: justclock_core::RectI32 {
                x: 0,
                y: 0,
                w: 1920,
                h: 1040,
            },
            dpi_scale: 1.0,
            is_primary: true,
        })
}

fn load_all_presets(paths: &AppPaths, config: &AppConfig) -> Vec<Theme> {
    let mut list = builtin_presets();
    for custom in load_user_themes(&paths.user_themes_dir) {
        if !list.iter().any(|p| p.meta.id == custom.meta.id) {
            list.push(custom);
        }
    }
    for preset in &mut list {
        let resolved = config
            .display_preset_name(&preset.meta.id, &preset.meta.name)
            .to_owned();
        preset.meta.name = resolved;
    }
    list
}

fn build_tray_state(config: &AppConfig, presets: &[Theme]) -> TrayState {
    TrayState {
        locked: config.desktop.locked,
        visible: config.desktop.visible,
        always_on_top: config.desktop.z_order == ZOrderMode::AlwaysOnTop,
        start_with_windows: config.desktop.start_with_windows,
        active_preset_id: config.active_theme.meta.id.clone(),
        presets: presets
            .iter()
            .map(|p| {
                let label = config
                    .display_preset_name(&p.meta.id, &p.meta.name)
                    .to_owned();
                (p.meta.id.clone(), label)
            })
            .collect(),
    }
}
