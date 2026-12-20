use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::presets::default_preset;
use crate::theme::Theme;
use crate::time::Locale;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZOrderMode {
    #[default]
    Desktop,
    Normal,
    AlwaysOnTop,
}

impl ZOrderMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Pin to Desktop",
            Self::Normal => "Normal Window",
            Self::AlwaysOnTop => "Always on Top",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    #[default]
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

/// Integer screen rectangle `(x, y, w, h)` for monitor bounds and positioning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RectI32 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl ScreenAnchor {
    #[must_use]
    pub const fn all_grid() -> [[Self; 3]; 3] {
        [
            [Self::TopLeft, Self::TopCenter, Self::TopRight],
            [Self::MiddleLeft, Self::Center, Self::MiddleRight],
            [Self::BottomLeft, Self::BottomCenter, Self::BottomRight],
        ]
    }

    /// Computes top-left pixel `(x, y)` inside `monitor`.
    #[must_use]
    pub fn resolve_position(
        self,
        monitor: RectI32,
        clock_w: i32,
        clock_h: i32,
        offset_x: i32,
        offset_y: i32,
    ) -> (i32, i32) {
        let base_x = match self {
            Self::TopLeft | Self::MiddleLeft | Self::BottomLeft => monitor.x + 36,
            Self::TopCenter | Self::Center | Self::BottomCenter => {
                monitor.x + (monitor.w - clock_w) / 2
            }
            Self::TopRight | Self::MiddleRight | Self::BottomRight => {
                monitor.x + monitor.w - clock_w - 36
            }
        };
        let base_y = match self {
            Self::TopLeft | Self::TopCenter | Self::TopRight => monitor.y + 36,
            Self::MiddleLeft | Self::Center | Self::MiddleRight => {
                monitor.y + (monitor.h - clock_h) / 2
            }
            Self::BottomLeft | Self::BottomCenter | Self::BottomRight => {
                monitor.y + monitor.h - clock_h - 64
            }
        };
        (base_x + offset_x, base_y + offset_y)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopSettings {
    #[serde(default)]
    pub z_order: ZOrderMode,
    #[serde(default = "default_true")]
    pub locked: bool,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub anchor: ScreenAnchor,
    #[serde(default)]
    pub offset_x: i32,
    #[serde(default)]
    pub offset_y: i32,
    #[serde(default)]
    pub monitor_index: usize,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub locale: Locale,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default)]
    pub hide_on_fullscreen: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_scale() -> f32 {
    1.0
}

const fn default_opacity() -> f32 {
    1.0
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            z_order: ZOrderMode::Desktop,
            locked: true,
            visible: true,
            anchor: ScreenAnchor::Center,
            offset_x: 0,
            offset_y: -40,
            monitor_index: 0,
            scale: 1.0,
            opacity: 1.0,
            locale: Locale::En,
            start_with_windows: false,
            hide_on_fullscreen: false,
        }
    }
}

/// Top-level persisted application configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub desktop: DesktopSettings,
    pub active_theme: Theme,
    /// Optional user-customized display names keyed by preset `meta.id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub preset_names: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            desktop: DesktopSettings::default(),
            active_theme: default_preset(),
            preset_names: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => {
                let mut cfg = match toml::from_str::<Self>(&raw) {
                    Ok(parsed) => parsed,
                    Err(_) => {
                        let backup_path = path.with_extension("toml.bak");
                        let _ = fs::write(backup_path, &raw);
                        return Self::default();
                    }
                };
                if matches!(
                    cfg.active_theme.meta.id.as_str(),
                    "lunar_bowl" | "top_dome" | "bottom_horizon_dome"
                ) {
                    cfg.active_theme = default_preset();
                } else if cfg.active_theme.meta.id == "right_orbit" {
                    let mut migrated = crate::presets::left_orbit();
                    migrated.canvas.flip_x = !cfg.active_theme.canvas.flip_x;
                    migrated.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    cfg.active_theme = migrated;
                } else if cfg.active_theme.meta.id == "left_orbit"
                    && cfg.active_theme.meta.version < 2
                {
                    let mut upgraded = crate::presets::left_orbit();
                    upgraded.canvas.flip_x = cfg.active_theme.canvas.flip_x;
                    upgraded.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    upgraded.palette = cfg.active_theme.palette.clone();
                    cfg.active_theme = upgraded;
                } else if cfg.active_theme.meta.id == "corner_arc_tl"
                    && cfg.active_theme.meta.version < 2
                {
                    let mut upgraded = crate::presets::corner_arc_tl();
                    upgraded.canvas.flip_x = cfg.active_theme.canvas.flip_x;
                    upgraded.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    upgraded.palette = cfg.active_theme.palette.clone();
                    cfg.active_theme = upgraded;
                } else if matches!(
                    cfg.active_theme.meta.id.as_str(),
                    "corner_block_tl" | "corner_block_br" | "corner_block_bl"
                ) || (cfg.active_theme.meta.id == "corner_block_tr"
                    && cfg.active_theme.meta.version < 2)
                {
                    let (def_fx, def_fy) = match cfg.active_theme.meta.id.as_str() {
                        "corner_block_tl" => (true, false),
                        "corner_block_br" => (false, true),
                        "corner_block_bl" => (true, true),
                        _ => (false, false),
                    };
                    let mut migrated = crate::presets::corner_block_tr();
                    migrated.canvas.flip_x = cfg.active_theme.canvas.flip_x ^ def_fx;
                    migrated.canvas.flip_y = cfg.active_theme.canvas.flip_y ^ def_fy;
                    migrated.palette = cfg.active_theme.palette.clone();
                    cfg.active_theme = migrated;
                } else if cfg.active_theme.meta.id == "corner_frame"
                    && cfg.active_theme.meta.version < 2
                {
                    let mut upgraded = crate::presets::corner_frame();
                    upgraded.canvas.flip_x = cfg.active_theme.canvas.flip_x;
                    upgraded.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    upgraded.palette = cfg.active_theme.palette.clone();
                    cfg.active_theme = upgraded;
                } else if cfg.active_theme.meta.id == "diagonal_ink" {
                    let mut migrated = crate::presets::diagonal_blade();
                    migrated.canvas.flip_x = cfg.active_theme.canvas.flip_x;
                    migrated.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    cfg.active_theme = migrated;
                } else if cfg.active_theme.meta.version < 2
                    && matches!(
                        cfg.active_theme.meta.id.as_str(),
                        "ink_blossom" | "amber_editorial" | "editorial_frame" | "airy_hairline"
                    )
                {
                    let fresh = match cfg.active_theme.meta.id.as_str() {
                        "ink_blossom" => crate::presets::ink_blossom(),
                        "amber_editorial" => crate::presets::amber_editorial(),
                        "editorial_frame" => crate::presets::editorial_frame(),
                        _ => crate::presets::airy_hairline(),
                    };
                    let mut upgraded = fresh;
                    upgraded.canvas.flip_x = cfg.active_theme.canvas.flip_x;
                    upgraded.canvas.flip_y = cfg.active_theme.canvas.flip_y;
                    cfg.active_theme = upgraded;
                } else if cfg.active_theme.meta.id == "justclock_signature"
                    && cfg
                        .active_theme
                        .layers
                        .iter()
                        .any(|l| l.id() == "sig_colon_top")
                {
                    cfg.active_theme.meta.id = "sculptural_poster".into();
                    cfg.active_theme.meta.name = "Sculptural Poster".into();
                } else if cfg.active_theme.meta.id == "justclock_signature"
                    && cfg.active_theme.meta.name == "JustClock Signature"
                {
                    cfg.active_theme.meta.name = "JustClock".into();
                } else if cfg.active_theme.meta.id == "editorial_glass" {
                    // Upgrade older literal-hex gradient on Editorial Glass so color & palette edits apply immediately.
                    for layer in &mut cfg.active_theme.layers {
                        if let crate::theme::Layer::Text(t) = layer
                            && t.id == "eg_time"
                            && let crate::theme::FillStyle::LinearGradient {
                                start_color,
                                end_color,
                                ..
                            } = &mut t.fill
                            && start_color.eq_ignore_ascii_case("#FFFFFFEB")
                            && end_color.eq_ignore_ascii_case("#FFFFFF24")
                        {
                            *start_color = "@primary".into();
                            *end_color = "@muted".into();
                            if cfg
                                .active_theme
                                .palette
                                .resolve("@muted")
                                .map_or(true, |c| c.a > 100)
                            {
                                cfg.active_theme.palette.set_hex("muted", "#FFFFFF28");
                            }
                        }
                    }
                }
                if let Some(custom_name) = cfg.preset_names.get(&cfg.active_theme.meta.id)
                    && !custom_name.trim().is_empty()
                {
                    cfg.active_theme.meta.name = custom_name.trim().to_owned();
                }
                cfg
            }
            Err(_) => Self::default(),
        }
    }

    /// Returns the custom display name for `id` if renamed by the user, or `default_name` otherwise.
    #[must_use]
    pub fn display_preset_name<'a>(&'a self, id: &str, default_name: &'a str) -> &'a str {
        self.preset_names
            .get(id)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default_name)
    }

    /// Saves or clears a custom display name for preset `id`.
    /// Passing an empty/whitespace name or the `default_name` clears the override cleanly.
    pub fn set_preset_name(&mut self, id: &str, new_name: &str, default_name: Option<&str>) {
        let trimmed = new_name.trim();
        let is_default = trimmed.is_empty()
            || default_name.is_some_and(|d| d.trim().eq_ignore_ascii_case(trimmed) && d.trim() == trimmed);
        if is_default {
            self.preset_names.remove(id);
            if self.active_theme.meta.id == id
                && let Some(def) = default_name
            {
                self.active_theme.meta.name = def.to_owned();
            }
        } else {
            let owned = trimmed.to_owned();
            self.preset_names.insert(id.to_owned(), owned.clone());
            if self.active_theme.meta.id == id {
                self.active_theme.meta.name = owned;
            }
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self)?;
        let tmp_path = path.with_extension("toml.tmp");
        fs::write(&tmp_path, encoded)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }
}

/// Resolved directories for configs, user themes, and drop-in fonts.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub user_themes_dir: PathBuf,
    pub user_fonts_dir: PathBuf,
    pub bundled_assets_dir: PathBuf,
}

impl AppPaths {
    #[must_use]
    pub fn resolve() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from));

        let portable_base = exe_dir
            .as_ref()
            .filter(|dir| dir.join("portable.flag").exists())
            .cloned();

        let base = portable_base.unwrap_or_else(|| {
            ProjectDirs::from("io", "JustClock", "JustClock")
                .map(|d| d.config_dir().to_path_buf())
                .unwrap_or_else(|| PathBuf::from(".justclock"))
        });

        let bundled_assets_dir = exe_dir
            .map(|d| d.join("assets"))
            .filter(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from("assets"));

        Self {
            config_file: base.join("config.toml"),
            user_themes_dir: base.join("themes"),
            user_fonts_dir: base.join("fonts"),
            bundled_assets_dir,
        }
    }

    pub fn ensure_user_dirs(&self) -> Result<(), CoreError> {
        if let Some(parent) = self.config_file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(&self.user_themes_dir)?;
        fs::create_dir_all(&self.user_fonts_dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_anchor_centers_and_offsets_properly() {
        let monitor = RectI32 {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let (x, y) = ScreenAnchor::Center.resolve_position(monitor, 520, 240, 10, -20);
        assert_eq!(x, 710);
        assert_eq!(y, 400);
    }

    #[test]
    fn app_config_roundtrips_toml() {
        let cfg = AppConfig::default();
        let raw = toml::to_string_pretty(&cfg);
        assert!(raw.is_ok());
        let parsed: Result<AppConfig, _> = toml::from_str(raw.as_deref().unwrap_or_default());
        assert_eq!(parsed.ok(), Some(cfg));
    }

    #[test]
    fn legacy_config_with_removed_fields_loads_cleanly() {
        let cfg = AppConfig::default();
        let mut raw = toml::to_string_pretty(&cfg).unwrap_or_default();
        raw = raw.replace(
            "[desktop]\n",
            "[desktop]\nreduced_motion = true\n",
        );
        raw.push_str("\n[active_theme.motion]\ntransition = \"none\"\nspring_stiffness = 300.0\n");
        let parsed: Result<AppConfig, _> = toml::from_str(&raw);
        assert!(parsed.is_ok(), "legacy config should ignore removed fields");
    }

    #[test]
    fn migrates_legacy_sculptural_signature_id_without_deleting_design() {
        let mut legacy = AppConfig::default();
        let mut poster = crate::presets::sculptural_poster();
        poster.meta.id = "justclock_signature".into();
        poster.meta.name = "JustClock Signature".into();
        legacy.active_theme = poster;

        let tmp = std::env::temp_dir().join("justclock_test_migrate_sculptural.toml");
        assert!(legacy.save_atomic(&tmp).is_ok());
        let loaded = AppConfig::load_or_default(&tmp);
        let _ = fs::remove_file(&tmp);

        assert_eq!(loaded.active_theme.meta.id, "sculptural_poster");
        assert_eq!(loaded.active_theme.meta.name, "Sculptural Poster");
    }

    #[test]
    fn backs_up_corrupt_config_before_falling_back_to_default() {
        let tmp = std::env::temp_dir().join("justclock_test_corrupt_cfg.toml");
        let bak = tmp.with_extension("toml.bak");
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);

        let broken = "[desktop\nthis is invalid toml ===";
        assert!(fs::write(&tmp, broken).is_ok());

        let loaded = AppConfig::load_or_default(&tmp);
        assert_eq!(loaded, AppConfig::default());
        assert_eq!(fs::read_to_string(&bak).ok().as_deref(), Some(broken));

        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);
    }

    #[test]
    fn preset_name_overrides_persist_and_reset_cleanly() {
        let mut cfg = AppConfig::default();
        let id = cfg.active_theme.meta.id.clone();
        let orig = cfg.active_theme.meta.name.clone();

        cfg.set_preset_name(&id, "My Daily Clock", Some(&orig));
        assert_eq!(cfg.display_preset_name(&id, &orig), "My Daily Clock");
        assert_eq!(cfg.active_theme.meta.name, "My Daily Clock");

        let tmp = std::env::temp_dir().join("justclock_test_preset_rename.toml");
        assert!(cfg.save_atomic(&tmp).is_ok());
        let loaded = AppConfig::load_or_default(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded.display_preset_name(&id, &orig), "My Daily Clock");
        assert_eq!(loaded.active_theme.meta.name, "My Daily Clock");

        // Clearing back to blank restores default name and removes override.
        cfg.set_preset_name(&id, "   ", Some(&orig));
        assert!(cfg.preset_names.is_empty());
        assert_eq!(cfg.display_preset_name(&id, &orig), orig.as_str());
        assert_eq!(cfg.active_theme.meta.name, orig);
    }
}
