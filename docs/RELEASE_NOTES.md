## JustClock v0.1.0 — Initial Cross-Platform Release

**JustClock** is an ultra-lightweight, native desktop clock and customizable widget engine written in Rust — designed for **~11 MB idle RAM**, **0% GPU overlay**, **78+ handcrafted clock designs**, real-time RGB hue cycling, interactive layout editing, and **100% offline privacy**.

### Highlights
- **Ultra-Light Native Architecture:** Pure native desktop overlay (`~11 MB` Private RAM on Windows, `~18 MB` RSS on Linux, **0% GPU**) paired with an isolated on-demand `egui` Settings Studio (`0 MB` UI RAM once closed).
- **78+ Handcrafted Minimalist Designs:** Editorial serif, Swiss typography, orbital/curved arcs, Bauhaus & railway analog dials, translucent ribbon bars, corner blocks, and ASCII/pixel clocks — with instant search, inline preset renaming, and `.toml` import/export.
- **Smooth RGB Hue Cycle & Adaptive Fill Modes:** Supports **Solid**, **Linear/Radial Gradient**, **RGB Cycle** (smooth 9-stop wave, `per_char` flowing rainbow, 7 presets, and 2–5 custom color stops), and **Hollow Outline**. Automatically sleeps at 1 Hz (or 1/min) when static and pauses during fullscreen apps or screen lock.
- **Interactive Studio Preview & TOML Code Editor:** Drag layers with snap guides, resize desktop canvas bounds, `Fit Content`, Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), and edit raw `.toml` themes live with instant preview and revert.
- **Native Windows, Linux & macOS Backends:**
  - **Windows:** Win32 per-pixel alpha layered window, Custom Dark System Tray with `TaskbarCreated` auto-recovery, lock-screen pause, and HKCU autostart.
  - **Linux:** Native Wayland `wlr-layer-shell` with automatic X11 32-bit ARGB fallback, pure-Rust StatusNotifierItem tray (`ksni`), and XDG autostart.
  - **macOS:** Native AppKit Retina `NSWindow` across all Spaces, Menu Bar `NSStatusItem` (`LSUIElement`), and LaunchAgent autostart.

### Release Packages Included
- **Windows (x64):** Inno Setup (`-setup.exe`), Windows Installer (`.msi`), Standalone (`_portable.exe`), and Portable Archive (`_portable.zip` with `portable.flag`)
- **Linux (x86_64):** Universal `.AppImage`, Debian/Ubuntu `.deb`, Fedora/RHEL `.rpm`, and Portable `.tar.gz`
- **macOS (Apple Silicon, Intel & Universal):** `.dmg` disk images, Universal `.pkg` installer, and Portable `.zip`
- **Checksums:** `SHA256SUMS.txt`

> **macOS First Launch:** Community builds are ad-hoc signed. On first open, right-click `JustClock.app` → **Open**, or run `xattr -cr /Applications/JustClock.app`.
