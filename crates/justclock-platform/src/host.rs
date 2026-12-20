use justclock_core::RectI32;

/// Metadata for a connected display monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub bounds: RectI32,
    pub work_area: RectI32,
    pub dpi_scale: f32,
    pub is_primary: bool,
}

/// Snapshot of tray menu states synchronized with the OS tray controller.
#[derive(Debug, Clone)]
pub struct TrayState {
    pub locked: bool,
    pub visible: bool,
    pub always_on_top: bool,
    pub start_with_windows: bool,
    pub active_preset_id: String,
    pub presets: Vec<(String, String)>, // (id, display_name)
}

/// Events produced by the platform window / tray loop and handled by `justclock-app`.
#[derive(Debug, Clone)]
pub enum PlatformEvent {
    OpenSettings,
    QuickSelectPreset(String),
    ToggleLock,
    ToggleAlwaysOnTop,
    ToggleAutostart,
    DisplayChanged,
    TaskbarRecreated,
    SessionLockChanged(bool),
    WindowMoved { x: i32, y: i32 },
    IpcPayload(String),
    Exit,
}

/// Magic identifier for `WM_COPYDATA` IPC messages between `--settings` and the main clock window.
pub const IPC_COPYDATA_MAGIC: usize = 0x4A43_4C4B; // "JCLK"
