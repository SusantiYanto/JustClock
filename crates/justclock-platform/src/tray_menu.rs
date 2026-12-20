#![cfg(windows)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap, fontdb,
};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path as SkiaPath, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, LoadCursorW, MA_NOACTIVATE, MSG, RegisterClassExW, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetCursor, SetForegroundWindow,
    SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WA_INACTIVE,
    WM_ACTIVATE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::host::{PlatformEvent, TrayState};

const UI_MEDIUM_TTF: &[u8] = include_bytes!("../../../assets/fonts/PlusJakartaSans-Medium.ttf");
const UI_SEMIBOLD_TTF: &[u8] = include_bytes!("../../../assets/fonts/PlusJakartaSans-SemiBold.ttf");

// Swiss Minimalist Monochrome Dark palette (exact match to justclock-ui/src/style.rs).
const COL_CARD_BG: [u8; 4] = [24, 24, 28, 246];
const COL_CARD_BORDER: [u8; 4] = [54, 54, 64, 255];
const COL_CARD_SHEEN: [u8; 4] = [255, 255, 255, 16];
const COL_DIVIDER: [u8; 4] = [44, 44, 53, 255];
const COL_ROW_HOVER: [u8; 4] = [42, 42, 50, 255];
const COL_ROW_ACTIVE: [u8; 4] = [255, 255, 255, 20];
const COL_EXIT_HOVER_BG: [u8; 4] = [239, 68, 68, 36];
const COL_EXIT_HOVER_FG: [u8; 4] = [248, 113, 113, 255];
const COL_TEXT_PRIMARY: [u8; 4] = [244, 244, 246, 255];
const COL_TEXT_SECONDARY: [u8; 4] = [156, 156, 168, 255];
const COL_TEXT_MUTED: [u8; 4] = [116, 116, 128, 255];
const COL_ICON_DEFAULT: [u8; 4] = [180, 180, 192, 255];
const COL_ACCENT_FILL: [u8; 4] = [244, 244, 246, 255];
const COL_ACCENT_INK: [u8; 4] = [18, 18, 20, 255];
const COL_TOGGLE_OFF_BG: [u8; 4] = [40, 40, 48, 255];
const COL_TOGGLE_OFF_BORDER: [u8; 4] = [66, 66, 76, 255];
const COL_TOGGLE_OFF_KNOB: [u8; 4] = [142, 142, 154, 255];
const COL_STATUS_LIVE: [u8; 4] = [52, 211, 153, 255];
const COL_STATUS_OFF: [u8; 4] = [100, 116, 139, 255];
const COL_BADGE_BG: [u8; 4] = [38, 38, 46, 255];
const COL_SCROLL_TRACK: [u8; 4] = [255, 255, 255, 12];
const COL_SCROLL_THUMB: [u8; 4] = [255, 255, 255, 68];

// Logical 8pt-aligned geometry constants.
const SHADOW_PAD: f32 = 14.0;
const CARD_RADIUS: f32 = 12.0;
const ROW_RADIUS: f32 = 7.0;
const CARD_PAD_X: f32 = 6.0;

const MAIN_W: f32 = 252.0;
const HEADER_H: f32 = 52.0;
const DIVIDER_H: f32 = 9.0;
const ROW_H: f32 = 34.0;
const BOTTOM_PAD: f32 = 6.0;

const SUB_W: f32 = 232.0;
const SUB_HEADER_H: f32 = 32.0;
const SUB_ROW_H: f32 = 30.0;
const SUB_MAX_VISIBLE_ROWS: usize = 10;
const SUB_BOTTOM_PAD: f32 = 6.0;
const SUB_GAP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MainItem {
    Settings,
    Designs,
    LockPosition,
    AlwaysOnTop,
    StartWithWindows,
    Exit,
}

impl MainItem {
    const ALL: [Self; 6] = [
        Self::Settings,
        Self::Designs,
        Self::LockPosition,
        Self::AlwaysOnTop,
        Self::StartWithWindows,
        Self::Exit,
    ];

    fn index(self) -> usize {
        match self {
            Self::Settings => 0,
            Self::Designs => 1,
            Self::LockPosition => 2,
            Self::AlwaysOnTop => 3,
            Self::StartWithWindows => 4,
            Self::Exit => 5,
        }
    }

    fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }
}

struct MainLayout {
    card_w: f32,
    card_h: f32,
    dividers_y: [f32; 3],
    rows: [(MainItem, f32); 6],
}

impl MainLayout {
    fn compute() -> Self {
        let mut y = HEADER_H;
        let div0 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_settings = y;
        y += ROW_H;
        let r_designs = y;
        y += ROW_H;

        let div1 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_lock = y;
        y += ROW_H;
        let r_top = y;
        y += ROW_H;
        let r_auto = y;
        y += ROW_H;

        let div2 = y + DIVIDER_H * 0.5;
        y += DIVIDER_H;

        let r_exit = y;
        y += ROW_H + BOTTOM_PAD;

        Self {
            card_w: MAIN_W,
            card_h: y,
            dividers_y: [div0, div1, div2],
            rows: [
                (MainItem::Settings, r_settings),
                (MainItem::Designs, r_designs),
                (MainItem::LockPosition, r_lock),
                (MainItem::AlwaysOnTop, r_top),
                (MainItem::StartWithWindows, r_auto),
                (MainItem::Exit, r_exit),
            ],
        }
    }

    fn hit_test(&self, lx: f32, ly: f32) -> Option<MainItem> {
        if lx < CARD_PAD_X || lx > self.card_w - CARD_PAD_X {
            return None;
        }
        for (item, ry) in self.rows {
            if ly >= ry && ly < ry + ROW_H {
                return Some(item);
            }
        }
        None
    }

    fn designs_row_y(&self) -> f32 {
        self.rows[1].1
    }
}

struct SubLayout {
    card_w: f32,
    card_h: f32,
    list_top: f32,
    list_h: f32,
    visible_rows: usize,
    max_scroll: f32,
}

impl SubLayout {
    fn compute(preset_count: usize) -> Self {
        let visible_rows = preset_count.clamp(1, SUB_MAX_VISIBLE_ROWS);
        let list_h = visible_rows as f32 * SUB_ROW_H;
        let total_content_h = preset_count as f32 * SUB_ROW_H;
        let max_scroll = (total_content_h - list_h).max(0.0);
        Self {
            card_w: SUB_W,
            card_h: SUB_HEADER_H + 4.0 + list_h + SUB_BOTTOM_PAD,
            list_top: SUB_HEADER_H + 4.0,
            list_h,
            visible_rows,
            max_scroll,
        }
    }

    fn hit_test(&self, lx: f32, ly: f32, scroll_y: f32, preset_count: usize) -> Option<usize> {
        if lx < CARD_PAD_X
            || lx > self.card_w - CARD_PAD_X
            || ly < self.list_top
            || ly >= self.list_top + self.list_h
        {
            return None;
        }
        let rel = (ly - self.list_top) + scroll_y;
        if rel < 0.0 {
            return None;
        }
        let idx = (rel / SUB_ROW_H).floor() as usize;
        (idx < preset_count).then_some(idx)
    }
}

struct MenuFonts {
    font_system: FontSystem,
    swash_cache: SwashCache,
}

impl MenuFonts {
    /// Initializes an ultra-fast isolated FontSystem containing ONLY our 2 embedded UI fonts
    /// (< 1ms, zero system-font scanning overhead).
    fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_data(UI_MEDIUM_TTF.to_vec());
        db.load_font_data(UI_SEMIBOLD_TTF.to_vec());
        Self {
            font_system: FontSystem::new_with_locale_and_db("en-US".to_owned(), db),
            swash_cache: SwashCache::new(),
        }
    }
}

struct ActiveMenuSession {
    tray_state: TrayState,
    dpi_scale: f32,
    main_layout: MainLayout,
    sub_layout: SubLayout,
    main_hwnd: HWND,
    sub_hwnd: HWND,
    main_x: i32,
    main_y: i32,
    sub_x: i32,
    sub_y: i32,
    sub_visible: bool,
    hovered_main: Option<MainItem>,
    hovered_sub: Option<usize>,
    sub_scroll_y: f32,
    tracking_main_leave: bool,
    tracking_sub_leave: bool,
    fonts: MenuFonts,
    result: Option<PlatformEvent>,
    done: bool,
}

thread_local! {
    static MENU_SESSION: RefCell<Option<ActiveMenuSession>> = const { RefCell::new(None) };
    static MENU_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

/// Shows the custom monochrome dark JustClock tray popup menu at the current cursor position
/// and returns the chosen `PlatformEvent` (if any), freeing all UI resources immediately on close.
pub fn show_modern_tray_menu(owner: HWND, state: &TrayState) -> Option<PlatformEvent> {
    let mut pt = POINT::default();
    // SAFETY: GetCursorPos populates a valid stack POINT.
    let _ = unsafe { GetCursorPos(&mut pt) };

    let (work_left, work_top, work_right, work_bottom, dpi_scale) = monitor_work_and_dpi(pt);
    let main_layout = MainLayout::compute();
    let sub_layout = SubLayout::compute(state.presets.len());

    let main_win_w = ((main_layout.card_w + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let main_win_h = ((main_layout.card_h + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let sub_win_w = ((sub_layout.card_w + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let sub_win_h = ((sub_layout.card_h + SHADOW_PAD * 2.0) * dpi_scale).round() as i32;
    let pad_px = (SHADOW_PAD * dpi_scale).round() as i32;
    let card_w_px = (main_layout.card_w * dpi_scale).round() as i32;
    let card_h_px = (main_layout.card_h * dpi_scale).round() as i32;
    let sub_card_w_px = (sub_layout.card_w * dpi_scale).round() as i32;
    let sub_card_h_px = (sub_layout.card_h * dpi_scale).round() as i32;
    let gap_px = (SUB_GAP * dpi_scale).round() as i32;
    let margin_px = (8.0 * dpi_scale).round() as i32;

    // Position main card right above cursor (standard Windows taskbar tray feel), clamped to work area.
    let mut card_x = pt.x - card_w_px + (28.0 * dpi_scale).round() as i32;
    if card_x < work_left + margin_px {
        card_x = pt.x;
    }
    card_x = card_x.clamp(
        work_left + margin_px,
        (work_right - card_w_px - margin_px).max(work_left + margin_px),
    );

    let mut card_y = pt.y - card_h_px - (6.0 * dpi_scale).round() as i32;
    if card_y < work_top + margin_px {
        card_y = pt.y + (6.0 * dpi_scale).round() as i32;
    }
    card_y = card_y.clamp(
        work_top + margin_px,
        (work_bottom - card_h_px - margin_px).max(work_top + margin_px),
    );

    // Position Designs flyout on left if room (typical bottom-right tray), else right.
    let left_sub_card_x = card_x - gap_px - sub_card_w_px;
    let right_sub_card_x = card_x + card_w_px + gap_px;
    let sub_card_x = if left_sub_card_x >= work_left + margin_px {
        left_sub_card_x
    } else if right_sub_card_x + sub_card_w_px <= work_right - margin_px {
        right_sub_card_x
    } else {
        left_sub_card_x.clamp(
            work_left + margin_px,
            (work_right - sub_card_w_px - margin_px).max(work_left + margin_px),
        )
    };

    let designs_y_px = (main_layout.designs_row_y() * dpi_scale).round() as i32;
    let sub_card_y = (card_y + designs_y_px - (SUB_HEADER_H * dpi_scale).round() as i32).clamp(
        work_top + margin_px,
        (work_bottom - sub_card_h_px - margin_px).max(work_top + margin_px),
    );

    let main_x = card_x - pad_px;
    let main_y = card_y - pad_px;
    let sub_x = sub_card_x - pad_px;
    let sub_y = sub_card_y - pad_px;

    if !ensure_menu_window_classes() {
        return None;
    }

    // SAFETY: GetModuleHandleW(None) returns the current process HMODULE.
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None) }
        .map(HINSTANCE::from)
        .unwrap_or_default();

    // SAFETY: Creates short-lived layered topmost popup windows owned by our main clock HWND.
    let main_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("JustClockTrayMenuMain"),
            w!("JustClock Menu"),
            WS_POPUP,
            main_x,
            main_y,
            main_win_w,
            main_win_h,
            owner,
            None,
            hinstance,
            None,
        )
    }
    .ok()?;

    // SAFETY: Creates non-activating layered flyout submenu so clicking/scrolling never steals focus from main_hwnd.
    let sub_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("JustClockTrayMenuSub"),
            w!("JustClock Designs"),
            WS_POPUP,
            sub_x,
            sub_y,
            sub_win_w,
            sub_win_h,
            main_hwnd,
            None,
            hinstance,
            None,
        )
    }
    .unwrap_or_default();

    // Auto-scroll Designs flyout so the currently active preset is centered when opened.
    let initial_scroll = state
        .presets
        .iter()
        .position(|(id, _)| *id == state.active_preset_id)
        .map_or(0.0_f32, |idx| {
            let center_row = (sub_layout.visible_rows / 2) as f32;
            ((idx as f32 - center_row) * SUB_ROW_H).clamp(0.0, sub_layout.max_scroll)
        });

    let session = ActiveMenuSession {
        tray_state: state.clone(),
        dpi_scale,
        main_layout,
        sub_layout,
        main_hwnd,
        sub_hwnd,
        main_x,
        main_y,
        sub_x,
        sub_y,
        sub_visible: false,
        hovered_main: None,
        hovered_sub: None,
        sub_scroll_y: initial_scroll,
        tracking_main_leave: false,
        tracking_sub_leave: false,
        fonts: MenuFonts::new(),
        result: None,
        done: false,
    };

    MENU_SESSION.with(|cell| {
        *cell.borrow_mut() = Some(session);
    });

    paint_main_menu();

    // SAFETY: Brings our layered popup menu to foreground and displays it cleanly.
    unsafe {
        let _ = SetWindowPos(
            main_hwnd,
            HWND_TOPMOST,
            main_x,
            main_y,
            0,
            0,
            SWP_NOSIZE,
        );
        let _ = ShowWindow(main_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(main_hwnd);
    }

    // Modal popup message loop (same lifecycle as TrackPopupMenuEx): exits immediately on click, Esc, or click-outside.
    let mut msg = MSG::default();
    loop {
        let is_done = MENU_SESSION.with(|c| c.borrow().as_ref().is_none_or(|s| s.done));
        if is_done {
            break;
        }
        // SAFETY: Standard Win32 GetMessageW loop dispatching messages while popup is open.
        let status = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
        if status.0 <= 0 {
            break;
        }
        // SAFETY: Dispatches the dequeued Win32 message.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    MENU_SESSION.with(|cell| {
        let taken = cell.borrow_mut().take();
        if let Some(s) = taken {
            // SAFETY: Destroys both short-lived popup windows cleanly before returning.
            unsafe {
                if !s.sub_hwnd.is_invalid() {
                    let _ = DestroyWindow(s.sub_hwnd);
                }
                if !s.main_hwnd.is_invalid() {
                    let _ = DestroyWindow(s.main_hwnd);
                }
            }
            s.result
        } else {
            None
        }
    })
}

fn ensure_menu_window_classes() -> bool {
    MENU_CLASS_REGISTERED.with(|flag| {
        if *flag.borrow() {
            return true;
        }
        // SAFETY: Registers two lightweight Win32 popup window classes once per thread.
        unsafe {
            let Ok(hmod) = GetModuleHandleW(None) else {
                return false;
            };
            let hinst = HINSTANCE::from(hmod);
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let wc_main = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(main_menu_wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                lpszClassName: w!("JustClockTrayMenuMain"),
                ..Default::default()
            };
            let wc_sub = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(sub_menu_wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                lpszClassName: w!("JustClockTrayMenuSub"),
                ..Default::default()
            };

            let _ = RegisterClassExW(&wc_main);
            let _ = RegisterClassExW(&wc_sub);
            *flag.borrow_mut() = true;
            true
        }
    })
}

fn monitor_work_and_dpi(pt: POINT) -> (i32, i32, i32, i32, f32) {
    // SAFETY: Queries monitor work area and effective DPI for the monitor nearest `pt`.
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (l, t, r, b) = if GetMonitorInfoW(hmon, &mut info).as_bool() {
            (
                info.rcWork.left,
                info.rcWork.top,
                info.rcWork.right,
                info.rcWork.bottom,
            )
        } else {
            (0, 0, 1920, 1040)
        };
        let mut dpi_x = 96_u32;
        let mut dpi_y = 96_u32;
        let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && dpi_x >= 72
        {
            (dpi_x as f32 / 96.0).clamp(1.0, 3.0)
        } else {
            1.0
        };
        (l, t, r, b, scale)
    }
}

fn lparam_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn wheel_delta(wparam: WPARAM) -> f32 {
    (((wparam.0 >> 16) & 0xFFFF) as i16 as f32) / 120.0
}

unsafe extern "system" fn main_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            let state_code = (wparam.0 & 0xFFFF) as u32;
            if state_code == WA_INACTIVE {
                let other = HWND(lparam.0 as *mut c_void);
                MENU_SESSION.with(|cell| {
                    if let Some(s) = cell.borrow_mut().as_mut()
                        && other != s.sub_hwnd
                    {
                        s.done = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let has_hover = MENU_SESSION.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|s| s.hovered_main.is_some())
            });
            // SAFETY: Sets pointer hand cursor over clickable menu rows, arrow elsewhere.
            unsafe {
                let id = if has_hover { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_xy(lparam);
            let mut need_paint_main = false;
            let mut open_sub = false;
            let mut close_sub = false;
            let mut need_track = false;

            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    if !s.tracking_main_leave {
                        s.tracking_main_leave = true;
                        need_track = true;
                    }
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    let hit = s.main_layout.hit_test(lx, ly);
                    if hit != s.hovered_main {
                        s.hovered_main = hit;
                        need_paint_main = true;
                    }
                    if hit == Some(MainItem::Designs) {
                        if !s.sub_visible && !s.tray_state.presets.is_empty() {
                            open_sub = true;
                        }
                    } else if hit.is_some() && s.sub_visible {
                        close_sub = true;
                    }
                }
            });

            if need_track {
                request_mouse_leave(hwnd);
            }
            if need_paint_main {
                paint_main_menu();
            }
            if open_sub {
                show_sub_menu();
            } else if close_sub {
                hide_sub_menu();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut need_paint = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    s.tracking_main_leave = false;
                    // Keep Designs highlighted while the flyout submenu is open.
                    let next = if s.sub_visible {
                        Some(MainItem::Designs)
                    } else {
                        None
                    };
                    if s.hovered_main != next {
                        s.hovered_main = next;
                        need_paint = true;
                    }
                }
            });
            if need_paint {
                paint_main_menu();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (mx, my) = lparam_xy(lparam);
            let mut toggle_sub = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    if let Some(item) = s.main_layout.hit_test(lx, ly) {
                        match item {
                            MainItem::Settings => {
                                s.result = Some(PlatformEvent::OpenSettings);
                                s.done = true;
                            }
                            MainItem::Designs => {
                                toggle_sub = true;
                            }
                            MainItem::LockPosition => {
                                s.result = Some(PlatformEvent::ToggleLock);
                                s.done = true;
                            }
                            MainItem::AlwaysOnTop => {
                                s.result = Some(PlatformEvent::ToggleAlwaysOnTop);
                                s.done = true;
                            }
                            MainItem::StartWithWindows => {
                                s.result = Some(PlatformEvent::ToggleAutostart);
                                s.done = true;
                            }
                            MainItem::Exit => {
                                s.result = Some(PlatformEvent::Exit);
                                s.done = true;
                            }
                        }
                    }
                }
            });
            if toggle_sub {
                let vis = MENU_SESSION.with(|c| c.borrow().as_ref().is_some_and(|s| s.sub_visible));
                if vis {
                    hide_sub_menu();
                } else {
                    show_sub_menu();
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = wheel_delta(wparam);
            let mut scrolled = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut()
                    && s.sub_visible
                {
                    let next = (s.sub_scroll_y - delta * SUB_ROW_H * 3.0)
                        .clamp(0.0, s.sub_layout.max_scroll);
                    if (next - s.sub_scroll_y).abs() > 0.1 {
                        s.sub_scroll_y = next;
                        scrolled = true;
                    }
                }
            });
            if scrolled {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            handle_menu_keydown(wparam.0 as u16);
            LRESULT(0)
        }
        _ => {
            // SAFETY: Standard fallback for unhandled Win32 messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

unsafe extern "system" fn sub_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let has_hover = MENU_SESSION.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|s| s.hovered_sub.is_some())
            });
            // SAFETY: Hand cursor over preset rows in flyout.
            unsafe {
                let id = if has_hover { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, id) {
                    SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_xy(lparam);
            let mut need_paint = false;
            let mut need_track = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    if !s.tracking_sub_leave {
                        s.tracking_sub_leave = true;
                        need_track = true;
                    }
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    let hit =
                        s.sub_layout
                            .hit_test(lx, ly, s.sub_scroll_y, s.tray_state.presets.len());
                    if hit != s.hovered_sub {
                        s.hovered_sub = hit;
                        need_paint = true;
                    }
                }
            });
            if need_track {
                request_mouse_leave(hwnd);
            }
            if need_paint {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut need_paint = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    s.tracking_sub_leave = false;
                    if s.hovered_sub.is_some() {
                        s.hovered_sub = None;
                        need_paint = true;
                    }
                }
            });
            if need_paint {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (mx, my) = lparam_xy(lparam);
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    let lx = mx / s.dpi_scale - SHADOW_PAD;
                    let ly = my / s.dpi_scale - SHADOW_PAD;
                    if let Some(idx) =
                        s.sub_layout
                            .hit_test(lx, ly, s.sub_scroll_y, s.tray_state.presets.len())
                        && let Some((id, _)) = s.tray_state.presets.get(idx)
                    {
                        s.result = Some(PlatformEvent::QuickSelectPreset(id.clone()));
                        s.done = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = wheel_delta(wparam);
            let mut scrolled = false;
            MENU_SESSION.with(|cell| {
                if let Some(s) = cell.borrow_mut().as_mut() {
                    let next = (s.sub_scroll_y - delta * SUB_ROW_H * 3.0)
                        .clamp(0.0, s.sub_layout.max_scroll);
                    if (next - s.sub_scroll_y).abs() > 0.1 {
                        s.sub_scroll_y = next;
                        scrolled = true;
                    }
                }
            });
            if scrolled {
                paint_sub_menu();
            }
            LRESULT(0)
        }
        _ => {
            // SAFETY: Standard fallback for unhandled Win32 messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_menu_keydown(vk: u16) {
    let mut repaint_main = false;
    let mut repaint_sub = false;
    let mut open_sub = false;
    let mut close_sub = false;

    MENU_SESSION.with(|cell| {
        if let Some(s) = cell.borrow_mut().as_mut() {
            if vk == VK_ESCAPE.0 {
                if s.sub_visible {
                    close_sub = true;
                } else {
                    s.done = true;
                }
                return;
            }
            if s.sub_visible {
                let count = s.tray_state.presets.len();
                if count == 0 {
                    return;
                }
                if vk == VK_LEFT.0 {
                    close_sub = true;
                } else if vk == VK_DOWN.0 {
                    let next = s.hovered_sub.map_or(0, |i| (i + 1) % count);
                    s.hovered_sub = Some(next);
                    ensure_sub_row_visible(s, next);
                    repaint_sub = true;
                } else if vk == VK_UP.0 {
                    let next = s.hovered_sub.map_or(count - 1, |i| (i + count - 1) % count);
                    s.hovered_sub = Some(next);
                    ensure_sub_row_visible(s, next);
                    repaint_sub = true;
                } else if vk == VK_RETURN.0
                    && let Some(idx) = s.hovered_sub
                    && let Some((id, _)) = s.tray_state.presets.get(idx)
                {
                    s.result = Some(PlatformEvent::QuickSelectPreset(id.clone()));
                    s.done = true;
                }
                return;
            }

            if vk == VK_DOWN.0 {
                let next = s
                    .hovered_main
                    .map_or(0, |item| (item.index() + 1) % MainItem::ALL.len());
                s.hovered_main = MainItem::from_index(next);
                repaint_main = true;
            } else if vk == VK_UP.0 {
                let len = MainItem::ALL.len();
                let next = s
                    .hovered_main
                    .map_or(len - 1, |item| (item.index() + len - 1) % len);
                s.hovered_main = MainItem::from_index(next);
                repaint_main = true;
            } else if vk == VK_RIGHT.0 && s.hovered_main == Some(MainItem::Designs) {
                open_sub = true;
            } else if vk == VK_RETURN.0
                && let Some(item) = s.hovered_main
            {
                match item {
                    MainItem::Settings => {
                        s.result = Some(PlatformEvent::OpenSettings);
                        s.done = true;
                    }
                    MainItem::Designs => open_sub = true,
                    MainItem::LockPosition => {
                        s.result = Some(PlatformEvent::ToggleLock);
                        s.done = true;
                    }
                    MainItem::AlwaysOnTop => {
                        s.result = Some(PlatformEvent::ToggleAlwaysOnTop);
                        s.done = true;
                    }
                    MainItem::StartWithWindows => {
                        s.result = Some(PlatformEvent::ToggleAutostart);
                        s.done = true;
                    }
                    MainItem::Exit => {
                        s.result = Some(PlatformEvent::Exit);
                        s.done = true;
                    }
                }
            }
        }
    });

    if repaint_main {
        paint_main_menu();
    }
    if open_sub {
        show_sub_menu();
    } else if close_sub {
        hide_sub_menu();
    } else if repaint_sub {
        paint_sub_menu();
    }
}

fn ensure_sub_row_visible(s: &mut ActiveMenuSession, idx: usize) {
    let row_top = idx as f32 * SUB_ROW_H;
    let row_bot = row_top + SUB_ROW_H;
    if row_top < s.sub_scroll_y {
        s.sub_scroll_y = row_top;
    } else if row_bot > s.sub_scroll_y + s.sub_layout.list_h {
        s.sub_scroll_y = (row_bot - s.sub_layout.list_h).clamp(0.0, s.sub_layout.max_scroll);
    }
}

fn request_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: Requests WM_MOUSELEAVE notification for our owned popup window.
    let _ = unsafe { TrackMouseEvent(&mut tme) };
}

fn show_sub_menu() {
    let target = MENU_SESSION.with(|cell| {
        let mut guard = cell.borrow_mut();
        let s = guard.as_mut()?;
        if s.sub_hwnd.is_invalid() || s.tray_state.presets.is_empty() {
            return None;
        }
        s.sub_visible = true;
        s.hovered_main = Some(MainItem::Designs);
        Some((s.sub_hwnd, s.sub_x, s.sub_y))
    });
    if let Some((sub_hwnd, sx, sy)) = target {
        paint_main_menu();
        paint_sub_menu();
        // SAFETY: Shows non-activating flyout submenu topmost at precomputed coordinates.
        unsafe {
            let _ = SetWindowPos(
                sub_hwnd,
                HWND_TOPMOST,
                sx,
                sy,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = ShowWindow(sub_hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

fn hide_sub_menu() {
    let sub_hwnd = MENU_SESSION.with(|cell| {
        let mut guard = cell.borrow_mut();
        let s = guard.as_mut()?;
        s.sub_visible = false;
        s.hovered_sub = None;
        Some(s.sub_hwnd)
    });
    if let Some(h) = sub_hwnd
        && !h.is_invalid()
    {
        // SAFETY: Hides flyout submenu cleanly.
        let _ = unsafe { ShowWindow(h, SW_HIDE) };
    }
}

fn paint_main_menu() {
    MENU_SESSION.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return;
        };
        if let Some(pix) = render_main_menu_pixmap(
            &mut s.fonts,
            &s.tray_state,
            &s.main_layout,
            s.hovered_main,
            s.sub_visible,
            s.dpi_scale,
        ) {
            upload_pixmap_to_layered_window(s.main_hwnd, s.main_x, s.main_y, &pix);
        }
    });
}

fn paint_sub_menu() {
    MENU_SESSION.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return;
        };
        if s.sub_hwnd.is_invalid() {
            return;
        }
        if let Some(pix) = render_designs_flyout_pixmap(
            &mut s.fonts,
            &s.tray_state,
            &s.sub_layout,
            s.hovered_sub,
            s.sub_scroll_y,
            s.dpi_scale,
        ) {
            upload_pixmap_to_layered_window(s.sub_hwnd, s.sub_x, s.sub_y, &pix);
        }
    });
}

fn upload_pixmap_to_layered_window(hwnd: HWND, win_x: i32, win_y: i32, pix: &Pixmap) {
    let w = pix.width();
    let h = pix.height();
    if w == 0 || h == 0 || hwnd.is_invalid() {
        return;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    // SAFETY: Allocates temporary 32-bit DIB, copies premultiplied RGBA->BGRA, calls UpdateLayeredWindow, and frees GDI handles.
    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mem_dc: HDC = CreateCompatibleDC(screen_dc);
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            && !bits_ptr.is_null()
        {
            let pixel_bytes = (w as usize) * (h as usize) * 4;
            let dst = std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), pixel_bytes);
            for (out_px, in_px) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pix.data().as_chunks::<4>().0.iter())
            {
                out_px[0] = in_px[2];
                out_px[1] = in_px[1];
                out_px[2] = in_px[0];
                out_px[3] = in_px[3];
            }

            let old = SelectObject(mem_dc, HGDIOBJ(hbmp.0));
            let dst_pt = POINT { x: win_x, y: win_y };
            let src_pt = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: w as i32,
                cy: h as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&sz),
                mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(mem_dc, old);
            let _ = DeleteObject(HGDIOBJ(HBITMAP(hbmp.0).0));
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
    }
}

// ============================================================================
// Pure Analytic Vector Rendering (tiny-skia + cosmic-text)
// ============================================================================

fn render_main_menu_pixmap(
    fonts: &mut MenuFonts,
    state: &TrayState,
    layout: &MainLayout,
    hovered: Option<MainItem>,
    sub_open: bool,
    scale: f32,
) -> Option<Pixmap> {
    let win_w = ((layout.card_w + SHADOW_PAD * 2.0) * scale).round().max(1.0) as u32;
    let win_h = ((layout.card_h + SHADOW_PAD * 2.0) * scale).round().max(1.0) as u32;
    let mut pix = Pixmap::new(win_w, win_h)?;

    let ox = SHADOW_PAD * scale;
    let oy = SHADOW_PAD * scale;
    let cw = layout.card_w * scale;
    let ch = layout.card_h * scale;

    draw_elevated_card(&mut pix, ox, oy, cw, ch, CARD_RADIUS * scale, scale);

    // 1. Brand Header Strip: mini Swiss clock icon + "JustClock" + active preset subtitle + live dot.
    let icon_cx = ox + 24.0 * scale;
    let icon_cy = oy + HEADER_H * 0.5 * scale;
    draw_mini_clock_icon(&mut pix, icon_cx, icon_cy, 10.5 * scale);

    let active_name = state
        .presets
        .iter()
        .find(|(id, _)| *id == state.active_preset_id)
        .map_or("JustClock", |(_, n)| n.as_str());

    let text_x = ox + 44.0 * scale;
    let title_max_w = (layout.card_w - 72.0) * scale;
    draw_text_line(
        &mut pix,
        fonts,
        "JustClock",
        600,
        13.0 * scale,
        COL_TEXT_PRIMARY,
        text_x,
        oy + 22.5 * scale,
        title_max_w,
    );
    draw_text_line(
        &mut pix,
        fonts,
        active_name,
        500,
        10.8 * scale,
        COL_TEXT_SECONDARY,
        text_x,
        oy + 38.0 * scale,
        title_max_w,
    );

    // Live status dot on right side of header.
    let dot_col = if state.visible {
        COL_STATUS_LIVE
    } else {
        COL_STATUS_OFF
    };
    let dot_cx = ox + (layout.card_w - 18.0) * scale;
    if state.visible {
        fill_circle(&mut pix, dot_cx, icon_cy, 6.2 * scale, [52, 211, 153, 44]);
    }
    fill_circle(&mut pix, dot_cx, icon_cy, 3.3 * scale, dot_col);

    // 2. Hairline Dividers.
    for dy in layout.dividers_y {
        draw_hairline(
            &mut pix,
            ox + 12.0 * scale,
            oy + dy * scale,
            cw - 24.0 * scale,
            scale,
            COL_DIVIDER,
        );
    }

    // 3. Menu Rows.
    let row_x = ox + CARD_PAD_X * scale;
    let row_w = (layout.card_w - CARD_PAD_X * 2.0) * scale;
    let row_h = ROW_H * scale;
    let r_icon_cx = row_x + 19.0 * scale;
    let r_label_x = row_x + 36.0 * scale;

    for (item, ry_log) in layout.rows {
        let ry = oy + ry_log * scale;
        let is_exit = item == MainItem::Exit;
        let is_hovered = hovered == Some(item) || (item == MainItem::Designs && sub_open);

        if is_hovered {
            let bg = if is_exit {
                COL_EXIT_HOVER_BG
            } else {
                COL_ROW_HOVER
            };
            fill_rounded_rect(&mut pix, row_x, ry + 1.0 * scale, row_w, row_h - 2.0 * scale, ROW_RADIUS * scale, bg);
        }

        let icon_cy = ry + row_h * 0.5;
        let baseline_y = ry + (row_h + 12.5 * scale * 0.68) * 0.5;
        let fg = if is_exit && is_hovered {
            COL_EXIT_HOVER_FG
        } else {
            COL_TEXT_PRIMARY
        };
        let icon_col = if is_exit && is_hovered {
            COL_EXIT_HOVER_FG
        } else if is_hovered {
            COL_TEXT_PRIMARY
        } else {
            COL_ICON_DEFAULT
        };

        let label = match item {
            MainItem::Settings => "Settings",
            MainItem::Designs => "Designs",
            MainItem::LockPosition => "Lock Position",
            MainItem::AlwaysOnTop => "Always on Top",
            MainItem::StartWithWindows => "Start with Windows",
            MainItem::Exit => "Exit",
        };

        match item {
            MainItem::Settings => draw_sliders_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col),
            MainItem::Designs => draw_grid_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col),
            MainItem::LockPosition => {
                draw_lock_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col, state.locked);
            }
            MainItem::AlwaysOnTop => {
                draw_pin_top_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col);
            }
            MainItem::StartWithWindows => {
                draw_power_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col);
            }
            MainItem::Exit => draw_exit_icon(&mut pix, r_icon_cx, icon_cy, scale, icon_col),
        }

        draw_text_line(
            &mut pix,
            fonts,
            label,
            500,
            12.4 * scale,
            fg,
            r_label_x,
            baseline_y,
            (layout.card_w - 94.0) * scale,
        );

        // Right-side affordances (chevron + badge for Designs, pill switches for toggles).
        let right_edge = row_x + row_w - 10.0 * scale;
        match item {
            MainItem::Designs => {
                let count_txt = format!("{}", state.presets.len());
                let badge_w = 24.0 * scale;
                let badge_h = 17.0 * scale;
                let badge_x = right_edge - 14.0 * scale - badge_w;
                let badge_y = icon_cy - badge_h * 0.5;
                fill_rounded_rect(
                    &mut pix,
                    badge_x,
                    badge_y,
                    badge_w,
                    badge_h,
                    5.0 * scale,
                    COL_BADGE_BG,
                );
                draw_text_centered(
                    &mut pix,
                    fonts,
                    &count_txt,
                    600,
                    10.0 * scale,
                    COL_TEXT_SECONDARY,
                    badge_x,
                    badge_y,
                    badge_w,
                    badge_h,
                );
                draw_chevron_right(
                    &mut pix,
                    right_edge - 4.5 * scale,
                    icon_cy,
                    scale,
                    if is_hovered {
                        COL_TEXT_PRIMARY
                    } else {
                        COL_TEXT_MUTED
                    },
                );
            }
            MainItem::LockPosition => {
                draw_toggle_switch(
                    &mut pix,
                    right_edge - 28.0 * scale,
                    icon_cy - 8.0 * scale,
                    28.0 * scale,
                    16.0 * scale,
                    state.locked,
                    scale,
                );
            }
            MainItem::AlwaysOnTop => {
                draw_toggle_switch(
                    &mut pix,
                    right_edge - 28.0 * scale,
                    icon_cy - 8.0 * scale,
                    28.0 * scale,
                    16.0 * scale,
                    state.always_on_top,
                    scale,
                );
            }
            MainItem::StartWithWindows => {
                draw_toggle_switch(
                    &mut pix,
                    right_edge - 28.0 * scale,
                    icon_cy - 8.0 * scale,
                    28.0 * scale,
                    16.0 * scale,
                    state.start_with_windows,
                    scale,
                );
            }
            _ => {}
        }
    }

    Some(pix)
}

fn render_designs_flyout_pixmap(
    fonts: &mut MenuFonts,
    state: &TrayState,
    layout: &SubLayout,
    hovered_idx: Option<usize>,
    scroll_y: f32,
    scale: f32,
) -> Option<Pixmap> {
    let win_w = ((layout.card_w + SHADOW_PAD * 2.0) * scale).round().max(1.0) as u32;
    let win_h = ((layout.card_h + SHADOW_PAD * 2.0) * scale).round().max(1.0) as u32;
    let mut pix = Pixmap::new(win_w, win_h)?;

    let ox = SHADOW_PAD * scale;
    let oy = SHADOW_PAD * scale;
    let cw = layout.card_w * scale;
    let ch = layout.card_h * scale;

    draw_elevated_card(&mut pix, ox, oy, cw, ch, CARD_RADIUS * scale, scale);

    // Header: "DESIGNS" left + count right + divider.
    draw_text_line(
        &mut pix,
        fonts,
        "DESIGNS",
        600,
        10.2 * scale,
        COL_TEXT_MUTED,
        ox + 14.0 * scale,
        oy + 19.5 * scale,
        100.0 * scale,
    );
    let count_str = format!("{} presets", state.presets.len());
    draw_text_right(
        &mut pix,
        fonts,
        &count_str,
        500,
        10.2 * scale,
        COL_TEXT_MUTED,
        ox + cw - 14.0 * scale,
        oy + 19.5 * scale,
    );
    draw_hairline(
        &mut pix,
        ox + 10.0 * scale,
        oy + (SUB_HEADER_H - 1.0) * scale,
        cw - 20.0 * scale,
        scale,
        COL_DIVIDER,
    );

    // Scrollable preset rows clipped cleanly inside list viewport.
    let list_top_px = oy + layout.list_top * scale;
    let list_h_px = layout.list_h * scale;
    let row_h_px = SUB_ROW_H * scale;
    let row_x = ox + CARD_PAD_X * scale;
    let has_scrollbar = layout.max_scroll > 0.5;
    let scrollbar_gutter = if has_scrollbar { 9.0 * scale } else { 0.0 };
    let row_w = (layout.card_w - CARD_PAD_X * 2.0) * scale - scrollbar_gutter;

    let first_idx = (scroll_y / SUB_ROW_H).floor().max(0.0) as usize;
    let last_idx = ((scroll_y + layout.list_h) / SUB_ROW_H)
        .ceil()
        .min(state.presets.len() as f32) as usize;

    let mut clip_pix = Pixmap::new(win_w, win_h)?;

    for idx in first_idx..last_idx {
        let Some((id, name)) = state.presets.get(idx) else {
            continue;
        };
        let ry = list_top_px + (idx as f32 * SUB_ROW_H - scroll_y) * scale;
        let is_active = *id == state.active_preset_id;
        let is_hovered = hovered_idx == Some(idx);

        if is_hovered {
            fill_rounded_rect(
                &mut clip_pix,
                row_x,
                ry + 1.0 * scale,
                row_w,
                row_h_px - 2.0 * scale,
                ROW_RADIUS * scale,
                COL_ROW_HOVER,
            );
        } else if is_active {
            fill_rounded_rect(
                &mut clip_pix,
                row_x,
                ry + 1.0 * scale,
                row_w,
                row_h_px - 2.0 * scale,
                ROW_RADIUS * scale,
                COL_ROW_ACTIVE,
            );
        }

        let cy = ry + row_h_px * 0.5;
        let baseline_y = ry + (row_h_px + 12.0 * scale * 0.68) * 0.5;
        if is_active {
            fill_circle(
                &mut clip_pix,
                row_x + 13.0 * scale,
                cy,
                3.0 * scale,
                COL_STATUS_LIVE,
            );
        }

        let col = if is_active || is_hovered {
            COL_TEXT_PRIMARY
        } else {
            COL_TEXT_SECONDARY
        };
        let weight = if is_active { 600 } else { 500 };
        draw_text_line(
            &mut clip_pix,
            fonts,
            name,
            weight,
            11.8 * scale,
            col,
            row_x + 24.0 * scale,
            baseline_y,
            row_w - 38.0 * scale,
        );

        if is_active {
            draw_check_icon(
                &mut clip_pix,
                row_x + row_w - 13.0 * scale,
                cy,
                scale,
                COL_TEXT_PRIMARY,
            );
        }
    }

    // Blit clipped rows inside [list_top_px, list_top_px + list_h_px).
    let y_start = (list_top_px.floor().max(0.0) as u32).min(win_h);
    let y_end = ((list_top_px + list_h_px).ceil().max(0.0) as u32).min(win_h);
    let stride = (win_w as usize) * 4;
    let dst_data = pix.data_mut();
    let src_data = clip_pix.data();
    for py in y_start..y_end {
        let row_off = (py as usize) * stride;
        for px in 0..(win_w as usize) {
            let i = row_off + px * 4;
            let sa = src_data[i + 3];
            if sa == 0 {
                continue;
            }
            let inv = (255 - u16::from(sa)) as u32;
            dst_data[i] = (u32::from(src_data[i]) + (u32::from(dst_data[i]) * inv) / 255).min(255) as u8;
            dst_data[i + 1] =
                (u32::from(src_data[i + 1]) + (u32::from(dst_data[i + 1]) * inv) / 255).min(255) as u8;
            dst_data[i + 2] =
                (u32::from(src_data[i + 2]) + (u32::from(dst_data[i + 2]) * inv) / 255).min(255) as u8;
            dst_data[i + 3] =
                (u32::from(sa) + (u32::from(dst_data[i + 3]) * inv) / 255).min(255) as u8;
        }
    }

    // Sleek minimal scrollbar thumb when presets exceed visible rows.
    if has_scrollbar {
        let track_w = 3.5 * scale;
        let track_x = ox + cw - 8.0 * scale;
        let track_y = list_top_px + 4.0 * scale;
        let track_h = (list_h_px - 8.0 * scale).max(20.0 * scale);
        fill_rounded_rect(
            &mut pix,
            track_x,
            track_y,
            track_w,
            track_h,
            track_w * 0.5,
            COL_SCROLL_TRACK,
        );

        let total_h = (state.presets.len() as f32 * SUB_ROW_H).max(1.0);
        let thumb_h = ((layout.list_h / total_h) * track_h).clamp(24.0 * scale, track_h);
        let ratio = (scroll_y / layout.max_scroll).clamp(0.0, 1.0);
        let thumb_y = track_y + (track_h - thumb_h) * ratio;
        fill_rounded_rect(
            &mut pix,
            track_x,
            thumb_y,
            track_w,
            thumb_h,
            track_w * 0.5,
            COL_SCROLL_THUMB,
        );
    }

    Some(pix)
}

fn rgba_color(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn draw_elevated_card(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, scale: f32) {
    // Soft multi-ring analytic drop shadow (0.2ms, silky smooth Windows 11 elevation).
    let rings: [(f32, f32, u8); 5] = [
        (10.0, 5.0, 12),
        (7.0, 4.0, 18),
        (4.5, 2.5, 28),
        (2.2, 1.5, 42),
        (0.8, 0.8, 56),
    ];
    for (spread, dy, alpha) in rings {
        let sp = spread * scale;
        fill_rounded_rect(
            pix,
            x - sp,
            y - sp + dy * scale,
            w + sp * 2.0,
            h + sp * 2.0,
            r + sp * 0.65,
            [0, 0, 0, alpha],
        );
    }

    // Card surface fill.
    fill_rounded_rect(pix, x, y, w, h, r, COL_CARD_BG);

    // Subtle top edge sheen inside card.
    if let Some(rect) = Rect::from_xywh(x + r, y + 1.0 * scale, (w - r * 2.0).max(1.0), 1.0 * scale)
    {
        let mut p = Paint::default();
        p.set_color(rgba_color(COL_CARD_SHEEN));
        pix.fill_rect(rect, &p, Transform::identity(), None);
    }

    // Crisp 1px outer hairline border.
    if let Some(path) = rounded_rect_path(
        x + 0.5 * scale,
        y + 0.5 * scale,
        w - 1.0 * scale,
        h - 1.0 * scale,
        (r - 0.5 * scale).max(1.0),
    ) {
        let mut p = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        p.set_color(rgba_color(COL_CARD_BORDER));
        let stroke = Stroke {
            width: (1.0 * scale).max(1.0),
            ..Stroke::default()
        };
        pix.stroke_path(&path, &p, &stroke, Transform::identity(), None);
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<SkiaPath> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = radius.clamp(0.0, (w.min(h)) * 0.5);
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    if r > 0.01 {
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    }
    pb.line_to(x + w, y + h - r);
    if r > 0.01 {
        pb.cubic_to(
            x + w,
            y + h - r + k,
            x + w - r + k,
            y + h,
            x + w - r,
            y + h,
        );
    }
    pb.line_to(x + r, y + h);
    if r > 0.01 {
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    }
    pb.line_to(x, y + r);
    if r > 0.01 {
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    }
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, col: [u8; 4]) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(rgba_color(col));
        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn fill_circle(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, col: [u8; 4]) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(rgba_color(col));
        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_hairline(pix: &mut Pixmap, x: f32, y: f32, w: f32, scale: f32, col: [u8; 4]) {
    if let Some(rect) = Rect::from_xywh(x, y, w.max(1.0), (1.0 * scale).max(1.0)) {
        let mut paint = Paint::default();
        paint.set_color(rgba_color(col));
        pix.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn stroke_path_rounded(pix: &mut Pixmap, path: &SkiaPath, width: f32, col: [u8; 4]) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(rgba_color(col));
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pix.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

fn draw_mini_clock_icon(pix: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    fill_circle(pix, cx, cy, r, [20, 20, 24, 255]);
    if let Some(ring) = PathBuilder::from_circle(cx, cy, r - 0.8) {
        stroke_path_rounded(pix, &ring, (r * 0.16).max(1.2), COL_TEXT_PRIMARY);
    }
    let mut pb = PathBuilder::new();
    // 10:10 minimalist hands
    pb.move_to(cx, cy);
    pb.line_to(cx - r * 0.36, cy - r * 0.24);
    pb.move_to(cx, cy);
    pb.line_to(cx + r * 0.46, cy - r * 0.34);
    if let Some(hands) = pb.finish() {
        stroke_path_rounded(pix, &hands, (r * 0.15).max(1.2), COL_TEXT_PRIMARY);
    }
    fill_circle(pix, cx, cy, (r * 0.14).max(1.2), COL_TEXT_PRIMARY);
}

fn draw_sliders_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let w = 6.2 * s;
    let sw = 1.35 * s;
    let mut pb = PathBuilder::new();
    pb.move_to(cx - w, cy - 3.0 * s);
    pb.line_to(cx + w, cy - 3.0 * s);
    pb.move_to(cx - w, cy + 3.0 * s);
    pb.line_to(cx + w, cy + 3.0 * s);
    if let Some(p) = pb.finish() {
        stroke_path_rounded(pix, &p, sw, col);
    }
    fill_circle(pix, cx - 2.2 * s, cy - 3.0 * s, 2.2 * s, COL_CARD_BG);
    fill_circle(pix, cx + 2.4 * s, cy + 3.0 * s, 2.2 * s, COL_CARD_BG);
    if let Some(c1) = PathBuilder::from_circle(cx - 2.2 * s, cy - 3.0 * s, 1.8 * s) {
        stroke_path_rounded(pix, &c1, sw, col);
    }
    if let Some(c2) = PathBuilder::from_circle(cx + 2.4 * s, cy + 3.0 * s, 1.8 * s) {
        stroke_path_rounded(pix, &c2, sw, col);
    }
}

fn draw_grid_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let sq = 4.6 * s;
    let gap = 2.4 * s;
    let sw = 1.3 * s;
    let offsets = [
        (-sq - gap * 0.5, -sq - gap * 0.5),
        (gap * 0.5, -sq - gap * 0.5),
        (-sq - gap * 0.5, gap * 0.5),
        (gap * 0.5, gap * 0.5),
    ];
    for (dx, dy) in offsets {
        if let Some(p) = rounded_rect_path(cx + dx, cy + dy, sq, sq, 1.2 * s) {
            stroke_path_rounded(pix, &p, sw, col);
        }
    }
}

fn draw_lock_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4], locked: bool) {
    let sw = 1.35 * s;
    if let Some(body) =
        rounded_rect_path(cx - 4.8 * s, cy - 0.8 * s, 9.6 * s, 6.8 * s, 1.8 * s)
    {
        stroke_path_rounded(pix, &body, sw, col);
    }
    let mut pb = PathBuilder::new();
    let r = 2.9 * s;
    pb.move_to(cx - r, cy - 0.8 * s);
    pb.line_to(cx - r, cy - 3.2 * s);
    pb.cubic_to(
        cx - r,
        cy - 6.0 * s,
        cx + r,
        cy - 6.0 * s,
        cx + r,
        cy - 3.2 * s,
    );
    if locked {
        pb.line_to(cx + r, cy - 0.8 * s);
    }
    if let Some(shackle) = pb.finish() {
        stroke_path_rounded(pix, &shackle, sw, col);
    }
}

/// Crisp stacked-layers / bring-to-front icon for Always on Top.
fn draw_pin_top_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let sw = 1.35 * s;
    // Upper diamond layer
    let mut top = PathBuilder::new();
    top.move_to(cx, cy - 5.2 * s);
    top.line_to(cx + 6.0 * s, cy - 1.8 * s);
    top.line_to(cx, cy + 1.6 * s);
    top.line_to(cx - 6.0 * s, cy - 1.8 * s);
    top.close();
    if let Some(p) = top.finish() {
        stroke_path_rounded(pix, &p, sw, col);
    }
    // Lower chevron layer
    let mut bot = PathBuilder::new();
    bot.move_to(cx - 5.6 * s, cy + 2.2 * s);
    bot.line_to(cx, cy + 5.4 * s);
    bot.line_to(cx + 5.6 * s, cy + 2.2 * s);
    if let Some(p) = bot.finish() {
        stroke_path_rounded(pix, &p, sw, col);
    }
}

fn draw_power_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let sw = 1.35 * s;
    let r = 5.0 * s;
    let mut pb = PathBuilder::new();
    let steps = 20;
    let start_deg = -52.0_f32;
    let end_deg = 232.0_f32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = (start_deg + (end_deg - start_deg) * t).to_radians();
        let px = cx + r * a.cos();
        let py = cy + r * a.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.move_to(cx, cy - 6.0 * s);
    pb.line_to(cx, cy - 0.8 * s);
    if let Some(p) = pb.finish() {
        stroke_path_rounded(pix, &p, sw, col);
    }
}

fn draw_exit_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let sw = 1.35 * s;
    let mut pb = PathBuilder::new();
    // Door frame on left
    pb.move_to(cx - 0.6 * s, cy - 5.2 * s);
    pb.line_to(cx - 5.0 * s, cy - 5.2 * s);
    pb.line_to(cx - 5.0 * s, cy + 5.2 * s);
    pb.line_to(cx - 0.6 * s, cy + 5.2 * s);
    // Outgoing arrow on right
    pb.move_to(cx - 1.2 * s, cy);
    pb.line_to(cx + 5.4 * s, cy);
    pb.move_to(cx + 2.8 * s, cy - 2.8 * s);
    pb.line_to(cx + 5.6 * s, cy);
    pb.line_to(cx + 2.8 * s, cy + 2.8 * s);
    if let Some(p) = pb.finish() {
        stroke_path_rounded(pix, &p, sw, col);
    }
}

fn draw_chevron_right(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 2.0 * s, cy - 3.6 * s);
    pb.line_to(cx + 1.8 * s, cy);
    pb.line_to(cx - 2.0 * s, cy + 3.6 * s);
    if let Some(p) = pb.finish() {
        stroke_path_rounded(pix, &p, 1.4 * s, col);
    }
}

fn draw_check_icon(pix: &mut Pixmap, cx: f32, cy: f32, s: f32, col: [u8; 4]) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 3.8 * s, cy + 0.2 * s);
    pb.line_to(cx - 1.1 * s, cy + 3.0 * s);
    pb.line_to(cx + 4.2 * s, cy - 2.8 * s);
    if let Some(p) = pb.finish() {
        stroke_path_rounded(pix, &p, 1.55 * s, col);
    }
}

fn draw_toggle_switch(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, on: bool, scale: f32) {
    let r = h * 0.5;
    if on {
        fill_rounded_rect(pix, x, y, w, h, r, COL_ACCENT_FILL);
        fill_circle(
            pix,
            x + w - r,
            y + r,
            (r - 2.6 * scale).max(2.0),
            COL_ACCENT_INK,
        );
    } else {
        fill_rounded_rect(pix, x, y, w, h, r, COL_TOGGLE_OFF_BG);
        if let Some(border) = rounded_rect_path(
            x + 0.5 * scale,
            y + 0.5 * scale,
            w - 1.0 * scale,
            h - 1.0 * scale,
            (r - 0.5 * scale).max(1.0),
        ) {
            stroke_path_rounded(pix, &border, (1.0 * scale).max(1.0), COL_TOGGLE_OFF_BORDER);
        }
        fill_circle(
            pix,
            x + r,
            y + r,
            (r - 3.0 * scale).max(2.0),
            COL_TOGGLE_OFF_KNOB,
        );
    }
}

fn build_glyph_path(
    fonts: &mut MenuFonts,
    cache_key: cosmic_text::CacheKey,
) -> Option<SkiaPath> {
    let commands = fonts
        .swash_cache
        .get_outline_commands(&mut fonts.font_system, cache_key)?;
    if commands.is_empty() {
        return None;
    }
    let mut pb = PathBuilder::new();
    for cmd in commands {
        match *cmd {
            cosmic_text::Command::MoveTo(p) => pb.move_to(p.x, -p.y),
            cosmic_text::Command::LineTo(p) => pb.line_to(p.x, -p.y),
            cosmic_text::Command::QuadTo(c, p) => pb.quad_to(c.x, -c.y, p.x, -p.y),
            cosmic_text::Command::CurveTo(c1, c2, p) => {
                pb.cubic_to(c1.x, -c1.y, c2.x, -c2.y, p.x, -p.y);
            }
            cosmic_text::Command::Close => pb.close(),
        }
    }
    pb.finish()
}

fn shape_single_line(fonts: &mut MenuFonts, text: &str, weight: u16, fsize: f32) -> Buffer {
    let lh = (fsize * 1.15).max(fsize + 1.0);
    let mut buf = Buffer::new(&mut fonts.font_system, Metrics::new(fsize, lh));
    buf.set_wrap(&mut fonts.font_system, Wrap::None);
    buf.set_size(&mut fonts.font_system, None, None);
    let attrs = Attrs::new()
        .family(Family::Name("Plus Jakarta Sans"))
        .weight(Weight(weight));
    buf.set_text(&mut fonts.font_system, text, attrs, Shaping::Advanced);
    buf.shape_until_scroll(&mut fonts.font_system, false);
    buf
}

#[allow(clippy::too_many_arguments)]
fn draw_text_line(
    pix: &mut Pixmap,
    fonts: &mut MenuFonts,
    text: &str,
    weight: u16,
    fsize: f32,
    col: [u8; 4],
    x: f32,
    baseline_y: f32,
    max_w: f32,
) {
    let mut display = text.to_owned();
    let mut buf = shape_single_line(fonts, &display, weight, fsize);
    let line_w = buf.layout_runs().next().map_or(0.0, |r| r.line_w);
    if line_w > max_w && display.chars().count() > 4 {
        let mut chars: Vec<char> = display.chars().collect();
        while chars.len() > 3 {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>() + "…";
            let test_buf = shape_single_line(fonts, &candidate, weight, fsize);
            let w = test_buf.layout_runs().next().map_or(0.0, |r| r.line_w);
            if w <= max_w {
                display = candidate;
                buf = test_buf;
                break;
            }
        }
    }
    let _ = display;

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(rgba_color(col));

    if let Some(run) = buf.layout_runs().next() {
        for glyph in run.glyphs {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let gx = x + physical.x as f32;
            let gy = baseline_y + physical.y as f32;
            if let Some(path) = build_glyph_path(fonts, physical.cache_key) {
                pix.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::from_translate(gx, gy),
                    None,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_right(
    pix: &mut Pixmap,
    fonts: &mut MenuFonts,
    text: &str,
    weight: u16,
    fsize: f32,
    col: [u8; 4],
    right_x: f32,
    baseline_y: f32,
) {
    let buf = shape_single_line(fonts, text, weight, fsize);
    let line_w = buf.layout_runs().next().map_or(0.0, |r| r.line_w);
    draw_text_line(
        pix,
        fonts,
        text,
        weight,
        fsize,
        col,
        right_x - line_w,
        baseline_y,
        line_w + 4.0,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_text_centered(
    pix: &mut Pixmap,
    fonts: &mut MenuFonts,
    text: &str,
    weight: u16,
    fsize: f32,
    col: [u8; 4],
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
) {
    let buf = shape_single_line(fonts, text, weight, fsize);
    let line_w = buf.layout_runs().next().map_or(0.0, |r| r.line_w);
    let x = rx + (rw - line_w) * 0.5;
    let baseline_y = ry + (rh + fsize * 0.70) * 0.5;
    draw_text_line(pix, fonts, text, weight, fsize, col, x, baseline_y, rw);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tray_state() -> TrayState {
        let presets: Vec<(String, String)> = justclock_core::builtin_presets()
            .into_iter()
            .map(|p| (p.meta.id, p.meta.name))
            .collect();
        TrayState {
            locked: true,
            visible: true,
            always_on_top: false,
            start_with_windows: false,
            active_preset_id: "vertical_calendar".to_owned(),
            presets,
        }
    }

    #[test]
    fn renders_main_menu_and_designs_flyout_cleanly() {
        let mut fonts = MenuFonts::new();
        let state = sample_tray_state();
        let main_layout = MainLayout::compute();
        let sub_layout = SubLayout::compute(state.presets.len());

        let main_pix = render_main_menu_pixmap(
            &mut fonts,
            &state,
            &main_layout,
            Some(MainItem::Designs),
            true,
            1.5,
        );
        assert!(main_pix.is_some());
        if let Some(p) = &main_pix {
            assert!(p.data().iter().skip(3).step_by(4).any(|&a| a > 200));
        }

        let sub_pix = render_designs_flyout_pixmap(
            &mut fonts,
            &state,
            &sub_layout,
            Some(15),
            SUB_ROW_H * 11.0,
            1.5,
        );
        assert!(sub_pix.is_some());
        if let Some(p) = &sub_pix {
            assert!(p.data().iter().skip(3).step_by(4).any(|&a| a > 200));
        }

        // Optional preview composite PNG for visual inspection when JUSTCLOCK_SAVE_TRAY_PREVIEW is set.
        if let Ok(out_path) = std::env::var("JUSTCLOCK_SAVE_TRAY_PREVIEW")
            && let (Some(mp), Some(sp)) = (&main_pix, &sub_pix)
        {
            let total_w = sp.width() + mp.width() + 24;
            let total_h = sp.height().max(mp.height()) + 32;
            if let Some(mut canvas) = Pixmap::new(total_w, total_h) {
                canvas.fill(Color::from_rgba8(14, 18, 24, 255));
                canvas.draw_pixmap(
                    12,
                    16,
                    sp.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                canvas.draw_pixmap(
                    (sp.width() + 12) as i32,
                    16,
                    mp.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let _ = canvas.save_png(out_path);
            }
        }
    }

    #[test]
    fn hit_testing_maps_all_main_rows_and_scrolled_flyout_items() {
        let main_layout = MainLayout::compute();
        for (item, ry) in main_layout.rows {
            assert_eq!(main_layout.hit_test(80.0, ry + ROW_H * 0.5), Some(item));
        }
        assert_eq!(main_layout.hit_test(80.0, 12.0), None);

        let sub_layout = SubLayout::compute(44);
        assert_eq!(
            sub_layout.hit_test(80.0, sub_layout.list_top + 10.0, SUB_ROW_H * 5.0, 44),
            Some(5)
        );
        assert_eq!(sub_layout.hit_test(80.0, 10.0, 0.0, 44), None);
    }
}
