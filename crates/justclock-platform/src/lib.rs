pub mod error;
pub mod host;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
mod tray_menu;
#[cfg(unix)]
pub mod unix_common;
#[cfg(windows)]
pub mod win32;

pub use error::PlatformError;
pub use host::{IPC_COPYDATA_MAGIC, MonitorInfo, PlatformEvent, TrayState};

#[cfg(windows)]
pub use win32::{
    SingleInstanceGuard, Win32OverlayHost as PlatformOverlayHost, Win32OverlayHost,
    enable_dpi_awareness, enumerate_monitors, find_running_overlay_hwnd,
    focus_existing_settings_window, is_fullscreen_app_active, open_folder_in_file_manager,
    send_ipc_payload, set_start_with_windows, signal_existing_instance_open_settings,
};

#[cfg(target_os = "linux")]
pub use linux::{
    LinuxOverlayHost as PlatformOverlayHost, LinuxOverlayHost, SingleInstanceGuard,
    enable_dpi_awareness, enumerate_monitors, find_running_overlay_hwnd,
    focus_existing_settings_window, is_fullscreen_app_active, open_folder_in_file_manager,
    send_ipc_payload, set_start_with_windows, signal_existing_instance_open_settings,
};

#[cfg(target_os = "macos")]
pub use macos::{
    MacOverlayHost as PlatformOverlayHost, MacOverlayHost, SingleInstanceGuard,
    enable_dpi_awareness, enumerate_monitors, find_running_overlay_hwnd,
    focus_existing_settings_window, is_fullscreen_app_active, open_folder_in_file_manager,
    send_ipc_payload, set_start_with_windows, signal_existing_instance_open_settings,
};
