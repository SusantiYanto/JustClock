#![cfg(target_os = "macos")]

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use justclock_core::{RectI32, ZOrderMode};
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapFormat,
    NSBitmapImageRep, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSDeviceRGBColorSpace, NSEventMask, NSImage, NSImageScaling, NSImageView, NSMenu, NSMenuItem,
    NSScreen, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_graphics::{CGWindowLevelForKey, CGWindowLevelKey};
use objc2_foundation::{
    NSDate, NSDefaultRunLoopMode, NSObject, NSPoint, NSRect, NSSize, NSString,
};

use crate::error::PlatformError;
use crate::host::{MonitorInfo, PlatformEvent, TrayState};
use crate::unix_common::{EventMailbox, UnixIpcServer, render_tray_icon_rgba};

pub use crate::unix_common::{
    SingleInstanceGuard, find_running_overlay_hwnd, send_ipc_payload,
    signal_existing_instance_open_settings,
};

/// No-op on macOS (AppKit and Retina backingScaleFactor handle HiDPI automatically).
pub fn enable_dpi_awareness() {}

/// Opens a directory in macOS Finder.
pub fn open_folder_in_file_manager(dir: &Path) {
    let _ = Command::new("open").arg(dir).spawn();
}

/// Attempts to bring an existing settings subprocess to front; returns `false` if not tracked.
pub fn focus_existing_settings_window() -> bool {
    false
}

/// Returns the primary display height in logical points (for converting top-left <-> bottom-left AppKit coordinates).
fn primary_screen_height(mtm: MainThreadMarker) -> f64 {
    let screens = NSScreen::screens(mtm);
    if !screens.is_empty() {
        screens.objectAtIndex(0).frame().size.height
    } else {
        1080.0
    }
}

/// Enumerates all connected macOS displays with logical bounds, visible work area, and Retina scale.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let Some(mtm) = MainThreadMarker::new() else {
        return default_mac_monitor();
    };
    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return default_mac_monitor();
    }
    let primary_h = screens.objectAtIndex(0).frame().size.height;
    let mut monitors = Vec::with_capacity(screens.len());

    for idx in 0..screens.len() {
        let screen = screens.objectAtIndex(idx);
        let frame = screen.frame();
        let visible = screen.visibleFrame();
        let dpi_scale = (screen.backingScaleFactor() as f32).clamp(1.0, 4.0);

        // Convert macOS bottom-left screen origin into unified top-left coordinates.
        let top_y = (primary_h - (frame.origin.y + frame.size.height)).round() as i32;
        let vis_top_y = (primary_h - (visible.origin.y + visible.size.height)).round() as i32;
        let bounds = RectI32 {
            x: frame.origin.x.round() as i32,
            y: top_y,
            w: frame.size.width.round().max(1.0) as i32,
            h: frame.size.height.round().max(1.0) as i32,
        };
        let work_area = RectI32 {
            x: visible.origin.x.round() as i32,
            y: vis_top_y,
            w: visible.size.width.round().max(1.0) as i32,
            h: visible.size.height.round().max(1.0) as i32,
        };
        monitors.push(MonitorInfo {
            index: idx,
            name: if idx == 0 {
                "Built-in / Primary".into()
            } else {
                format!("Display {}", idx + 1)
            },
            bounds,
            work_area,
            dpi_scale,
            is_primary: idx == 0,
        });
    }
    monitors
}

fn default_mac_monitor() -> Vec<MonitorInfo> {
    vec![MonitorInfo {
        index: 0,
        name: "Primary".into(),
        bounds: RectI32 {
            x: 0,
            y: 0,
            w: 1440,
            h: 900,
        },
        work_area: RectI32 {
            x: 0,
            y: 25,
            w: 1440,
            h: 875,
        },
        dpi_scale: 2.0,
        is_primary: true,
    }]
}

/// Configures or removes the macOS LaunchAgent (`~/Library/LaunchAgents/io.justclock.app.plist`).
pub fn set_start_with_windows(enable: bool) -> Result<(), PlatformError> {
    let path = launch_agent_path();
    set_launch_agent_at(&path, enable)
}

fn launch_agent_path() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join("Library")
        .join("LaunchAgents")
        .join("io.justclock.app.plist")
}

pub(crate) fn set_launch_agent_at(path: &Path, enable: bool) -> Result<(), PlatformError> {
    if enable {
        let exe = std::env::current_exe()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, format_launch_agent_plist(&exe))?;
    } else if path.exists() {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn format_launch_agent_plist(exe: &Path) -> String {
    let escaped = exe
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
    <key>Label</key>\n\
    <string>io.justclock.app</string>\n\
    <key>ProgramArguments</key>\n\
    <array>\n\
        <string>{escaped}</string>\n\
    </array>\n\
    <key>RunAtLoad</key>\n\
    <true/>\n\
</dict>\n\
</plist>\n"
    )
}

/// Fullscreen detection stub on macOS (non-intrusive; never requires Screen Recording permissions).
#[must_use]
pub fn is_fullscreen_app_active(_monitor: RectI32, _own_handle: isize) -> bool {
    false
}

// ============================================================================
// Native macOS Menu Bar Target (NSStatusItem + NSMenu)
// ============================================================================

struct TrayTargetIvars {
    mailbox: EventMailbox,
    preset_ids: RefCell<Vec<String>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TrayTargetIvars]
    struct MacTrayTarget;

    impl MacTrayTarget {
        #[unsafe(method(onSettings:))]
        fn on_settings(&self, _sender: &NSMenuItem) {
            self.ivars().mailbox.push(PlatformEvent::OpenSettings);
        }

        #[unsafe(method(onSelectPreset:))]
        fn on_select_preset(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            if tag >= 0
                && let Some(id) = self.ivars().preset_ids.borrow().get(tag as usize)
            {
                self.ivars()
                    .mailbox
                    .push(PlatformEvent::QuickSelectPreset(id.clone()));
            }
        }

        #[unsafe(method(onToggleLock:))]
        fn on_toggle_lock(&self, _sender: &NSMenuItem) {
            self.ivars().mailbox.push(PlatformEvent::ToggleLock);
        }

        #[unsafe(method(onToggleAlwaysOnTop:))]
        fn on_toggle_always_on_top(&self, _sender: &NSMenuItem) {
            self.ivars().mailbox.push(PlatformEvent::ToggleAlwaysOnTop);
        }

        #[unsafe(method(onToggleAutostart:))]
        fn on_toggle_autostart(&self, _sender: &NSMenuItem) {
            self.ivars().mailbox.push(PlatformEvent::ToggleAutostart);
        }

        #[unsafe(method(onExit:))]
        fn on_exit(&self, _sender: &NSMenuItem) {
            self.ivars().mailbox.push(PlatformEvent::Exit);
        }
    }
);

impl MacTrayTarget {
    fn new(mtm: MainThreadMarker, mailbox: EventMailbox) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TrayTargetIvars {
            mailbox,
            preset_ids: RefCell::new(Vec::new()),
        });
        // SAFETY: Standard NSObject `init` on a freshly allocated subclass instance.
        unsafe { msg_send![super(this), init] }
    }
}

fn build_mac_menu(
    mtm: MainThreadMarker,
    target: &MacTrayTarget,
    state: &TrayState,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    let empty_key = NSString::from_str("");

    // Header title (disabled informational row showing active preset).
    let active_name = state
        .presets
        .iter()
        .find(|(id, _)| *id == state.active_preset_id)
        .map_or("JustClock", |(_, name)| name.as_str());
    let header_title = NSString::from_str(&format!("JustClock — {active_name}"));
    // SAFETY: Valid NSString arguments for NSMenuItem initialization.
    let header_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &header_title,
            None,
            &empty_key,
        )
    };
    header_item.setEnabled(false);
    menu.addItem(&header_item);
    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // Settings
    let settings_title = NSString::from_str("Settings");
    // SAFETY: `target` implements `onSettings:`.
    let settings_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &settings_title,
            Some(sel!(onSettings:)),
            &empty_key,
        )
    };
    // SAFETY: `target` outlives the menu inside `MacOverlayHost`.
    unsafe { settings_item.setTarget(Some(target)) };
    menu.addItem(&settings_item);

    // Designs submenu
    let designs_title = NSString::from_str(&format!("Designs ({})", state.presets.len()));
    // SAFETY: Standard submenu host item.
    let designs_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &designs_title,
            None,
            &empty_key,
        )
    };
    let sub = NSMenu::new(mtm);
    let mut ids = Vec::with_capacity(state.presets.len());
    for (idx, (id, name)) in state.presets.iter().enumerate() {
        ids.push(id.clone());
        let label = NSString::from_str(name);
        // SAFETY: `target` implements `onSelectPreset:`.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &label,
                Some(sel!(onSelectPreset:)),
                &empty_key,
            )
        };
        item.setTag(idx as isize);
        item.setState(if *id == state.active_preset_id {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        // SAFETY: `target` outlives the submenu.
        unsafe { item.setTarget(Some(target)) };
        sub.addItem(&item);
    }
    *target.ivars().preset_ids.borrow_mut() = ids;
    designs_item.setSubmenu(Some(&sub));
    menu.addItem(&designs_item);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // Toggles
    for (title, checked, action) in [
        ("Lock Position", state.locked, sel!(onToggleLock:)),
        ("Always on Top", state.always_on_top, sel!(onToggleAlwaysOnTop:)),
        ("Start at Login", state.start_with_windows, sel!(onToggleAutostart:)),
    ] {
        let ns_title = NSString::from_str(title);
        // SAFETY: `target` implements each toggle selector.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_title,
                Some(action),
                &empty_key,
            )
        };
        item.setState(if checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        // SAFETY: `target` outlives the menu.
        unsafe { item.setTarget(Some(target)) };
        menu.addItem(&item);
    }

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let exit_title = NSString::from_str("Exit");
    // SAFETY: `target` implements `onExit:`.
    let exit_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &exit_title,
            Some(sel!(onExit:)),
            &empty_key,
        )
    };
    // SAFETY: `target` outlives the menu.
    unsafe { exit_item.setTarget(Some(target)) };
    menu.addItem(&exit_item);

    menu
}

fn nsimage_from_premultiplied_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    logical_w: f64,
    logical_h: f64,
) -> Option<Retained<NSImage>> {
    let w = width as isize;
    let h = height as isize;
    let bytes_per_row = (width as usize * 4) as isize;
    // SAFETY: Allocates an AppKit-owned bitmap buffer with matching RGBA dimensions.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w,
            h,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::empty(),
            bytes_per_row,
            32,
        )
    }?;
    let dst_ptr = rep.bitmapData();
    let total = (width as usize) * (height as usize) * 4;
    if dst_ptr.is_null() || rgba.len() < total {
        return None;
    }
    // SAFETY: Both pointers are valid for `total` bytes and non-overlapping.
    unsafe {
        std::ptr::copy_nonoverlapping(rgba.as_ptr(), dst_ptr, total);
    }

    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(logical_w, logical_h));
    img.addRepresentation(&rep);
    Some(img)
}

// ============================================================================
// Native macOS Overlay Window Host
// ============================================================================

/// Native macOS transparent borderless `NSWindow` overlay + Menu Bar `NSStatusItem` host.
pub struct MacOverlayHost {
    mtm: MainThreadMarker,
    app: Retained<NSApplication>,
    window: Retained<NSWindow>,
    image_view: Retained<NSImageView>,
    status_item: Retained<NSStatusItem>,
    tray_target: Retained<MacTrayTarget>,
    mailbox: EventMailbox,
    _ipc: UnixIpcServer,
    locked: Cell<bool>,
    logical_w: f64,
    logical_h: f64,
    pos_x: i32,
    pos_y: i32,
    last_observed_origin: Cell<(i32, i32)>,
}

impl MacOverlayHost {
    pub fn create(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        z_order: ZOrderMode,
        locked: bool,
        tray_state: TrayState,
    ) -> Result<Self, PlatformError> {
        let mtm = MainThreadMarker::new().ok_or_else(|| PlatformError::Backend {
            api: "MainThreadMarker",
            detail: "macOS overlay must be created on the main thread".into(),
        })?;

        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        let mailbox = EventMailbox::new(None);
        let ipc = UnixIpcServer::start(mailbox.clone())?;

        let primary_h = primary_screen_height(mtm);
        let scale = NSScreen::mainScreen(mtm)
            .map_or(2.0, |s| s.backingScaleFactor().max(1.0));
        let logical_w = (f64::from(width.max(1)) / scale).max(1.0);
        let logical_h = (f64::from(height.max(1)) / scale).max(1.0);
        let cocoa_y = primary_h - (f64::from(y) + logical_h);
        let rect = NSRect::new(
            NSPoint::new(f64::from(x), cocoa_y),
            NSSize::new(logical_w, logical_h),
        );

        // SAFETY: Valid borderless NSWindow creation on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setOpaque(false);
        let clear = NSColor::clearColor();
        window.setBackgroundColor(Some(&clear));
        window.setHasShadow(false);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setIgnoresMouseEvents(locked);
        window.setMovableByWindowBackground(!locked);

        let view_rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(logical_w, logical_h));
        let image_view = NSImageView::initWithFrame(NSImageView::alloc(mtm), view_rect);
        image_view.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        window.setContentView(Some(&image_view));

        // Menu Bar status item + native dropdown menu.
        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status_item.button(mtm) {
            if let Some(pix) = render_tray_icon_rgba(36)
                && let Some(img) = nsimage_from_premultiplied_rgba(
                    pix.width(),
                    pix.height(),
                    pix.data(),
                    18.0,
                    18.0,
                )
            {
                img.setTemplate(true);
                button.setImage(Some(&img));
            } else {
                button.setTitle(&NSString::from_str("JC"));
            }
        }
        let tray_target = MacTrayTarget::new(mtm, mailbox.clone());
        let menu = build_mac_menu(mtm, &tray_target, &tray_state);
        status_item.setMenu(Some(&menu));

        let host = Self {
            mtm,
            app,
            window,
            image_view,
            status_item,
            tray_target,
            mailbox,
            _ipc: ipc,
            locked: Cell::new(locked),
            logical_w,
            logical_h,
            pos_x: x,
            pos_y: y,
            last_observed_origin: Cell::new((x, y)),
        };

        host.apply_z_order(z_order);
        host.set_visible(true);
        Ok(host)
    }

    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        1
    }

    pub fn set_visible(&self, visible: bool) {
        if visible {
            self.window.orderFrontRegardless();
        } else {
            self.window.orderOut(None);
        }
    }

    pub fn set_position(&mut self, x: i32, y: i32) {
        if !self.locked.get() && self.pos_x == x && self.pos_y == y {
            return;
        }
        self.pos_x = x;
        self.pos_y = y;
        self.last_observed_origin.set((x, y));
        let primary_h = primary_screen_height(self.mtm);
        let cocoa_y = primary_h - (f64::from(y) + self.logical_h);
        self.window
            .setFrameOrigin(NSPoint::new(f64::from(x), cocoa_y));
    }

    pub fn set_locked(&self, locked: bool) {
        self.locked.set(locked);
        self.window.setIgnoresMouseEvents(locked);
        self.window.setMovableByWindowBackground(!locked);
    }

    pub fn apply_z_order(&self, mode: ZOrderMode) {
        let level = match mode {
            ZOrderMode::Desktop => {
                CGWindowLevelForKey(CGWindowLevelKey::DesktopWindowLevelKey) as isize + 1
            }
            ZOrderMode::Normal => {
                CGWindowLevelForKey(CGWindowLevelKey::NormalWindowLevelKey) as isize
            }
            ZOrderMode::AlwaysOnTop => {
                CGWindowLevelForKey(CGWindowLevelKey::FloatingWindowLevelKey) as isize
            }
        };
        self.window.setLevel(level);
    }

    pub fn update_tray_state(&self, state: TrayState) {
        let menu = build_mac_menu(self.mtm, &self.tray_target, &state);
        self.status_item.setMenu(Some(&menu));
    }

    pub fn present_premultiplied_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), PlatformError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let scale = self.window.backingScaleFactor().max(1.0);
        let lw = (f64::from(width) / scale).max(1.0);
        let lh = (f64::from(height) / scale).max(1.0);

        if (lw - self.logical_w).abs() > 0.5 || (lh - self.logical_h).abs() > 0.5 {
            self.logical_w = lw;
            self.logical_h = lh;
            let primary_h = primary_screen_height(self.mtm);
            let cocoa_y = primary_h - (f64::from(self.pos_y) + lh);
            let frame = NSRect::new(
                NSPoint::new(f64::from(self.pos_x), cocoa_y),
                NSSize::new(lw, lh),
            );
            self.window.setFrame_display(frame, false);
            self.image_view
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(lw, lh)));
        }

        if let Some(img) = nsimage_from_premultiplied_rgba(width, height, rgba, lw, lh) {
            self.image_view.setImage(Some(&img));
        }
        Ok(())
    }

    pub fn wait_and_pump(&self, timeout: Duration) -> (bool, Vec<PlatformEvent>) {
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            let step = remaining.min(Duration::from_millis(50));
            let mut wait_until = NSDate::dateWithTimeIntervalSinceNow(step.as_secs_f64());

            // SAFETY: Standard AppKit event pumping on the main thread.
            while let Some(ev) = unsafe {
                self.app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&wait_until),
                    NSDefaultRunLoopMode,
                    true,
                )
            } {
                self.app.sendEvent(&ev);
                if self.mailbox.has_pending() {
                    break;
                }
                // Drain remaining already-queued AppKit events without blocking again.
                wait_until = NSDate::distantPast();
            }

            // Detect user drag moves when unlocked (`Move Clock`).
            if !self.locked.get() {
                let frame = self.window.frame();
                let primary_h = primary_screen_height(self.mtm);
                let cur_x = frame.origin.x.round() as i32;
                let cur_y = (primary_h - (frame.origin.y + frame.size.height)).round() as i32;
                let prev = self.last_observed_origin.get();
                if (cur_x - prev.0).abs() >= 1 || (cur_y - prev.1).abs() >= 1 {
                    self.last_observed_origin.set((cur_x, cur_y));
                    self.mailbox
                        .push(PlatformEvent::WindowMoved { x: cur_x, y: cur_y });
                }
            }

            let events = self.mailbox.drain();
            if !events.is_empty() {
                return (true, events);
            }
            if Instant::now() >= deadline {
                return (true, Vec::new());
            }
        }
    }
}

impl Drop for MacOverlayHost {
    fn drop(&mut self) {
        let bar = NSStatusBar::systemStatusBar();
        bar.removeStatusItem(&self.status_item);
        self.window.orderOut(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_agent_plist_creates_and_removes_cleanly() {
        let path = std::env::temp_dir().join(format!(
            "justclock_test_agent_{}.plist",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);

        assert!(set_launch_agent_at(&path, true).is_ok());
        let xml = fs::read_to_string(&path).unwrap_or_default();
        assert!(xml.contains("io.justclock.app"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
        assert!(xml.contains("<true/>"));

        assert!(set_launch_agent_at(&path, false).is_ok());
        assert!(!path.exists());
    }
}
