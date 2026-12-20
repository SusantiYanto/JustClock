<div align="center">

<img src="docs/images/hero-banner.png" alt="JustClock v0.1.0 — Ultra-Lightweight Native Desktop Clock" width="100%" />

<br />

[![Latest Release](https://img.shields.io/github/v/release/SusantiYanto/JustClock?style=for-the-badge&logo=github&label=Release&color=F4F4F6&labelColor=18181C)](https://github.com/SusantiYanto/JustClock/releases/latest)
[![Platforms](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20%7C%20macOS-34D399?style=for-the-badge&labelColor=18181C)](https://susantiyanto.github.io/JustClock/)
[![Built With](https://img.shields.io/badge/Engine-Rust%20%2B%20tiny--skia-E4E4EA?style=for-the-badge&logo=rust&labelColor=18181C)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-9C9CA8?style=for-the-badge&labelColor=18181C)](#license)

<p>
  <strong>An ultra-lightweight, native desktop clock &amp; customizable widget engine written in Rust.</strong><br />
  Engineered for <strong>~11 MB idle RAM</strong>, <strong>0% idle CPU &amp; 0% GPU</strong>, <strong>78+ handcrafted designs</strong>, smooth RGB hue cycling, interactive layout editing, and <strong>100% offline privacy</strong>.
</p>

<p>
  <a href="https://susantiyanto.github.io/JustClock/"><strong>⬇ Download JustClock v0.1.0</strong></a> ·
  <a href="#-whats-new-in-v010"><strong>✨ Highlights</strong></a> ·
  <a href="#-key-features"><strong>✦ Key Features</strong></a> ·
  <a href="#-downloads-v010"><strong>📦 All Installers</strong></a> ·
  <a href="#-custom-toml-themes--rgb-cycle"><strong>🎨 TOML Themes</strong></a> ·
  <a href="#-building-from-source"><strong>🛠️ Build from Source</strong></a>
</p>

</div>

---

## ✨ What's New in v0.1.0

- **⚡ Ultra-Light Two-Process Native Architecture:** Pure native overlay daemon (`~11 MB` Private RAM on Windows, `~18 MB` RSS on Linux, **0% GPU**) paired with an isolated on-demand `egui` Settings Studio (`0 MB` UI RAM once closed).
- **🎨 78+ Handcrafted Minimalist Designs:** Editorial serif, Swiss typographic, curved/orbital arcs, Bauhaus & railway analog dials, ASCII & dot-matrix retro faces, translucent ribbons, vertical sidebars, and corner blocks — all customizable with inline preset renaming.
- **🌈 Smooth Real-Time RGB Hue Cycle:** Built-in `hue_cycle` fill engine supporting smooth 9-stop wave gradients, `per_char` flowing rainbow mode, 7 RGB presets, and 2–5 custom color stops — automatically waking at 30 FPS only when animated and sleeping at 1 Hz or 1/min otherwise.
- **📐 Interactive Studio Preview & Live TOML Editor:** Drag layers directly on the canvas with center snap guides, resize the desktop bounding frame, fit content automatically, undo/redo (`Ctrl+Z` / `Ctrl+Y`), or edit the raw `.toml` theme live with instant hot-preview and revert.
- **🌐 True Cross-Platform Native Backends:** Zero Electron, zero WebView. Dedicated native implementations for **Windows** (Win32 Layered Per-Pixel Alpha + Custom Dark Tray), **Linux** (Wayland `wlr-layer-shell` + automatic X11 32-bit ARGB fallback + `ksni` Tray), and **macOS** (AppKit `NSWindow` Retina + Menu Bar `NSStatusItem` + LaunchAgent).

---

## 🖼️ Settings Studio & Custom Dark System Tray

<p align="center">
  <img src="docs/images/screenshot-settings.png" alt="JustClock Settings Studio with Live Preview and 78+ Designs" width="100%" />
</p>

<p align="center">
  <img src="docs/images/screenshot-tray.png" alt="JustClock Custom Dark System Tray Menu and Designs Flyout" width="88%" />
</p>

---

## ✦ Key Features

| Category | Highlights |
| :--- | :--- |
| **⚡ Ultra-Lightweight Rust Core** | Single `~8 MB` native binary, SIMD-accelerated `tiny-skia` + `cosmic-text` layout cache, `~11 MB` Private RAM, **0% GPU**, and near **0% CPU** on static/1-second clocks. |
| **🎨 78+ Built-In Clock Presets** | Signature, Editorial, Classic Analog, Curved &amp; Orbital, Edge/Corner, Ribbon Bars, and ASCII/Pixel designs — plus instant search, inline rename, and one-click `.toml` import/export. |
| **🌈 Adaptive Fill Modes &amp; Palettes** | Switch seamlessly between **Solid**, **Linear/Radial Gradient**, **RGB Cycle** (smooth wave, per-character, or 2–5 custom stops), and **Hollow Outline** with curated dark/light color palettes. |
| **📐 Visual Layout Editor** | Interactive preview canvas with `Dark / Dusk / Light / Grid` backdrops, drag-and-drop layers, smart snap guides, resizable desktop bounds, `Fit Content`, and `Ctrl+Z` / `Ctrl+Y` Undo/Redo. |
| **📝 Hackable TOML Theme Engine** | Every clock is a clean, readable `.toml` file with layers (text, shapes, rings, analog hands, progress bars), variables (`{hour_24}`, `{day_upper}`, `{month_short}`, etc.), and live code editing. |
| **🖥️ Native OS Integration** | Click-through **Lock Position**, **Desktop / Normal / Always on Top** layering, multi-monitor positioning, **Start at Login**, and automatic pause during fullscreen apps or screen lock. |
| **🔒 100% Local &amp; Portable** | Zero accounts, zero network calls, zero telemetry. Place a `portable.flag` file beside the binary to keep `config.toml`, custom `themes/`, and custom `fonts/` completely self-contained. |

---

## 📊 Performance Comparison

| Metric | **JustClock (Native Rust)** | **Rainmeter (C++ / Skins)** | **Electron / WebView Clock Widgets** |
| :--- | :--- | :--- | :--- |
| **Binary / Install Size** | **~8–12 MB** (single binary) | ~20–50 MB (+ skins) | ~120–250 MB |
| **RAM — Desktop Overlay** | **~9–18 MB** *(0% GPU)* | ~25–60 MB | ~150–350 MB |
| **CPU — Standard Clock** | **~0.0–0.1%** *(1 Hz / 1/min wake)* | ~0.2–1.0% | ~1–4% |
| **CPU — 30 FPS RGB Cycle** | **~4.7%** *(SIMD raster + layout cache)* | ~6–12% | ~10–20% |
| **Fullscreen / Lock Screen** | **0% CPU** *(auto-paused)* | Manual skin rules | Often stays active |
| **OS Support** | **Windows · Linux · macOS** | Windows only | Cross-platform (heavy) |
| **Privacy &amp; Price** | **Free, MIT, 100% offline** | Free, open-source | Varies |

---

## 📦 Downloads (v0.1.0)

Visit the [**JustClock Download Page**](https://susantiyanto.github.io/JustClock/) (auto-detects your OS) or grab installers directly from [**GitHub Releases (v0.1.0)**](https://github.com/SusantiYanto/JustClock/releases/latest):

### 🪟 Windows (Windows 10 &amp; Windows 11, 64-bit)
| Package | File | Description |
| :--- | :--- | :--- |
| **Windows Installer (Recommended)** | `JustClock_0.1.0_windows_x64-setup.exe` | Inno Setup installer with Start Menu, Desktop shortcut, &amp; autostart option |
| **Windows MSI** | `JustClock_0.1.0_windows_x64.msi` | Standard per-user Windows MSI installer package |
| **Windows Portable ZIP** | `JustClock_0.1.0_windows_x64_portable.zip` | Extract anywhere and run (`portable.flag` included for local config/themes) |
| **Windows Standalone EXE** | `JustClock_0.1.0_windows_x64_portable.exe` | Single self-contained executable with zero installation |

### 🐧 Linux (`x86_64` / `amd64` — Wayland &amp; X11)
| Distro / Format | File | Install / Run Command |
| :--- | :--- | :--- |
| **Universal Linux (AppImage)** | `JustClock_0.1.0_linux_amd64.AppImage` | `chmod +x JustClock_*.AppImage && ./JustClock_*.AppImage` |
| **Ubuntu / Debian / Mint / Pop!_OS** | `JustClock_0.1.0_linux_amd64.deb` | `sudo apt install ./JustClock_0.1.0_linux_amd64.deb` |
| **Fedora / RHEL / openSUSE** | `JustClock_0.1.0_linux_x86_64.rpm` | `sudo dnf install ./JustClock_0.1.0_linux_x86_64.rpm` |
| **Portable Tarball** | `JustClock_0.1.0_linux_x64_portable.tar.gz` | `tar -xzf JustClock_*_portable.tar.gz && ./JustClock_*/justclock` |

### 🍎 macOS (Apple Silicon M1–M4 &amp; Intel)
| Format | File | Description |
| :--- | :--- | :--- |
| **Universal Disk Image (Recommended)** | `JustClock_0.1.0_macos_universal.dmg` | Single universal `JustClock.app` for both Apple Silicon &amp; Intel Macs |
| **Universal Installer Package** | `JustClock_0.1.0_macos_universal.pkg` | Guided macOS installer placing `JustClock.app` in `/Applications` |
| **Apple Silicon (`arm64`)** | `JustClock_0.1.0_macos_arm64.dmg` / `_portable.zip` | Native Apple Silicon build (`AppKit` Retina + Menu Bar) |
| **Intel (`x64`)** | `JustClock_0.1.0_macos_x64.dmg` / `_portable.zip` | Dedicated Intel x86_64 build |

> 🔐 **Integrity Verification:** SHA-256 checksums for every release artifact are provided in `SHA256SUMS.txt` on the Releases page.
>
> 🍎 **macOS First Launch:** Because community builds are ad-hoc signed, on first open right-click `JustClock.app` → **Open**, or run `xattr -cr /Applications/JustClock.app`.

---

## 🎨 Custom TOML Themes &amp; RGB Cycle

Every preset in JustClock is a transparent, editable TOML definition — see [examples/ribbon_bars_hue_cycle.toml](examples/ribbon_bars_hue_cycle.toml) for a complete example. You can add real-time RGB color cycling to any text layer:

```toml
[[layers]]
type = "text"
id = "clock_time"
content = "{hour_24}:{minute}:{second}"
font = "Outfit"
size = 72.0
x = 24.0
y = 20.0
width = 360.0
align = "center"

[layers.fill]
kind = "hue_cycle"
speed = 0.2          # Full color revolutions per second
offset = 120.0       # Initial hue phase offset (0..360)
saturation = 1.0     # 0.0..1.0
lightness = 0.6      # 0.0..1.0
per_char = true      # Optional flowing rainbow across characters
```

### Launch Flags

```bash
justclock                  # Start desktop overlay (or open Settings if already running)
justclock --settings       # Open the Settings Studio directly
justclock --settings --tab code   # Open directly to the TOML Code editor
```

---

## 🛠️ Building from Source

### Workspace Architecture
```text
JustClock/
├── crates/
│   ├── justclock-core/      # Config, TOML theme schema, 78+ modular presets, time formatting
│   ├── justclock-render/    # tiny-skia vector rasterizer, cosmic-text layout cache, RGB hue engine
│   ├── justclock-platform/  # Native OS hosts: win32.rs, linux.rs (Wayland+X11+ksni), macos.rs (AppKit)
│   ├── justclock-ui/        # Modular egui Settings Studio (Designs, Appearance, Position, Code, Preview)
│   └── justclock-app/       # Single-binary entrypoint, overlay loop, IPC & on-demand Settings launcher
├── assets/                  # Embedded open-source fonts & application icons (.ico, .png)
├── examples/                # Sample custom TOML clock themes
├── packaging/               # Windows Inno Setup & WiX MSI, Linux .desktop, macOS Info.plist
├── docs/                    # GitHub Pages download site & showcase visuals
└── .github/workflows/       # Automated CI, GitHub Pages, and 14-package 3-OS Release pipeline
```

### Build Commands (Requires Rust 1.85+ / Edition 2024)
- **Windows:**
  ```powershell
  git clone https://github.com/SusantiYanto/JustClock.git
  cd JustClock
  cargo build --release
  .\target\release\justclock.exe
  ```
- **Linux (Ubuntu / Debian):**
  ```bash
  sudo apt update && sudo apt install -y \
    pkg-config libgl1-mesa-dev libx11-dev libxkbcommon-dev libwayland-dev
  git clone https://github.com/SusantiYanto/JustClock.git
  cd JustClock
  cargo build --release
  ./target/release/justclock
  ```
- **macOS:**
  ```bash
  xcode-select --install
  git clone https://github.com/SusantiYanto/JustClock.git
  cd JustClock
  cargo build --release
  ./target/release/justclock
  ```

---

## License

<div align="center">
  <sub>Built with ✦ using <strong>Rust &amp; tiny-skia</strong> · Licensed under the <a href="LICENSE">MIT License</a></sub>
</div>
