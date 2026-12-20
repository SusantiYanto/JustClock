use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Straight (non-premultiplied) 8-bit sRGB color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);

    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Converts HSL (`hue_deg` wrapped to `0..360`, `saturation` and `lightness` in `0.0..=1.0`)
    /// into opaque 8-bit sRGB `Rgba`.
    #[must_use]
    pub fn from_hsl(hue_deg: f32, saturation: f32, lightness: f32) -> Self {
        let h = hue_deg.rem_euclid(360.0);
        let s = saturation.clamp(0.0, 1.0);
        let l = lightness.clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c * 0.5;

        let (rp, gp, bp) = if h < 60.0 {
            (c, x, 0.0)
        } else if h < 120.0 {
            (x, c, 0.0)
        } else if h < 180.0 {
            (0.0, c, x)
        } else if h < 240.0 {
            (0.0, x, c)
        } else if h < 300.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };

        let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Self::rgb(to_u8(rp), to_u8(gp), to_u8(bp))
    }

    /// Computes a time-driven hue-cycled RGB color:
    /// `hue = (elapsed_secs * speed * 360.0 + offset).rem_euclid(360.0)`.
    #[must_use]
    pub fn hue_cycle(
        elapsed_secs: f32,
        speed: f32,
        offset: f32,
        saturation: f32,
        lightness: f32,
    ) -> Self {
        let hue = (elapsed_secs * speed * 360.0 + offset).rem_euclid(360.0);
        Self::from_hsl(hue, saturation, lightness)
    }

    /// Gamma-aware cosine-eased interpolation between two sRGB colors for luminous, non-muddy transitions.
    #[must_use]
    pub fn lerp_smooth_linear(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let u = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
        let mix_ch = |a: u8, b: u8| -> u8 {
            let la = (f32::from(a) / 255.0).powf(2.2);
            let lb = (f32::from(b) / 255.0).powf(2.2);
            let lin = la + (lb - la) * u;
            (lin.max(0.0).powf(1.0 / 2.2) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        let a = (f32::from(self.a) + (f32::from(other.a) - f32::from(self.a)) * u)
            .round()
            .clamp(0.0, 255.0) as u8;
        Self::new(
            mix_ch(self.r, other.r),
            mix_ch(self.g, other.g),
            mix_ch(self.b, other.b),
            a,
        )
    }

    /// Seamlessly cycles through a custom list of RGB stops at normalized `phase` in `[0.0, 1.0)`.
    #[must_use]
    pub fn cycle_palette(phase: f32, stops: &[Self]) -> Self {
        if stops.is_empty() {
            return Self::from_hsl(phase * 360.0, 1.0, 0.6);
        }
        if stops.len() == 1 {
            return stops[0];
        }
        let p = phase.rem_euclid(1.0);
        let scaled = p * stops.len() as f32;
        let idx0 = (scaled.floor() as usize) % stops.len();
        let idx1 = (idx0 + 1) % stops.len();
        let frac = scaled - scaled.floor();
        stops[idx0].lerp_smooth_linear(stops[idx1], frac)
    }

    /// Parses `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` (leading `#` optional).
    pub fn parse_hex(input: &str) -> Result<Self, CoreError> {
        let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
        let bytes = hex.as_bytes();

        let expand_nibble = |b: u8| -> Result<u8, CoreError> {
            let v = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => return Err(CoreError::InvalidColor(input.to_owned())),
            };
            Ok((v << 4) | v)
        };

        let parse_pair = |hi: u8, lo: u8| -> Result<u8, CoreError> {
            let h = match hi {
                b'0'..=b'9' => hi - b'0',
                b'a'..=b'f' => hi - b'a' + 10,
                b'A'..=b'F' => hi - b'A' + 10,
                _ => return Err(CoreError::InvalidColor(input.to_owned())),
            };
            let l = match lo {
                b'0'..=b'9' => lo - b'0',
                b'a'..=b'f' => lo - b'a' + 10,
                b'A'..=b'F' => lo - b'A' + 10,
                _ => return Err(CoreError::InvalidColor(input.to_owned())),
            };
            Ok((h << 4) | l)
        };

        match bytes.len() {
            3 => Ok(Self::new(
                expand_nibble(bytes[0])?,
                expand_nibble(bytes[1])?,
                expand_nibble(bytes[2])?,
                255,
            )),
            4 => Ok(Self::new(
                expand_nibble(bytes[0])?,
                expand_nibble(bytes[1])?,
                expand_nibble(bytes[2])?,
                expand_nibble(bytes[3])?,
            )),
            6 => Ok(Self::new(
                parse_pair(bytes[0], bytes[1])?,
                parse_pair(bytes[2], bytes[3])?,
                parse_pair(bytes[4], bytes[5])?,
                255,
            )),
            8 => Ok(Self::new(
                parse_pair(bytes[0], bytes[1])?,
                parse_pair(bytes[2], bytes[3])?,
                parse_pair(bytes[4], bytes[5])?,
                parse_pair(bytes[6], bytes[7])?,
            )),
            _ => Err(CoreError::InvalidColor(input.to_owned())),
        }
    }

    #[must_use]
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                self.r, self.g, self.b, self.a
            )
        }
    }

    #[must_use]
    pub fn with_alpha_factor(self, factor: f32) -> Self {
        let clamped = factor.clamp(0.0, 1.0);
        let a = (f32::from(self.a) * clamped).round().clamp(0.0, 255.0) as u8;
        Self { a, ..self }
    }

    #[must_use]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
            a: mix(self.a, other.a),
        }
    }

    /// Relative luminance in `[0.0, 1.0]` for contrast checks and wallpaper adaptation.
    #[must_use]
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let s = f32::from(c) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }
}

/// Semantic color palette referenced by `@token` inside a theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorPalette {
    #[serde(flatten)]
    pub tokens: BTreeMap<String, String>,
}

impl Default for ColorPalette {
    fn default() -> Self {
        let mut tokens = BTreeMap::new();
        tokens.insert("primary".into(), "#F5F2EB".into());
        tokens.insert("secondary".into(), "#C8C1B4".into());
        tokens.insert("accent".into(), "#E2B15B".into());
        tokens.insert("surface".into(), "#14161ACC".into());
        tokens.insert("border".into(), "#FFFFFF26".into());
        tokens.insert("glow".into(), "#E2B15B".into());
        tokens.insert("muted".into(), "#8E939E".into());
        Self { tokens }
    }
}

impl ColorPalette {
    #[must_use]
    pub fn from_pairs<const N: usize>(pairs: [(&str, &str); N]) -> Self {
        let mut tokens = BTreeMap::new();
        for (k, v) in pairs {
            tokens.insert(k.to_owned(), v.to_owned());
        }
        Self { tokens }
    }

    /// Resolves either a literal hex color (`#RRGGBB[AA]`) or a palette reference (`@accent`).
    pub fn resolve(&self, spec: &str) -> Result<Rgba, CoreError> {
        let trimmed = spec.trim();
        if let Some(token_name) = trimmed.strip_prefix('@') {
            let hex = self
                .tokens
                .get(token_name)
                .ok_or_else(|| CoreError::UnknownPaletteToken(token_name.to_owned()))?;
            Rgba::parse_hex(hex)
        } else {
            Rgba::parse_hex(trimmed)
        }
    }

    pub fn get_hex(&self, token: &str) -> Option<&str> {
        self.tokens.get(token).map(String::as_str)
    }

    pub fn set_hex(&mut self, token: impl Into<String>, hex: impl Into<String>) {
        self.tokens.insert(token.into(), hex.into());
    }
}

/// Curated colorway preset that can re-skin any theme in one click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colorway {
    pub id: &'static str,
    pub name: &'static str,
    pub mood: &'static str,
    pub palette: ColorPalette,
}

#[must_use]
pub fn builtin_colorways() -> Vec<Colorway> {
    vec![
        Colorway {
            id: "pure_white",
            name: "Pure White",
            mood: "Crisp neutral monochrome white for any dark wallpaper",
            palette: ColorPalette::from_pairs([
                ("primary", "#FFFFFF"),
                ("secondary", "#CBD5E1"),
                ("accent", "#E2E8F0"),
                ("surface", "#121317D9"),
                ("border", "#FFFFFF34"),
                ("glow", "#FFFFFF"),
                ("muted", "#94A3B8"),
            ]),
        },
        Colorway {
            id: "obsidian_gold",
            name: "Obsidian Gold",
            mood: "Warm editorial luxury on deep charcoal",
            palette: ColorPalette::from_pairs([
                ("primary", "#F7F3EA"),
                ("secondary", "#D8CCB8"),
                ("accent", "#E5B55C"),
                ("surface", "#13151AD9"),
                ("border", "#E5B55C48"),
                ("glow", "#E5B55C"),
                ("muted", "#A49B8E"),
            ]),
        },
        Colorway {
            id: "paper_ink",
            name: "Paper & Ink",
            mood: "Tactile dark print ink for bright & pastel wallpapers",
            palette: ColorPalette::from_pairs([
                ("primary", "#18181B"),
                ("secondary", "#3F3F46"),
                ("accent", "#C2410C"),
                ("surface", "#FAF6EFEA"),
                ("border", "#18181B38"),
                ("glow", "#EA580C"),
                ("muted", "#71717A"),
            ]),
        },
        Colorway {
            id: "cyber_cyan",
            name: "Cyber Cyan",
            mood: "Precision electric teal & night slate",
            palette: ColorPalette::from_pairs([
                ("primary", "#F0FDFA"),
                ("secondary", "#99F6E4"),
                ("accent", "#22D3EE"),
                ("surface", "#08121ED9"),
                ("border", "#22D3EE4C"),
                ("glow", "#06B6D4"),
                ("muted", "#8FA8BD"),
            ]),
        },
        Colorway {
            id: "catppuccin_mocha",
            name: "Catppuccin",
            mood: "Velvety pastel warmth on espresso",
            palette: ColorPalette::from_pairs([
                ("primary", "#CDD6F4"),
                ("secondary", "#BAC2DE"),
                ("accent", "#FAB387"),
                ("surface", "#1E1E2EE0"),
                ("border", "#6C708666"),
                ("glow", "#F5C2E7"),
                ("muted", "#A6ADC8"),
            ]),
        },
        Colorway {
            id: "nord_frost",
            name: "Nord Frost",
            mood: "Calm arctic slate and glacier blue",
            palette: ColorPalette::from_pairs([
                ("primary", "#ECEFF4"),
                ("secondary", "#D8DEE9"),
                ("accent", "#88C0D0"),
                ("surface", "#2E3440DF"),
                ("border", "#88C0D048"),
                ("glow", "#81A1C1"),
                ("muted", "#A3B1C6"),
            ]),
        },
        Colorway {
            id: "warm_terracotta",
            name: "Terracotta",
            mood: "Sun-baked clay, linen, and espresso",
            palette: ColorPalette::from_pairs([
                ("primary", "#FBF5EE"),
                ("secondary", "#E6D3C1"),
                ("accent", "#E07A5F"),
                ("surface", "#241B17E0"),
                ("border", "#E07A5F52"),
                ("glow", "#F2CC8F"),
                ("muted", "#BCA390"),
            ]),
        },
        Colorway {
            id: "nothing_mono",
            name: "Nothing Mono",
            mood: "Industrial matte carbon with red pulse",
            palette: ColorPalette::from_pairs([
                ("primary", "#F4F4F5"),
                ("secondary", "#B4B4BC"),
                ("accent", "#EF4444"),
                ("surface", "#111113E6"),
                ("border", "#FFFFFF30"),
                ("glow", "#EF4444"),
                ("muted", "#94949E"),
            ]),
        },
        Colorway {
            id: "tokyo_vermilion",
            name: "Tokyo Red",
            mood: "Minimalist ink, rice paper, and cinnabar red",
            palette: ColorPalette::from_pairs([
                ("primary", "#F7F4EF"),
                ("secondary", "#D4CDC1"),
                ("accent", "#E04334"),
                ("surface", "#121316DC"),
                ("border", "#F7F4EF34"),
                ("glow", "#E04334"),
                ("muted", "#9C968C"),
            ]),
        },
        Colorway {
            id: "emerald_matrix",
            name: "Emerald",
            mood: "Crisp phosphor emerald for terminal & dark setups",
            palette: ColorPalette::from_pairs([
                ("primary", "#ECFDF5"),
                ("secondary", "#A7F3D0"),
                ("accent", "#34D399"),
                ("surface", "#071410DF"),
                ("border", "#34D39948"),
                ("glow", "#10B981"),
                ("muted", "#7BB8A0"),
            ]),
        },
        Colorway {
            id: "sakura_mist",
            name: "Sakura Mist",
            mood: "Soft cherry blossom pink and pearl white",
            palette: ColorPalette::from_pairs([
                ("primary", "#FFF5F7"),
                ("secondary", "#FBCFE8"),
                ("accent", "#F472B6"),
                ("surface", "#1F121AE0"),
                ("border", "#F472B648"),
                ("glow", "#EC4899"),
                ("muted", "#C49CB0"),
            ]),
        },
        Colorway {
            id: "sunset_amber",
            name: "Sunset Amber",
            mood: "Golden-hour amber glow and warm ivory",
            palette: ColorPalette::from_pairs([
                ("primary", "#FFFBEB"),
                ("secondary", "#FDE68A"),
                ("accent", "#F59E0B"),
                ("surface", "#1C140DE0"),
                ("border", "#F59E0B4A"),
                ("glow", "#F59E0B"),
                ("muted", "#BCA887"),
            ]),
        },
        Colorway {
            id: "electric_violet",
            name: "Violet Mist",
            mood: "Midnight indigo with vivid lavender highlights",
            palette: ColorPalette::from_pairs([
                ("primary", "#F5F3FF"),
                ("secondary", "#DDD6FE"),
                ("accent", "#A78BFA"),
                ("surface", "#141024E0"),
                ("border", "#A78BFA4C"),
                ("glow", "#8B5CF6"),
                ("muted", "#A59BC2"),
            ]),
        },
        Colorway {
            id: "ocean_cobalt",
            name: "Ocean Sky",
            mood: "Deep marine slate and clear sky blue",
            palette: ColorPalette::from_pairs([
                ("primary", "#F0F9FF"),
                ("secondary", "#BAE6FD"),
                ("accent", "#38BDF8"),
                ("surface", "#0B1626E0"),
                ("border", "#38BDF848"),
                ("glow", "#0EA5E9"),
                ("muted", "#8FAEC4"),
            ]),
        },
        Colorway {
            id: "matcha_sage",
            name: "Matcha Sage",
            mood: "Serene botanical sage green and oat cream",
            palette: ColorPalette::from_pairs([
                ("primary", "#F4F7F2"),
                ("secondary", "#D4E0CE"),
                ("accent", "#84CC8A"),
                ("surface", "#141C16E0"),
                ("border", "#84CC8A46"),
                ("glow", "#65A36B"),
                ("muted", "#98A995"),
            ]),
        },
        Colorway {
            id: "neon_magenta",
            name: "Neon Pink",
            mood: "High-contrast snow white and electric magenta",
            palette: ColorPalette::from_pairs([
                ("primary", "#FDF4FF"),
                ("secondary", "#F5D0FE"),
                ("accent", "#EC008C"),
                ("surface", "#1A0D1CE0"),
                ("border", "#EC008C52"),
                ("glow", "#EC008C"),
                ("muted", "#B992B8"),
            ]),
        },
        Colorway {
            id: "gruvbox_warm",
            name: "Gruvbox",
            mood: "Cozy retro cream, espresso, and warm gold",
            palette: ColorPalette::from_pairs([
                ("primary", "#FBF1C7"),
                ("secondary", "#EBDBB2"),
                ("accent", "#FABD2F"),
                ("surface", "#282828E6"),
                ("border", "#D7992150"),
                ("glow", "#FE8019"),
                ("muted", "#BDAE93"),
            ]),
        },
        Colorway {
            id: "rose_pine",
            name: "Rosé Pine",
            mood: "Muted midnight pine, soft iris, and rose blush",
            palette: ColorPalette::from_pairs([
                ("primary", "#E0DEF4"),
                ("secondary", "#C4A7E7"),
                ("accent", "#EBBCBA"),
                ("surface", "#191724E4"),
                ("border", "#EBBCBA42"),
                ("glow", "#EB6F92"),
                ("muted", "#908CAA"),
            ]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hex_formats() {
        assert_eq!(Rgba::parse_hex("#FFF").ok(), Some(Rgba::WHITE));
        assert_eq!(Rgba::parse_hex("#1234").ok(), Some(Rgba::new(0x11, 0x22, 0x33, 0x44)));
        assert_eq!(Rgba::parse_hex("#22D3EE").ok(), Some(Rgba::rgb(0x22, 0xD3, 0xEE)));
        assert_eq!(
            Rgba::parse_hex("0B1120CC").ok(),
            Some(Rgba::new(0x0B, 0x11, 0x20, 0xCC))
        );
    }

    #[test]
    fn rejects_malformed_hex() {
        assert!(Rgba::parse_hex("#12345").is_err());
        assert!(Rgba::parse_hex("#GGGGGG").is_err());
        assert!(Rgba::parse_hex("").is_err());
    }

    #[test]
    fn resolves_palette_tokens_and_literals() {
        let palette = ColorPalette::default();
        assert_eq!(palette.resolve("@accent").ok(), Some(Rgba::rgb(0xE2, 0xB1, 0x5B)));
        assert_eq!(palette.resolve("#112233").ok(), Some(Rgba::rgb(0x11, 0x22, 0x33)));
        assert!(palette.resolve("@missing").is_err());
    }

    #[test]
    fn all_builtin_colorways_resolve_cleanly() {
        let colorways = builtin_colorways();
        assert_eq!(colorways.len(), 18);

        let rel_lum = |c: Rgba| -> f32 {
            let lin = |ch: u8| {
                let s = f32::from(ch) / 255.0;
                if s <= 0.03928 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
        };

        let mut seen_ids = std::collections::BTreeSet::new();
        for cw in colorways {
            assert!(seen_ids.insert(cw.id), "duplicate colorway id {}", cw.id);
            for key in ["primary", "secondary", "accent", "surface", "border", "glow", "muted"] {
                let token = format!("@{key}");
                assert!(
                    cw.palette.resolve(&token).is_ok(),
                    "colorway {} missing valid token {}",
                    cw.id,
                    key
                );
            }
            let pri = cw.palette.resolve("@primary").unwrap_or(Rgba::WHITE);
            let sur = cw.palette.resolve("@surface").unwrap_or(Rgba::BLACK);
            let l1 = rel_lum(pri);
            let l2 = rel_lum(sur);
            let contrast = (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05);
            assert!(
                contrast >= 7.0,
                "colorway {} has weak primary/surface contrast ({contrast:.2})",
                cw.id
            );
        }
    }

    #[test]
    fn hsl_to_rgb_produces_exact_primary_colors_and_wraps() {
        assert_eq!(Rgba::from_hsl(0.0, 1.0, 0.5), Rgba::rgb(255, 0, 0));
        assert_eq!(Rgba::from_hsl(120.0, 1.0, 0.5), Rgba::rgb(0, 255, 0));
        assert_eq!(Rgba::from_hsl(240.0, 1.0, 0.5), Rgba::rgb(0, 0, 255));
        assert_eq!(Rgba::from_hsl(360.0, 1.0, 0.5), Rgba::rgb(255, 0, 0));
        assert_eq!(Rgba::from_hsl(-120.0, 1.0, 0.5), Rgba::rgb(0, 0, 255));
        assert_eq!(Rgba::from_hsl(60.0, 1.0, 0.5), Rgba::rgb(255, 255, 0));
        assert_eq!(Rgba::from_hsl(0.0, 0.0, 0.5), Rgba::rgb(128, 128, 128));

        // Verify elapsed_secs * speed * 360 + offset wraps smoothly across spectrum.
        assert_eq!(Rgba::hue_cycle(0.0, 0.2, 0.0, 1.0, 0.5), Rgba::rgb(255, 0, 0));
        assert_eq!(
            Rgba::hue_cycle(5.0 / 3.0, 0.2, 0.0, 1.0, 0.5),
            Rgba::rgb(0, 255, 0)
        );
        assert_eq!(
            Rgba::hue_cycle(0.0, 0.2, 240.0, 1.0, 0.5),
            Rgba::rgb(0, 0, 255)
        );

        // Smooth custom palette cycling must hit exact stops and wrap seamlessly.
        let stops = [
            Rgba::rgb(255, 0, 0),
            Rgba::rgb(0, 255, 0),
            Rgba::rgb(0, 0, 255),
        ];
        assert_eq!(Rgba::cycle_palette(0.0, &stops), Rgba::rgb(255, 0, 0));
        assert_eq!(Rgba::cycle_palette(1.0 / 3.0, &stops), Rgba::rgb(0, 255, 0));
        assert_eq!(Rgba::cycle_palette(2.0 / 3.0, &stops), Rgba::rgb(0, 0, 255));
        assert_eq!(Rgba::cycle_palette(1.0, &stops), Rgba::rgb(255, 0, 0));
    }
}
