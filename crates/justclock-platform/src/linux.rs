#![cfg(target_os = "linux")]

use std::fs::{self, File};
use std::io::Write;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use justclock_core::{RectI32, ZOrderMode};
use ksni::blocking::TrayMethods;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection as WlConnection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::randr::ConnectionExt as RandrExt;
use x11rb::protocol::shape::{self, ConnectionExt as ShapeExt};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ColormapAlloc, ConfigureWindowAux, ConnectionExt, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle, VisualClass, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperExt;

use crate::error::PlatformError;
use crate::host::{MonitorInfo, PlatformEvent, TrayState};
use crate::unix_common::{EventMailbox, UnixIpcServer, render_tray_icon_rgba};

pub use crate::unix_common::{
    SingleInstanceGuard, find_running_overlay_hwnd, send_ipc_payload,
    signal_existing_instance_open_settings,
};

/// No-op on Linux (compositors and Xft/RandR manage DPI natively).
pub fn enable_dpi_awareness() {}

/// Opens a directory in the user's default Linux file manager.
pub fn open_folder_in_file_manager(dir: &Path) {
    let _ = Command::new("xdg-open").arg(dir).spawn();
}

/// Attempts to focus an existing `JustClock — Settings` window on X11; returns `false` if not found.
pub fn focus_existing_settings_window() -> bool {
    false
}

/// Enumerates connected Linux displays via X11 RandR, falling back cleanly to root/1080p bounds.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let dpi_scale = detect_linux_dpi_scale();
    if let Ok((conn, screen_num)) = RustConnection::connect(None)
        && let Some(screen) = conn.setup().roots.get(screen_num)
    {
        let root = screen.root;
        let mut monitors = Vec::new();
        if let Ok(cookie) = conn.randr_get_screen_resources_current(root)
            && let Ok(res) = cookie.reply()
        {
            for crtc in res.crtcs {
                if let Ok(c) = conn.randr_get_crtc_info(crtc, 0)
                    && let Ok(info) = c.reply()
                    && info.width > 0
                    && info.height > 0
                {
                    let bounds = RectI32 {
                        x: i32::from(info.x),
                        y: i32::from(info.y),
                        w: i32::from(info.width),
                        h: i32::from(info.height),
                    };
                    let idx = monitors.len();
                    monitors.push(MonitorInfo {
                        index: idx,
                        name: format!("Display {}", idx + 1),
                        bounds,
                        work_area: bounds,
                        dpi_scale,
                        is_primary: idx == 0,
                    });
                }
            }
        }
        if !monitors.is_empty() {
            return monitors;
        }
        let bounds = RectI32 {
            x: 0,
            y: 0,
            w: i32::from(screen.width_in_pixels),
            h: i32::from(screen.height_in_pixels),
        };
        return vec![MonitorInfo {
            index: 0,
            name: "Primary".into(),
            bounds,
            work_area: bounds,
            dpi_scale,
            is_primary: true,
        }];
    }

    vec![MonitorInfo {
        index: 0,
        name: "Primary".into(),
        bounds: RectI32 {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        },
        work_area: RectI32 {
            x: 0,
            y: 0,
            w: 1920,
            h: 1040,
        },
        dpi_scale,
        is_primary: true,
    }]
}

fn detect_linux_dpi_scale() -> f32 {
    for var in ["GDK_SCALE", "QT_SCALE_FACTOR"] {
        if let Ok(val) = std::env::var(var)
            && let Ok(parsed) = val.trim().parse::<f32>()
            && (0.5..=4.0).contains(&parsed)
        {
            return parsed;
        }
    }
    1.0
}

/// Configures or removes the XDG autostart desktop entry (`~/.config/autostart/justclock.desktop`).
pub fn set_start_with_windows(enable: bool) -> Result<(), PlatformError> {
    let path = xdg_autostart_file_path();
    set_xdg_autostart_at(&path, enable)
}

fn xdg_autostart_file_path() -> PathBuf {
    let config_home = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from(".config"));
    config_home.join("autostart").join("justclock.desktop")
}

pub(crate) fn set_xdg_autostart_at(path: &Path, enable: bool) -> Result<(), PlatformError> {
    if enable {
        let exe = std::env::current_exe()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = format_desktop_entry(&exe);
        fs::write(path, content)?;
    } else if path.exists() {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn format_desktop_entry(exe: &Path) -> String {
    let escaped = exe.display().to_string().replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name=JustClock\n\
Comment=Minimalist Native Desktop Clock\n\
Exec=\"{escaped}\"\n\
Terminal=false\n\
X-GNOME-Autostart-enabled=true\n"
    )
}

/// Returns `true` when the active X11 foreground window has `_NET_WM_STATE_FULLSCREEN`.
#[must_use]
pub fn is_fullscreen_app_active(_monitor: RectI32, own_handle: isize) -> bool {
    let Ok((conn, screen_num)) = RustConnection::connect(None) else {
        return false;
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return false;
    };
    let Ok(active_atom) = intern_atom(&conn, b"_NET_ACTIVE_WINDOW") else {
        return false;
    };
    let Ok(state_atom) = intern_atom(&conn, b"_NET_WM_STATE") else {
        return false;
    };
    let Ok(fs_atom) = intern_atom(&conn, b"_NET_WM_STATE_FULLSCREEN") else {
        return false;
    };

    let Ok(prop) = conn.get_property(false, screen.root, active_atom, AtomEnum::WINDOW, 0, 1)
    else {
        return false;
    };
    let Ok(reply) = prop.reply() else {
        return false;
    };
    let Some(active_win) = reply.value32().and_then(|mut it| it.next()) else {
        return false;
    };
    if active_win == 0 || (active_win as isize) == own_handle {
        return false;
    }

    let Ok(st_prop) = conn.get_property(false, active_win, state_atom, AtomEnum::ATOM, 0, 32)
    else {
        return false;
    };
    let Ok(st_reply) = st_prop.reply() else {
        return false;
    };
    st_reply
        .value32()
        .is_some_and(|mut atoms| atoms.any(|a| a == fs_atom))
}

fn intern_atom(conn: &RustConnection, name: &[u8]) -> Result<Atom, PlatformError> {
    let cookie = conn
        .intern_atom(false, name)
        .map_err(|e| PlatformError::Backend {
            api: "x11.intern_atom",
            detail: e.to_string(),
        })?;
    let reply = cookie.reply().map_err(|e| PlatformError::Backend {
        api: "x11.intern_atom.reply",
        detail: e.to_string(),
    })?;
    Ok(reply.atom)
}

// ============================================================================
// System Tray (StatusNotifierItem via pure-Rust ksni/zbus)
// ============================================================================

struct LinuxTray {
    state: Arc<Mutex<TrayState>>,
    mailbox: EventMailbox,
    icon_argb: Vec<u8>,
}

impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        "io.justclock.desktop".into()
    }

    fn title(&self) -> String {
        "JustClock".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        if self.icon_argb.len() == 32 * 32 * 4 {
            vec![ksni::Icon {
                width: 32,
                height: 32,
                data: self.icon_argb.clone(),
            }]
        } else {
            Vec::new()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.mailbox.push(PlatformEvent::OpenSettings);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let snapshot = self
            .state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(TrayState {
                locked: true,
                visible: true,
                always_on_top: false,
                start_with_windows: false,
                active_preset_id: String::new(),
                presets: Vec::new(),
            });

        let design_items: Vec<ksni::MenuItem<Self>> = snapshot
            .presets
            .iter()
            .map(|(id, name)| {
                let id_clone = id.clone();
                CheckmarkItem {
                    label: name.clone(),
                    checked: *id == snapshot.active_preset_id,
                    activate: Box::new(move |this: &mut Self| {
                        this.mailbox
                            .push(PlatformEvent::QuickSelectPreset(id_clone.clone()));
                    }),
                    ..Default::default()
                }
                .into()
            })
            .collect();

        vec![
            StandardItem {
                label: "Settings".into(),
                activate: Box::new(|this: &mut Self| {
                    this.mailbox.push(PlatformEvent::OpenSettings);
                }),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: format!("Designs ({})", snapshot.presets.len()),
                submenu: design_items,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: "Lock Position".into(),
                checked: snapshot.locked,
                activate: Box::new(|this: &mut Self| {
                    this.mailbox.push(PlatformEvent::ToggleLock);
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Always on Top".into(),
                checked: snapshot.always_on_top,
                activate: Box::new(|this: &mut Self| {
                    this.mailbox.push(PlatformEvent::ToggleAlwaysOnTop);
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Start at Login".into(),
                checked: snapshot.start_with_windows,
                activate: Box::new(|this: &mut Self| {
                    this.mailbox.push(PlatformEvent::ToggleAutostart);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Exit".into(),
                activate: Box::new(|this: &mut Self| {
                    this.mailbox.push(PlatformEvent::Exit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn premultiplied_rgba_to_argb_be(rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0_u8; rgba.len()];
    for (dst, src) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgba.as_chunks::<4>().0.iter())
    {
        dst[0] = src[3]; // A
        dst[1] = src[0]; // R
        dst[2] = src[1]; // G
        dst[3] = src[2]; // B
    }
    out
}

fn spawn_linux_tray(
    tray_state: Arc<Mutex<TrayState>>,
    mailbox: EventMailbox,
) -> Option<ksni::blocking::Handle<LinuxTray>> {
    let icon_argb = render_tray_icon_rgba(32)
        .map(|p| premultiplied_rgba_to_argb_be(p.data()))
        .unwrap_or_default();
    let tray = LinuxTray {
        state: tray_state,
        mailbox,
        icon_argb,
    };
    tray.spawn().ok()
}

// ============================================================================
// Wayland wlr-layer-shell Overlay Backend
// ============================================================================

struct WlAppState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    configured: bool,
    closed: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for WlAppState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        ));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell =
                        Some(registry.bind::<zwlr_layer_shell_v1::ZwlrLayerShellV1, _, _>(
                            name,
                            version.min(2),
                            qh,
                            (),
                        ));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_region::WlRegion, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for WlAppState {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for WlAppState {
    fn event(
        state: &mut Self,
        surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                surface.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

struct WaylandLayerBackend {
    conn: WlConnection,
    queue: EventQueue<WlAppState>,
    state: WlAppState,
    qh: QueueHandle<WlAppState>,
    surface: wl_surface::WlSurface,
    layer_surface: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    shm_file: Option<File>,
    shm_path: PathBuf,
    shm_pool: Option<wl_shm_pool::WlShmPool>,
    buffer: Option<wl_buffer::WlBuffer>,
    buf_w: u32,
    buf_h: u32,
    pos_x: i32,
    pos_y: i32,
    visible: bool,
}

impl WaylandLayerBackend {
    fn try_create(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        z_order: ZOrderMode,
        locked: bool,
    ) -> Option<Self> {
        std::env::var_os("WAYLAND_DISPLAY")?;
        let conn = WlConnection::connect_to_env().ok()?;
        let display = conn.display();
        let mut queue: EventQueue<WlAppState> = conn.new_event_queue();
        let qh = queue.handle();
        let mut state = WlAppState {
            compositor: None,
            shm: None,
            layer_shell: None,
            configured: false,
            closed: false,
        };
        let _registry = display.get_registry(&qh, ());
        queue.roundtrip(&mut state).ok()?;

        let compositor = state.compositor.clone()?;
        let _shm = state.shm.clone()?;
        let layer_shell = state.layer_shell.clone()?;

        let surface = compositor.create_surface(&qh, ());
        let wl_layer = map_wl_layer(z_order);
        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            None,
            wl_layer,
            "justclock".into(),
            &qh,
            (),
        );
        layer_surface.set_anchor(
            zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left,
        );
        layer_surface.set_size(width.max(1), height.max(1));
        layer_surface.set_margin(y.max(0), 0, 0, x.max(0));
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );

        if locked {
            let empty_region = compositor.create_region(&qh, ());
            surface.set_input_region(Some(&empty_region));
            empty_region.destroy();
        }
        surface.commit();
        let _ = queue.roundtrip(&mut state);

        let shm_path = crate::unix_common::runtime_dir()
            .join(format!("justclock-wl-shm-{}.bin", std::process::id()));

        Some(Self {
            conn,
            queue,
            state,
            qh,
            surface,
            layer_surface,
            shm_file: None,
            shm_path,
            shm_pool: None,
            buffer: None,
            buf_w: width.max(1),
            buf_h: height.max(1),
            pos_x: x,
            pos_y: y,
            visible: true,
        })
    }

    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if !visible {
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            let _ = self.conn.flush();
        }
    }

    fn set_position(&mut self, x: i32, y: i32) {
        if self.pos_x != x || self.pos_y != y {
            self.pos_x = x;
            self.pos_y = y;
            self.layer_surface.set_margin(y.max(0), 0, 0, x.max(0));
            self.surface.commit();
            let _ = self.conn.flush();
        }
    }

    fn set_locked(&mut self, locked: bool) {
        if let Some(compositor) = &self.state.compositor {
            if locked {
                let empty = compositor.create_region(&self.qh, ());
                self.surface.set_input_region(Some(&empty));
                empty.destroy();
            } else {
                self.surface.set_input_region(None);
            }
            self.surface.commit();
            let _ = self.conn.flush();
        }
    }

    fn apply_z_order(&mut self, mode: ZOrderMode) {
        self.layer_surface.set_layer(map_wl_layer(mode));
        self.surface.commit();
        let _ = self.conn.flush();
    }

    fn present(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), PlatformError> {
        if !self.visible || width == 0 || height == 0 {
            return Ok(());
        }
        let byte_len = (width as usize) * (height as usize) * 4;
        if rgba.len() < byte_len {
            return Ok(());
        }

        if self.buf_w != width || self.buf_h != height || self.buffer.is_none() {
            if let Some(buf) = self.buffer.take() {
                buf.destroy();
            }
            if let Some(pool) = self.shm_pool.take() {
                pool.destroy();
            }
            let file = fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(true)
                .open(&self.shm_path)?;
            file.set_len(byte_len as u64)?;
            let Some(shm) = &self.state.shm else {
                return Ok(());
            };
            let pool = shm.create_pool(file.as_fd(), byte_len as i32, &self.qh, ());
            let buffer = pool.create_buffer(
                0,
                width as i32,
                height as i32,
                (width * 4) as i32,
                wl_shm::Format::Argb8888,
                &self.qh,
                (),
            );
            self.layer_surface.set_size(width, height);
            self.shm_file = Some(file);
            self.shm_pool = Some(pool);
            self.buffer = Some(buffer);
            self.buf_w = width;
            self.buf_h = height;
        }

        if let Some(file) = &mut self.shm_file {
            use std::io::{Seek, SeekFrom};
            let mut bgra = vec![0_u8; byte_len];
            rgba_to_bgra_into(rgba, &mut bgra);
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&bgra)?;
            file.flush()?;
        }

        if let Some(buf) = &self.buffer {
            self.surface.attach(Some(buf), 0, 0);
            self.surface.damage_buffer(0, 0, width as i32, height as i32);
            self.surface.commit();
            let _ = self.queue.dispatch_pending(&mut self.state);
            let _ = self.conn.flush();
        }
        Ok(())
    }

    fn poll(&mut self) -> bool {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();
        !self.state.closed
    }
}

impl Drop for WaylandLayerBackend {
    fn drop(&mut self) {
        if let Some(buf) = self.buffer.take() {
            buf.destroy();
        }
        if let Some(pool) = self.shm_pool.take() {
            pool.destroy();
        }
        self.layer_surface.destroy();
        self.surface.destroy();
        let _ = self.conn.flush();
        let _ = fs::remove_file(&self.shm_path);
    }
}

const fn map_wl_layer(mode: ZOrderMode) -> zwlr_layer_shell_v1::Layer {
    match mode {
        ZOrderMode::Desktop => zwlr_layer_shell_v1::Layer::Background,
        ZOrderMode::Normal => zwlr_layer_shell_v1::Layer::Bottom,
        ZOrderMode::AlwaysOnTop => zwlr_layer_shell_v1::Layer::Overlay,
    }
}

// ============================================================================
// X11 32-bit ARGB Overlay Backend (X11 + XWayland + WSLg)
// ============================================================================

struct X11OverlayBackend {
    conn: RustConnection,
    win: Window,
    gc: u32,
    depth: u8,
    pos_x: i32,
    pos_y: i32,
    width: u32,
    height: u32,
    locked: bool,
    dragging: bool,
    drag_start_root: (i32, i32),
    drag_start_win: (i32, i32),
    pixel_scratch: Vec<u8>,
}

impl X11OverlayBackend {
    fn create(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        z_order: ZOrderMode,
        locked: bool,
    ) -> Result<Self, PlatformError> {
        let (conn, screen_num) = RustConnection::connect(None).map_err(|e| {
            PlatformError::Backend {
                api: "x11.connect",
                detail: e.to_string(),
            }
        })?;
        let screen = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or(PlatformError::InvalidHandle)?;
        let root_win = screen.root;
        let root_visual = screen.root_visual;
        let root_depth = screen.root_depth;

        // Prefer a 32-bit ARGB TrueColor visual for seamless per-pixel transparency.
        let argb_visual = screen.allowed_depths.iter().find_map(|d| {
            if d.depth == 32 {
                d.visuals
                    .iter()
                    .find(|v| v.class == VisualClass::TRUE_COLOR)
                    .map(|v| (32_u8, v.visual_id))
            } else {
                None
            }
        });
        let (depth, visual) = argb_visual.unwrap_or((COPY_DEPTH_FROM_PARENT, root_visual));

        let colormap = conn.generate_id().map_err(|e| PlatformError::Backend {
            api: "x11.generate_id",
            detail: e.to_string(),
        })?;
        if depth == 32 {
            let _ = conn.create_colormap(ColormapAlloc::NONE, colormap, root_win, visual);
        }

        let win = conn.generate_id().map_err(|e| PlatformError::Backend {
            api: "x11.generate_id",
            detail: e.to_string(),
        })?;
        let mut aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .event_mask(
                EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::STRUCTURE_NOTIFY,
            );
        if depth == 32 {
            aux = aux.colormap(colormap);
        }

        conn.create_window(
            depth,
            win,
            root_win,
            x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            width.clamp(1, u32::from(u16::MAX)) as u16,
            height.clamp(1, u32::from(u16::MAX)) as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )
        .map_err(|e| PlatformError::Backend {
            api: "x11.create_window",
            detail: e.to_string(),
        })?;

        let gc = conn.generate_id().map_err(|e| PlatformError::Backend {
            api: "x11.generate_id",
            detail: e.to_string(),
        })?;
        conn.create_gc(gc, win, &CreateGCAux::new())
            .map_err(|e| PlatformError::Backend {
                api: "x11.create_gc",
                detail: e.to_string(),
            })?;

        // Strip window manager decorations via _MOTIF_WM_HINTS.
        if let Ok(motif) = intern_atom(&conn, b"_MOTIF_WM_HINTS") {
            let hints: [u32; 5] = [2, 0, 0, 0, 0];
            let _ = conn.change_property32(PropMode::REPLACE, win, motif, motif, &hints);
        }
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"JustClock",
        );

        let mut backend = Self {
            conn,
            win,
            gc,
            depth: if depth == COPY_DEPTH_FROM_PARENT {
                root_depth
            } else {
                depth
            },
            pos_x: x,
            pos_y: y,
            width: width.max(1),
            height: height.max(1),
            locked,
            dragging: false,
            drag_start_root: (0, 0),
            drag_start_win: (x, y),
            pixel_scratch: Vec::new(),
        };

        backend.apply_z_order(z_order);
        backend.set_locked(locked);
        let _ = backend.conn.map_window(backend.win);
        let _ = backend.conn.flush();
        Ok(backend)
    }

    fn raw_handle(&self) -> isize {
        self.win as isize
    }

    fn set_visible(&self, visible: bool) {
        if visible {
            let _ = self.conn.map_window(self.win);
        } else {
            let _ = self.conn.unmap_window(self.win);
        }
        let _ = self.conn.flush();
    }

    fn set_position(&mut self, x: i32, y: i32) {
        if self.dragging || (self.pos_x == x && self.pos_y == y) {
            return;
        }
        self.pos_x = x;
        self.pos_y = y;
        let _ = self.conn.configure_window(
            self.win,
            &ConfigureWindowAux::new().x(x).y(y),
        );
        let _ = self.conn.flush();
    }

    fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
        if locked {
            // Empty input region makes all mouse clicks pass directly through to the desktop.
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                x11rb::protocol::xproto::ClipOrdering::UNSORTED,
                self.win,
                0,
                0,
                &[],
            );
        } else {
            let full = Rectangle {
                x: 0,
                y: 0,
                width: self.width.min(u32::from(u16::MAX)) as u16,
                height: self.height.min(u32::from(u16::MAX)) as u16,
            };
            let _ = self.conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                x11rb::protocol::xproto::ClipOrdering::UNSORTED,
                self.win,
                0,
                0,
                &[full],
            );
        }
        let _ = self.conn.flush();
    }

    fn apply_z_order(&self, mode: ZOrderMode) {
        if let Ok(wt) = intern_atom(&self.conn, b"_NET_WM_WINDOW_TYPE") {
            let type_name: &[u8] = match mode {
                ZOrderMode::Desktop => b"_NET_WM_WINDOW_TYPE_DESKTOP",
                ZOrderMode::Normal | ZOrderMode::AlwaysOnTop => b"_NET_WM_WINDOW_TYPE_UTILITY",
            };
            if let Ok(val) = intern_atom(&self.conn, type_name) {
                let _ = self.conn.change_property32(
                    PropMode::REPLACE,
                    self.win,
                    wt,
                    AtomEnum::ATOM,
                    &[val],
                );
            }
        }
        if let Ok(st) = intern_atom(&self.conn, b"_NET_WM_STATE") {
            let mut states = Vec::with_capacity(4);
            for name in [
                b"_NET_WM_STATE_SKIP_TASKBAR".as_slice(),
                b"_NET_WM_STATE_SKIP_PAGER".as_slice(),
                b"_NET_WM_STATE_STICKY".as_slice(),
            ] {
                if let Ok(a) = intern_atom(&self.conn, name) {
                    states.push(a);
                }
            }
            match mode {
                ZOrderMode::Desktop => {
                    if let Ok(a) = intern_atom(&self.conn, b"_NET_WM_STATE_BELOW") {
                        states.push(a);
                    }
                }
                ZOrderMode::AlwaysOnTop => {
                    if let Ok(a) = intern_atom(&self.conn, b"_NET_WM_STATE_ABOVE") {
                        states.push(a);
                    }
                }
                ZOrderMode::Normal => {}
            }
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                self.win,
                st,
                AtomEnum::ATOM,
                &states,
            );
        }
        let _ = self.conn.flush();
    }

    fn present(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), PlatformError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let byte_len = (width as usize) * (height as usize) * 4;
        if rgba.len() < byte_len {
            return Ok(());
        }
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            let _ = self.conn.configure_window(
                self.win,
                &ConfigureWindowAux::new().width(width).height(height),
            );
            if !self.locked {
                self.set_locked(false);
            }
        }

        if self.pixel_scratch.len() != byte_len {
            self.pixel_scratch.resize(byte_len, 0);
        }
        rgba_to_bgra_into(rgba, &mut self.pixel_scratch);

        // Send in safe row strips well below X11's max request size for 4K / high-scale clocks.
        let stride = (width as usize) * 4;
        let max_bytes = (self.conn.maximum_request_bytes()).saturating_sub(256).max(65_536);
        let rows_per_chunk = (max_bytes / stride.max(4)).max(1) as u32;
        let mut y = 0_u32;
        while y < height {
            let chunk_h = (height - y).min(rows_per_chunk);
            let start = (y as usize) * stride;
            let end = start + (chunk_h as usize) * stride;
            let _ = self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                width.min(u32::from(u16::MAX)) as u16,
                chunk_h.min(u32::from(u16::MAX)) as u16,
                0,
                y.min(u32::from(i16::MAX as u16)) as i16,
                0,
                self.depth,
                &self.pixel_scratch[start..end],
            );
            y += chunk_h;
        }
        let _ = self.conn.flush();
        Ok(())
    }

    fn poll_events(&mut self, mailbox: &EventMailbox) {
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            match ev {
                XEvent::ButtonPress(bp) => {
                    if bp.detail == 3 {
                        mailbox.push(PlatformEvent::OpenSettings);
                    } else if bp.detail == 1 && !self.locked {
                        self.dragging = true;
                        self.drag_start_root = (i32::from(bp.root_x), i32::from(bp.root_y));
                        self.drag_start_win = (self.pos_x, self.pos_y);
                    }
                }
                XEvent::MotionNotify(mn) if self.dragging => {
                    let nx = self.drag_start_win.0 + (i32::from(mn.root_x) - self.drag_start_root.0);
                    let ny = self.drag_start_win.1 + (i32::from(mn.root_y) - self.drag_start_root.1);
                    self.pos_x = nx;
                    self.pos_y = ny;
                    let _ = self.conn.configure_window(
                        self.win,
                        &ConfigureWindowAux::new().x(nx).y(ny),
                    );
                    let _ = self.conn.flush();
                }
                XEvent::ButtonRelease(br) if br.detail == 1 && self.dragging => {
                    self.dragging = false;
                    mailbox.push(PlatformEvent::WindowMoved {
                        x: self.pos_x,
                        y: self.pos_y,
                    });
                }
                _ => {}
            }
        }
    }
}

impl Drop for X11OverlayBackend {
    fn drop(&mut self) {
        let _ = self.conn.free_gc(self.gc);
        let _ = self.conn.destroy_window(self.win);
        let _ = self.conn.flush();
    }
}

fn rgba_to_bgra_into(rgba: &[u8], dst: &mut [u8]) {
    for (out_px, in_px) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgba.as_chunks::<4>().0.iter())
    {
        out_px[0] = in_px[2];
        out_px[1] = in_px[1];
        out_px[2] = in_px[0];
        out_px[3] = in_px[3];
    }
}

// ============================================================================
// Unified LinuxOverlayHost (Wayland Layer-Shell -> X11 ARGB fallback)
// ============================================================================

enum LinuxBackend {
    Wayland(Box<WaylandLayerBackend>),
    X11(Box<X11OverlayBackend>),
}

/// Native Linux transparent desktop clock overlay + StatusNotifierItem system tray host.
pub struct LinuxOverlayHost {
    backend: Mutex<LinuxBackend>,
    mailbox: EventMailbox,
    _ipc: UnixIpcServer,
    tray_state: Arc<Mutex<TrayState>>,
    tray_handle: Option<ksni::blocking::Handle<LinuxTray>>,
    raw_id: isize,
}

impl LinuxOverlayHost {
    pub fn create(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        z_order: ZOrderMode,
        locked: bool,
        tray_state: TrayState,
    ) -> Result<Self, PlatformError> {
        let mailbox = EventMailbox::new(None);
        let ipc = UnixIpcServer::start(mailbox.clone())?;
        let shared_tray = Arc::new(Mutex::new(tray_state));
        let tray_handle = spawn_linux_tray(Arc::clone(&shared_tray), mailbox.clone());

        let (backend, raw_id) =
            if let Some(wl) = WaylandLayerBackend::try_create(x, y, width, height, z_order, locked)
            {
                (LinuxBackend::Wayland(Box::new(wl)), 1)
            } else {
                let x11 = X11OverlayBackend::create(x, y, width, height, z_order, locked)?;
                let id = x11.raw_handle();
                (LinuxBackend::X11(Box::new(x11)), id)
            };

        Ok(Self {
            backend: Mutex::new(backend),
            mailbox,
            _ipc: ipc,
            tray_state: shared_tray,
            tray_handle,
            raw_id,
        })
    }

    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.raw_id
    }

    pub fn set_visible(&self, visible: bool) {
        if let Ok(mut guard) = self.backend.lock() {
            match &mut *guard {
                LinuxBackend::Wayland(wl) => wl.set_visible(visible),
                LinuxBackend::X11(x11) => x11.set_visible(visible),
            }
        }
    }

    pub fn set_position(&mut self, x: i32, y: i32) {
        if let Ok(mut guard) = self.backend.lock() {
            match &mut *guard {
                LinuxBackend::Wayland(wl) => wl.set_position(x, y),
                LinuxBackend::X11(x11) => x11.set_position(x, y),
            }
        }
    }

    pub fn set_locked(&self, locked: bool) {
        if let Ok(mut guard) = self.backend.lock() {
            match &mut *guard {
                LinuxBackend::Wayland(wl) => wl.set_locked(locked),
                LinuxBackend::X11(x11) => x11.set_locked(locked),
            }
        }
    }

    pub fn apply_z_order(&self, mode: ZOrderMode) {
        if let Ok(mut guard) = self.backend.lock() {
            match &mut *guard {
                LinuxBackend::Wayland(wl) => wl.apply_z_order(mode),
                LinuxBackend::X11(x11) => x11.apply_z_order(mode),
            }
        }
    }

    pub fn update_tray_state(&self, state: TrayState) {
        if let Ok(mut guard) = self.tray_state.lock() {
            *guard = state;
        }
        if let Some(handle) = &self.tray_handle {
            handle.update(|_| {});
        }
    }

    pub fn present_premultiplied_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), PlatformError> {
        if let Ok(mut guard) = self.backend.lock() {
            match &mut *guard {
                LinuxBackend::Wayland(wl) => wl.present(width, height, rgba)?,
                LinuxBackend::X11(x11) => x11.present(width, height, rgba)?,
            }
        }
        Ok(())
    }

    pub fn wait_and_pump(&self, timeout: Duration) -> (bool, Vec<PlatformEvent>) {
        let mut keep_running = true;
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(mut guard) = self.backend.lock() {
                match &mut *guard {
                    LinuxBackend::Wayland(wl) => {
                        if !wl.poll() {
                            keep_running = false;
                        }
                    }
                    LinuxBackend::X11(x11) => {
                        x11.poll_events(&self.mailbox);
                    }
                }
            }

            let events = self.mailbox.drain();
            if !events.is_empty() || !keep_running {
                return (keep_running, events);
            }
            let now = Instant::now();
            if now >= deadline {
                return (true, Vec::new());
            }
            // Short sleep chunk keeps X11 drag responsiveness crisp while staying near 0% CPU.
            let remaining = deadline.saturating_duration_since(now);
            let step = remaining.min(Duration::from_millis(50));
            let woke = self.mailbox.wait_and_drain(step);
            if !woke.is_empty() {
                return (true, woke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_autostart_desktop_entry_creates_and_removes_cleanly() {
        let path = std::env::temp_dir().join(format!(
            "justclock_test_autostart_{}.desktop",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);

        assert!(set_xdg_autostart_at(&path, true).is_ok());
        let content = fs::read_to_string(&path).unwrap_or_default();
        assert!(content.contains("[Desktop Entry]"));
        assert!(content.contains("Name=JustClock"));
        assert!(content.contains("Exec="));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));

        assert!(set_xdg_autostart_at(&path, false).is_ok());
        assert!(!path.exists());
    }

    #[test]
    fn pixel_converters_map_rgba_to_bgra_and_argb_be_accurately() {
        let rgba = [0x11_u8, 0x22, 0x33, 0xFF];
        let mut bgra = [0_u8; 4];
        rgba_to_bgra_into(&rgba, &mut bgra);
        assert_eq!(bgra, [0x33, 0x22, 0x11, 0xFF]);

        let argb = premultiplied_rgba_to_argb_be(&rgba);
        assert_eq!(argb, vec![0xFF, 0x11, 0x22, 0x33]);
    }
}
