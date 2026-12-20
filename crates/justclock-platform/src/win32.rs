#![cfg(windows)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::time::{Duration, Instant};

use justclock_core::{RectI32, ZOrderMode};
use windows::Win32::Foundation::{
    BOOL, COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND,
    LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFOEXW, ReleaseDC,
    SelectObject,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GWLP_HWNDPARENT, GWL_EXSTYLE,
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, HICON, HTCAPTION,
    HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, ICONINFO, IDC_ARROW, IsWindowVisible, KillTimer,
    LoadCursorW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SMTO_ABORTIFHUNG, SW_HIDE, SW_RESTORE, SW_SHOWNA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_COPYDATA, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCHITTEST,
    WM_NCLBUTTONDOWN, WM_NCRBUTTONUP, WM_RBUTTONUP, WM_TIMER, WM_WINDOWPOSCHANGING,
    WM_WTSSESSION_CHANGE, WINDOWPOS, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::core::{PCWSTR, w};

use crate::error::PlatformError;
use crate::host::{IPC_COPYDATA_MAGIC, MonitorInfo, PlatformEvent, TrayState};

const WM_TRAY_CALLBACK: u32 = WM_APP + 10;
const WM_OPEN_SETTINGS_SIGNAL: u32 = WM_APP + 11;
const WM_WAKE_LOOP: u32 = WM_APP + 12;
const TIMER_WAKE_ID: usize = 1;

struct WindowCallbackState {
    z_order: ZOrderMode,
    locked: bool,
    is_dragging: bool,
    session_locked: bool,
    taskbar_created_msg: u32,
    tray_icon: HICON,
    last_tray_open: Option<Instant>,
    tray_state: TrayState,
    pending_events: Vec<PlatformEvent>,
}

thread_local! {
    static CB_STATE: RefCell<Option<WindowCallbackState>> = const { RefCell::new(None) };
}

/// Guard keeping a Win32 single-instance mutex alive for the lifetime of the main process.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Result<Self, PlatformError> {
        // SAFETY: CreateMutexW takes valid null-terminated UTF-16 name and returns a handle we own and close on Drop.
        let handle = unsafe { CreateMutexW(None, false, w!("Local\\JustClock_SingleInstance_v1")) }
            .map_err(|e| PlatformError::Win32 {
                api: "CreateMutexW",
                code: e.code().0 as u32,
            })?;
        // SAFETY: GetLastError reads thread-local Win32 status right after CreateMutexW.
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            // SAFETY: CloseHandle releases the duplicate handle we just opened.
            let _ = unsafe { CloseHandle(handle) };
            return Err(PlatformError::AlreadyRunning);
        }
        Ok(Self { handle })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: Handle was created by CreateMutexW and is closed exactly once on Drop.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Enables Per-Monitor DPI Awareness v2 for razor-sharp rendering across mixed 1080p/4K displays.
pub fn enable_dpi_awareness() {
    // SAFETY: Calling SetProcessDpiAwarenessContext once at startup is safe and side-effect bounded.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Opens a directory in Windows Explorer.
pub fn open_folder_in_file_manager(dir: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

/// Enumerates all active Windows monitors with bounds, work area, and effective DPI scale.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        // SAFETY: lparam points to our local `Vec<MonitorInfo>` for the duration of EnumDisplayMonitors.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: info is properly initialized with cbSize set.
        if unsafe { GetMonitorInfoW(hmon, ptr::from_mut(&mut info.monitorInfo)) }.as_bool() {
            let mut dpi_x = 96_u32;
            let mut dpi_y = 96_u32;
            // SAFETY: hmon is a valid monitor handle provided by EnumDisplayMonitors.
            let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            let r = info.monitorInfo.rcMonitor;
            let w = info.monitorInfo.rcWork;
            let raw_name = &info.szDevice;
            let nul_pos = raw_name.iter().position(|&c| c == 0).unwrap_or(raw_name.len());
            let name = String::from_utf16_lossy(&raw_name[..nul_pos]);
            let index = list.len();
            list.push(MonitorInfo {
                index,
                name,
                bounds: RectI32 {
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                },
                work_area: RectI32 {
                    x: w.left,
                    y: w.top,
                    w: w.right - w.left,
                    h: w.bottom - w.top,
                },
                dpi_scale: (dpi_x as f32 / 96.0).clamp(1.0, 3.0),
                is_primary: (info.monitorInfo.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    // SAFETY: enum_proc only borrows `monitors` during the synchronous EnumDisplayMonitors call.
    let _ = unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(ptr::from_mut(&mut monitors) as isize),
        )
    };

    if monitors.is_empty() {
        monitors.push(MonitorInfo {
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
            dpi_scale: 1.0,
            is_primary: true,
        });
    }
    monitors
}

/// Configures or removes the HKCU Run entry so JustClock starts automatically with Windows.
pub fn set_start_with_windows(enable: bool) -> Result<(), PlatformError> {
    let mut key = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: Valid null-terminated registry path under HKCU.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status.is_err() {
        return Err(PlatformError::Win32 {
            api: "RegOpenKeyExW",
            code: status.0,
        });
    }

    let result = if enable {
        let exe = std::env::current_exe().map_err(|_| PlatformError::Win32 {
            api: "current_exe",
            code: 0,
        })?;
        let quoted = format!("\"{}\"", exe.display());
        let wide: Vec<u16> = quoted.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is null-terminated UTF-16 bytes matching `wide.len() * 2`.
        let byte_slice =
            unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        let res = unsafe { RegSetValueExW(key, w!("JustClock"), 0, REG_SZ, Some(byte_slice)) };
        if res.is_err() {
            Err(PlatformError::Win32 {
                api: "RegSetValueExW",
                code: res.0,
            })
        } else {
            Ok(())
        }
    } else {
        // SAFETY: Deleting a missing value is harmless; ignore ERROR_FILE_NOT_FOUND.
        let _ = unsafe { RegDeleteValueW(key, w!("JustClock")) };
        Ok(())
    };

    // SAFETY: Close key opened by RegOpenKeyExW.
    let _ = unsafe { RegCloseKey(key) };
    result
}

/// Brings an already-open JustClock settings window to the foreground, if present.
pub fn focus_existing_settings_window() -> bool {
    // SAFETY: Read-only Win32 lookup by exact window title, then restores and focuses if found.
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), w!("JustClock — Settings"))
            && !hwnd.is_invalid()
        {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

/// Finds the raw HWND of a running JustClock desktop overlay window, or returns `0`.
#[must_use]
pub fn find_running_overlay_hwnd() -> isize {
    // SAFETY: Read-only Win32 window lookup by our unique class name.
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("JustClockOverlay"), PCWSTR::null())
            && !hwnd.is_invalid()
        {
            return hwnd.0 as isize;
        }
    }
    0
}

/// Signals an already-running JustClock main overlay process to open or focus its Settings window.
pub fn signal_existing_instance_open_settings() -> bool {
    // SAFETY: Finds our existing overlay window by class name and posts our private WM_APP signal.
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("JustClockOverlay"), PCWSTR::null())
            && !hwnd.is_invalid()
        {
            return PostMessageW(hwnd, WM_OPEN_SETTINGS_SIGNAL, WPARAM(0), LPARAM(0)).is_ok();
        }
    }
    false
}

/// Returns `true` when another foreground application (such as a fullscreen game or video player)
/// completely covers `monitor`, excluding Windows desktop shell hosts and our own overlay window.
#[must_use]
pub fn is_fullscreen_app_active(monitor: RectI32, own_hwnd: isize) -> bool {
    // SAFETY: Read-only Win32 queries on the current foreground HWND.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || (fg.0 as isize) == own_hwnd || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        let mut class_buf = [0_u16; 64];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        r.left <= monitor.x
            && r.top <= monitor.y
            && r.right >= monitor.x + monitor.w
            && r.bottom >= monitor.y + monitor.h
    }
}

/// Sends a UTF-8 JSON IPC payload to the running main clock window via `WM_COPYDATA`.
pub fn send_ipc_payload(target_hwnd: isize, payload: &str) -> Result<(), PlatformError> {
    if target_hwnd == 0 {
        return Err(PlatformError::InvalidHandle);
    }
    let hwnd = HWND(target_hwnd as *mut c_void);
    let bytes = payload.as_bytes();
    let cds = COPYDATASTRUCT {
        dwData: IPC_COPYDATA_MAGIC,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr() as *mut c_void,
    };
    let mut result = 0_usize;
    // SAFETY: `cds` and `bytes` remain alive for the entire synchronous SendMessageTimeoutW call.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(ptr::from_ref(&cds) as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut result),
        )
    };
    if ok.0 == 0 {
        return Err(PlatformError::Win32 {
            api: "SendMessageTimeoutW",
            code: 0,
        });
    }
    Ok(())
}

/// Native Win32 transparent layered overlay window + System Tray icon host.
pub struct Win32OverlayHost {
    hwnd: HWND,
    tray_icon: HICON,
    mem_dc: HDC,
    dib_bitmap: HBITMAP,
    dib_old_bitmap: HGDIOBJ,
    dib_bits: *mut u8,
    dib_w: u32,
    dib_h: u32,
    pos_x: i32,
    pos_y: i32,
}

impl Win32OverlayHost {
    pub fn create(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        z_order: ZOrderMode,
        locked: bool,
        tray_state: TrayState,
    ) -> Result<Self, PlatformError> {
        // SAFETY: RegisterWindowMessageW registers the standard Explorer restart broadcast message.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let tray_icon = create_procedural_clock_icon();

        CB_STATE.with(|cell| {
            *cell.borrow_mut() = Some(WindowCallbackState {
                z_order,
                locked,
                is_dragging: false,
                session_locked: false,
                taskbar_created_msg,
                tray_icon,
                last_tray_open: None,
                tray_state,
                pending_events: Vec::new(),
            });
        });

        // SAFETY: GetModuleHandleW(None) returns the current executable module handle.
        let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| PlatformError::Win32 {
            api: "GetModuleHandleW",
            code: e.code().0 as u32,
        })?;
        let hinstance = HINSTANCE(hmodule.0);

        let class_name = w!("JustClockOverlay");
        // SAFETY: LoadCursorW with system cursor ID is safe.
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            lpszClassName: class_name,
            ..Default::default()
        };
        // SAFETY: wc is fully initialized with static class name and valid WndProc.
        unsafe { RegisterClassExW(&wc) };

        let mut ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if locked {
            ex_style |= WS_EX_TRANSPARENT;
        }
        if z_order == ZOrderMode::AlwaysOnTop {
            ex_style |= WS_EX_TOPMOST;
        }

        // SAFETY: Creates our frameless layered overlay window on the current thread.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                class_name,
                w!("JustClock"),
                WS_POPUP,
                x,
                y,
                width.max(1) as i32,
                height.max(1) as i32,
                None,
                None,
                hinstance,
                None,
            )
        }
        .map_err(|e| PlatformError::Win32 {
            api: "CreateWindowExW",
            code: e.code().0 as u32,
        })?;

        add_tray_icon(hwnd, tray_icon);
        // SAFETY: Subscribes our owned overlay HWND to Windows Lock/Unlock session notifications.
        let _ = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) };

        let host = Self {
            hwnd,
            tray_icon,
            mem_dc: HDC::default(),
            dib_bitmap: HBITMAP::default(),
            dib_old_bitmap: HGDIOBJ::default(),
            dib_bits: ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            pos_x: x,
            pos_y: y,
        };

        host.apply_z_order(z_order);
        host.set_visible(true);
        Ok(host)
    }

    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    pub fn set_visible(&self, visible: bool) {
        // SAFETY: self.hwnd is valid for the lifetime of Win32OverlayHost.
        let _ = unsafe { ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
    }

    /// Updates the cached target position; applied atomically on the next `present_premultiplied_rgba`.
    pub fn set_position(&mut self, x: i32, y: i32) {
        let dragging = CB_STATE.with(|cell| cell.borrow().as_ref().is_some_and(|st| st.is_dragging));
        if dragging {
            return;
        }
        self.pos_x = x;
        self.pos_y = y;
    }

    pub fn set_locked(&self, locked: bool) {
        CB_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.locked = locked;
                st.tray_state.locked = locked;
            }
        });
        // SAFETY: Toggles WS_EX_TRANSPARENT cleanly on our owned HWND and flushes cached window frame style.
        unsafe {
            let current = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let next = if locked {
                current | (WS_EX_TRANSPARENT.0 as isize)
            } else {
                current & !(WS_EX_TRANSPARENT.0 as isize)
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                self.hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn apply_z_order(&self, mode: ZOrderMode) {
        CB_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.z_order = mode;
            }
        });

        match mode {
            ZOrderMode::Desktop => {
                // Anchor owner to Progman / desktop SHELLDLL_DefView host so the clock survives
                // Win + D ("Show Desktop") on Windows 10 & Windows 11 24H2+.
                let owner = find_desktop_owner_hwnd().unwrap_or_default();
                // SAFETY: Setting GWLP_HWNDPARENT changes window ownership without breaking UpdateLayeredWindow.
                unsafe {
                    SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, owner.0 as isize);
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_BOTTOM,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            ZOrderMode::Normal => {
                // SAFETY: Clears desktop ownership and places in normal Z-order.
                unsafe {
                    SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, 0);
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            ZOrderMode::AlwaysOnTop => {
                // SAFETY: Clears desktop ownership and sets topmost Z-order without activating.
                unsafe {
                    SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, 0);
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    pub fn update_tray_state(&self, state: TrayState) {
        CB_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.tray_state = state;
            }
        });
    }

    /// Presents a premultiplied RGBA pixel buffer to the layered window with per-pixel alpha.
    pub fn present_premultiplied_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), PlatformError> {
        if width == 0 || height == 0 || rgba.len() < (width as usize * height as usize * 4) {
            return Ok(());
        }
        self.ensure_dib(width, height)?;

        let pixel_count = (width as usize) * (height as usize);
        // SAFETY: `self.dib_bits` points to a valid `width * height * 4` byte DIB buffer created by CreateDIBSection.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.dib_bits, pixel_count * 4) };
        for (out_px, in_px) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0.iter())
        {
            // Convert premultiplied RGBA -> premultiplied BGRA expected by UpdateLayeredWindow.
            out_px[0] = in_px[2];
            out_px[1] = in_px[1];
            out_px[2] = in_px[0];
            out_px[3] = in_px[3];
        }

        let dragging = CB_STATE.with(|cell| cell.borrow().as_ref().is_some_and(|st| st.is_dragging));
        let dst_pt = POINT {
            x: self.pos_x,
            y: self.pos_y,
        };
        let dst_opt = (!dragging).then_some(ptr::from_ref(&dst_pt));
        let src_pt = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: width as i32,
            cy: height as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };

        // SAFETY: `self.mem_dc` has `self.dib_bitmap` selected and dimensions match `size`.
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let res = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                dst_opt,
                Some(&size),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(HWND::default(), screen_dc);
            if res.is_err() {
                return Err(PlatformError::Win32 {
                    api: "UpdateLayeredWindow",
                    code: GetLastError().0,
                });
            }
        }
        Ok(())
    }

    /// Blocks efficiently with near-0% CPU until a Windows message arrives or `timeout` elapses.
    /// Returns `(should_continue, collected_events)`.
    pub fn wait_and_pump(&self, timeout: Duration) -> (bool, Vec<PlatformEvent>) {
        // Return immediately if an event was already queued by a prior dispatched message.
        let pre = drain_events();
        if !pre.is_empty() {
            return (true, pre);
        }

        let ms = timeout.as_millis().clamp(1, 60_000) as u32;
        // SAFETY: Arming a Win32 timer on our owned HWND wakes GetMessageW at the exact boundary.
        unsafe {
            SetTimer(self.hwnd, TIMER_WAKE_ID, ms, None);
        }

        let mut msg = MSG::default();
        // Wait for at least one message (timer wake, tray click, WM_COPYDATA, drag, or quit).
        // SAFETY: GetMessageW blocks cleanly inside the OS kernel with zero CPU polling.
        let status = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, HWND::default(), 0, 0)
        };
        // SAFETY: Disarm the one-shot wake timer immediately so stale timer ticks do not fire.
        let _ = unsafe { KillTimer(self.hwnd, TIMER_WAKE_ID) };
        if status.0 <= 0 {
            let events = drain_events();
            return (false, events);
        }

        // SAFETY: Dispatch the first message, then drain any additional queued messages immediately.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    return (false, drain_events());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        (true, drain_events())
    }

    fn ensure_dib(&mut self, width: u32, height: u32) -> Result<(), PlatformError> {
        if self.dib_w == width && self.dib_h == height && !self.dib_bits.is_null() {
            return Ok(());
        }
        self.release_dib();

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        // SAFETY: Allocates a compatible memory DC and top-down 32-bit DIB section owned by `self`.
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| {
                    let _ = DeleteDC(mem_dc);
                    ReleaseDC(HWND::default(), screen_dc);
                    PlatformError::Win32 {
                        api: "CreateDIBSection",
                        code: e.code().0 as u32,
                    }
                })?;
            let old_bitmap = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
            ReleaseDC(HWND::default(), screen_dc);

            self.mem_dc = mem_dc;
            self.dib_bitmap = bitmap;
            self.dib_old_bitmap = old_bitmap;
            self.dib_bits = bits.cast::<u8>();
            self.dib_w = width;
            self.dib_h = height;
        }
        Ok(())
    }

    fn release_dib(&mut self) {
        // SAFETY: Restores the original stock GDI bitmap before deleting our DIB and DC to prevent GDI handle leaks.
        unsafe {
            if !self.mem_dc.is_invalid() && !self.dib_old_bitmap.is_invalid() {
                SelectObject(self.mem_dc, self.dib_old_bitmap);
                self.dib_old_bitmap = HGDIOBJ::default();
            }
            if !self.dib_bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.dib_bitmap.0));
                self.dib_bitmap = HBITMAP::default();
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC::default();
            }
        }
        self.dib_bits = ptr::null_mut();
        self.dib_w = 0;
        self.dib_h = 0;
    }
}

impl Drop for Win32OverlayHost {
    fn drop(&mut self) {
        remove_tray_icon(self.hwnd);
        self.release_dib();
        // SAFETY: Unregisters WTS notification and destroys our owned icon and window cleanly on exit.
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = WTSUnRegisterSessionNotification(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.tray_icon.is_invalid() {
                let _ = DestroyIcon(self.tray_icon);
            }
        }
    }
}

fn drain_events() -> Vec<PlatformEvent> {
    CB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            std::mem::take(&mut st.pending_events)
        } else {
            Vec::new()
        }
    })
}

fn push_event(ev: PlatformEvent) {
    CB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.pending_events.push(ev);
        }
    });
}

/// Finds the desktop host window (`Progman` or the `WorkerW` containing `SHELLDLL_DefView`)
/// so setting `GWLP_HWNDPARENT` pins our clock to the desktop across `Win + D` on Win10 & Win11 24H2.
fn find_desktop_owner_hwnd() -> Option<HWND> {
    // SAFETY: Read-only Win32 window queries for Progman / SHELLDLL_DefView.
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        if FindWindowExW(progman, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
            return Some(progman);
        }

        let mut found = HWND::default();
        unsafe extern "system" fn find_worker_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: lparam points to our local `HWND` slot during EnumWindows.
            let target = unsafe { &mut *(lparam.0 as *mut HWND) };
            // SAFETY: Read-only child lookup for SHELLDLL_DefView.
            if unsafe { FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), PCWSTR::null()) }
                .is_ok()
            {
                *target = hwnd;
                return BOOL(0);
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(find_worker_proc), LPARAM(ptr::from_mut(&mut found) as isize));
        if !found.is_invalid() {
            Some(found)
        } else {
            Some(progman)
        }
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER | WM_WAKE_LOOP => LRESULT(0),
        WM_WINDOWPOSCHANGING => {
            let enforce_bottom = CB_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|st| st.z_order == ZOrderMode::Desktop && !st.is_dragging)
            });
            if enforce_bottom && lparam.0 != 0 {
                // SAFETY: Windows passes a valid `*mut WINDOWPOS` in `lparam` for WM_WINDOWPOSCHANGING.
                let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                pos.hwndInsertAfter = HWND_BOTTOM;
                pos.flags |= SWP_NOACTIVATE;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let locked = CB_STATE.with(|cell| {
                cell.borrow().as_ref().is_some_and(|st| st.locked)
            });
            if locked {
                // SAFETY: Standard Win32 hit-test fallback when locked.
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            LRESULT(HTCAPTION as isize)
        }
        WM_LBUTTONDOWN => {
            let locked = CB_STATE.with(|cell| {
                cell.borrow().as_ref().is_some_and(|st| st.locked)
            });
            if !locked {
                // SAFETY: Initiates native OS window dragging cleanly when unlocked.
                unsafe {
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            show_context_menu(hwnd);
            LRESULT(0)
        }
        WM_ENTERSIZEMOVE => {
            CB_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.is_dragging = true;
                }
            });
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            CB_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.is_dragging = false;
                }
            });
            let mut r = RECT::default();
            // SAFETY: Queries final moved position of our owned HWND and wakes message loop.
            if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
                push_event(PlatformEvent::WindowMoved { x: r.left, y: r.top });
                let _ = unsafe { PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0)) };
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            push_event(PlatformEvent::DisplayChanged);
            // SAFETY: Post a lightweight wake message so GetMessageW returns immediately.
            let _ = unsafe { PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0)) };
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            let code = wparam.0 as u32;
            if code == WTS_SESSION_LOCK || code == WTS_SESSION_UNLOCK {
                let locked_now = code == WTS_SESSION_LOCK;
                CB_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.session_locked = locked_now;
                    }
                });
                push_event(PlatformEvent::SessionLockChanged(locked_now));
                // SAFETY: Wake main loop immediately on lock/unlock transition.
                let _ = unsafe { PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0)) };
            }
            LRESULT(0)
        }
        WM_OPEN_SETTINGS_SIGNAL => {
            push_event(PlatformEvent::OpenSettings);
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam.0 as u32) & 0xFFFF;
            match ev {
                WM_RBUTTONUP => show_context_menu(hwnd),
                WM_LBUTTONUP => {
                    let allow = CB_STATE.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            let ok = st
                                .last_tray_open
                                .is_none_or(|t| t.elapsed() > Duration::from_millis(380));
                            if ok {
                                st.last_tray_open = Some(Instant::now());
                            }
                            ok
                        } else {
                            false
                        }
                    });
                    if allow {
                        push_event(PlatformEvent::OpenSettings);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            if lparam.0 != 0 {
                // SAFETY: Windows passes a valid `*const COPYDATASTRUCT` for WM_COPYDATA.
                let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
                if cds.dwData == IPC_COPYDATA_MAGIC && !cds.lpData.is_null() && cds.cbData > 0 {
                    // SAFETY: `lpData` points to `cbData` readable bytes for the duration of WM_COPYDATA.
                    let slice = unsafe {
                        std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize)
                    };
                    if let Ok(text) = std::str::from_utf8(slice) {
                        push_event(PlatformEvent::IpcPayload(text.to_owned()));
                        // SAFETY: WM_COPYDATA is a sent (non-queued) message; posting WM_WAKE_LOOP
                        // breaks GetMessageW out of sleep immediately so the clock repaints in <1ms.
                        let _ = unsafe { PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0)) };
                    }
                    return LRESULT(1);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: Ends message loop when window is destroyed.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            let recreated_icon = CB_STATE.with(|cell| {
                cell.borrow().as_ref().and_then(|st| {
                    if st.taskbar_created_msg != 0 && msg == st.taskbar_created_msg {
                        Some(st.tray_icon)
                    } else {
                        None
                    }
                })
            });
            if let Some(icon) = recreated_icon {
                add_tray_icon(hwnd, icon);
                push_event(PlatformEvent::TaskbarRecreated);
                // SAFETY: Wake main loop to re-anchor Desktop Z-order after Explorer restarts.
                let _ = unsafe { PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0)) };
                return LRESULT(0);
            }
            // SAFETY: Standard fallback for unhandled Win32 messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn show_context_menu(hwnd: HWND) {
    let tray_state = CB_STATE.with(|cell| cell.borrow().as_ref().map(|st| st.tray_state.clone()));
    let Some(st) = tray_state else {
        return;
    };

    if let Some(event) = crate::tray_menu::show_modern_tray_menu(hwnd, &st) {
        let is_exit = matches!(event, PlatformEvent::Exit);
        push_event(event);
        // SAFETY: Signals the main message loop (or exits cleanly) for our owned overlay HWND.
        unsafe {
            if is_exit {
                PostQuitMessage(0);
            }
            let _ = PostMessageW(hwnd, WM_WAKE_LOOP, WPARAM(0), LPARAM(0));
        }
    }
}

fn add_tray_icon(hwnd: HWND, icon: HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    let tip = "JustClock — Click for Settings, Right-Click for Menu";
    for (dst, ch) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = ch;
    }
    // SAFETY: Registers tray icon with Shell_NotifyIconW for our owned HWND.
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    // SAFETY: Removes tray icon registered by add_tray_icon.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

/// Draws a crisp 32x32 procedural clock icon (dark dial + ivory ring + gold hands) for the tray.
fn create_procedural_clock_icon() -> HICON {
    const SIZE_PX: i32 = 32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE_PX,
            biHeight: -SIZE_PX,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    // SAFETY: Creates temporary DIB + mask bitmaps, builds an HICON via CreateIconIndirect, then frees bitmaps.
    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mut bits: *mut c_void = ptr::null_mut();
        let Ok(color_bmp) = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            ReleaseDC(HWND::default(), screen_dc);
            return HICON::default();
        };

        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(
                bits.cast::<u8>(),
                (SIZE_PX * SIZE_PX * 4) as usize,
            );
            let cx = 15.5_f32;
            let cy = 15.5_f32;
            for y in 0..SIZE_PX {
                for x in 0..SIZE_PX {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let idx = ((y * SIZE_PX + x) * 4) as usize;
                    // Outer dark circle + ivory ring + warm gold hands (10:10 iconic pose).
                    let mut bgra = [0_u8; 4];
                    if dist <= 14.5 {
                        bgra = [26, 22, 20, 245]; // Deep charcoal fill
                    }
                    if (11.5..=14.2).contains(&dist) {
                        bgra = [235, 243, 247, 255]; // Ivory bezel
                    }
                    // Hour hand (pointing up-left ~10 o'clock).
                    let hx = -0.82_f32;
                    let hy = -0.57_f32;
                    let h_proj = dx * hx + dy * hy;
                    let h_perp = (dx * hy - dy * hx).abs();
                    if (0.0..=7.0).contains(&h_proj) && h_perp <= 1.4 {
                        bgra = [235, 243, 247, 255];
                    }
                    // Minute hand (pointing up-right ~2 o'clock).
                    let mx = 0.78_f32;
                    let my = -0.62_f32;
                    let m_proj = dx * mx + dy * my;
                    let m_perp = (dx * my - dy * mx).abs();
                    if (0.0..=9.8).contains(&m_proj) && m_perp <= 1.25 {
                        bgra = [245, 244, 244, 255]; // Crisp white minute hand
                    }
                    if dist <= 2.2 {
                        bgra = [245, 244, 244, 255];
                    }
                    pixels[idx..idx + 4].copy_from_slice(&bgra);
                }
            }
        }

        let mask_bmp = windows::Win32::Graphics::Gdi::CreateBitmap(SIZE_PX, SIZE_PX, 1, 1, None);
        let ii = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        ReleaseDC(HWND::default(), screen_dc);
        icon
    }
}
