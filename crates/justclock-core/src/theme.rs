use serde::{Deserialize, Serialize};

use crate::color::ColorPalette;
use crate::error::CoreError;

/// Granular visibility flags controlling which time and date parts are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayElements {
    #[serde(default = "default_true")]
    pub show_hours: bool,
    #[serde(default = "default_true")]
    pub show_minutes: bool,
    #[serde(default)]
    pub show_seconds: bool,
    #[serde(default = "default_true")]
    pub show_day: bool,
    #[serde(default = "default_true")]
    pub show_date: bool,
}

impl Default for DisplayElements {
    fn default() -> Self {
        Self {
            show_hours: true,
            show_minutes: true,
            show_seconds: false,
            show_day: true,
            show_date: true,
        }
    }
}

impl DisplayElements {
    #[must_use]
    pub const fn with_seconds() -> Self {
        Self {
            show_hours: true,
            show_minutes: true,
            show_seconds: true,
            show_day: true,
            show_date: true,
        }
    }
}

/// High-level text fill mode for the UI editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFillMode {
    Solid,
    Gradient,
    HueCycle,
    Outline,
}

/// Complete declarative clock theme saved as `.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub meta: ThemeMeta,
    pub canvas: CanvasConfig,
    #[serde(default)]
    pub palette: ColorPalette,
    #[serde(default)]
    pub display: DisplayElements,
    #[serde(default)]
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeMeta {
    pub id: String,
    pub name: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_version")]
    pub version: u32,
}

fn default_author() -> String {
    "JustClock".to_owned()
}

const fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasConfig {
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_padding")]
    pub padding: u32,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub flip_y: bool,
}

const fn default_padding() -> u32 {
    16
}

impl Default for CanvasConfig {
    fn default() -> Self {
        Self {
            width: 520,
            height: 240,
            padding: 16,
            flip_x: false,
            flip_y: false,
        }
    }
}

/// Independent composable layer inside a clock theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Layer {
    Text(Box<TextLayer>),
    FlipCard(Box<FlipCardLayer>),
    Analog(Box<AnalogLayer>),
    DotMatrix(Box<DotMatrixLayer>),
    Progress(Box<ProgressLayer>),
    Shape(Box<ShapeLayer>),
    CalendarStrip(Box<CalendarStripLayer>),
    Barcode(Box<BarcodeLayer>),
}

impl Layer {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Text(l) => &l.id,
            Self::FlipCard(l) => &l.id,
            Self::Analog(l) => &l.id,
            Self::DotMatrix(l) => &l.id,
            Self::Progress(l) => &l.id,
            Self::Shape(l) => &l.id,
            Self::CalendarStrip(l) => &l.id,
            Self::Barcode(l) => &l.id,
        }
    }

    #[must_use]
    pub fn visible(&self) -> bool {
        match self {
            Self::Text(l) => l.visible,
            Self::FlipCard(l) => l.visible,
            Self::Analog(l) => l.visible,
            Self::DotMatrix(l) => l.visible,
            Self::Progress(l) => l.visible,
            Self::Shape(l) => l.visible,
            Self::CalendarStrip(l) => l.visible,
            Self::Barcode(l) => l.visible,
        }
    }

    pub fn set_visible(&mut self, value: bool) {
        match self {
            Self::Text(l) => l.visible = value,
            Self::FlipCard(l) => l.visible = value,
            Self::Analog(l) => l.visible = value,
            Self::DotMatrix(l) => l.visible = value,
            Self::Progress(l) => l.visible = value,
            Self::Shape(l) => l.visible = value,
            Self::CalendarStrip(l) => l.visible = value,
            Self::Barcode(l) => l.visible = value,
        }
    }

    #[must_use]
    pub const fn kind_label(&self) -> &'static str {
        match self {
            Self::Text(_) => "Text",
            Self::FlipCard(_) => "Flip Card",
            Self::Analog(_) => "Analog Dial",
            Self::DotMatrix(_) => "Dot Matrix",
            Self::Progress(_) => "Progress",
            Self::Shape(_) => "Shape / Frame",
            Self::CalendarStrip(_) => "Calendar Strip",
            Self::Barcode(_) => "Barcode",
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_one() -> f32 {
    1.0
}

const fn default_weight() -> u16 {
    600
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FillStyle {
    Solid {
        color: String,
    },
    LinearGradient {
        start_color: String,
        end_color: String,
        #[serde(default)]
        angle_deg: f32,
    },
    RadialGradient {
        inner_color: String,
        outer_color: String,
    },
    Hollow,
    HueCycle {
        #[serde(default = "default_hue_speed")]
        speed: f32,
        #[serde(default)]
        offset: f32,
        #[serde(default = "default_one")]
        saturation: f32,
        #[serde(default = "default_hue_lightness")]
        lightness: f32,
        #[serde(default)]
        per_char: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        colors: Vec<String>,
        #[serde(default)]
        wave: bool,
        #[serde(default = "default_hue_spread")]
        spread: f32,
        #[serde(default)]
        reverse: bool,
    },
}

const fn default_hue_speed() -> f32 {
    0.2
}

const fn default_hue_lightness() -> f32 {
    0.6
}

const fn default_hue_spread() -> f32 {
    25.0
}

/// Configuration snapshot for editing `FillStyle::HueCycle` in the UI.
#[derive(Debug, Clone, PartialEq)]
pub struct HueCycleConfig {
    pub speed: f32,
    pub saturation: f32,
    pub lightness: f32,
    pub per_char: bool,
    pub wave: bool,
    pub spread: f32,
    pub reverse: bool,
    pub colors: Vec<String>,
    pub all_texts: bool,
}

impl Default for HueCycleConfig {
    fn default() -> Self {
        Self {
            speed: 0.2,
            saturation: 1.0,
            lightness: 0.6,
            per_char: false,
            wave: true,
            spread: 120.0,
            reverse: false,
            colors: Vec::new(),
            all_texts: true,
        }
    }
}

impl FillStyle {
    /// Evaluates a `HueCycle` color at `elapsed_secs` plus `extra_offset_deg`,
    /// smoothly blending custom `colors` when 2+ stops are provided or full HSL spectrum otherwise.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn sample_hue_cycle(
        elapsed_secs: f32,
        speed: f32,
        offset_deg: f32,
        extra_offset_deg: f32,
        saturation: f32,
        lightness: f32,
        reverse: bool,
        colors: &[String],
        palette: &ColorPalette,
    ) -> crate::color::Rgba {
        let dir = if reverse { -1.0 } else { 1.0 };
        let phase_deg =
            (elapsed_secs * speed * 360.0 * dir + offset_deg + extra_offset_deg).rem_euclid(360.0);
        if colors.len() >= 2 {
            let resolved: Vec<crate::color::Rgba> = colors
                .iter()
                .map(|c| palette.resolve(c).unwrap_or(crate::color::Rgba::WHITE))
                .collect();
            crate::color::Rgba::cycle_palette(phase_deg / 360.0, &resolved)
        } else {
            crate::color::Rgba::from_hsl(phase_deg, saturation, lightness)
        }
    }
}

impl Default for FillStyle {
    fn default() -> Self {
        Self::Solid {
            color: "@primary".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub width: f32,
    pub color: String,
    #[serde(default)]
    pub double_echo_offset: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VisualEffect {
    SoftShadow {
        dx: f32,
        dy: f32,
        blur: f32,
        color: String,
    },
    NeonGlow {
        radius: f32,
        color: String,
        #[serde(default = "default_one")]
        intensity: f32,
    },
    HardOffset3d {
        dx: f32,
        dy: f32,
        color: String,
        #[serde(default = "default_extrude_steps")]
        steps: u8,
    },
}

const fn default_extrude_steps() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub content: String,
    pub font: String,
    #[serde(default = "default_weight")]
    pub weight: u16,
    #[serde(default)]
    pub italic: bool,
    pub size: f32,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    /// Optional curved-text arc radius in logical pixels (`0.0` = straight, `> 0` = upward arch, `< 0` = downward bowl).
    #[serde(default)]
    pub arc_radius: f32,
    #[serde(default)]
    pub uppercase: bool,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub fill: FillStyle,
    #[serde(default)]
    pub stroke: Option<StrokeStyle>,
    #[serde(default)]
    pub effects: Vec<VisualEffect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlipCardLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub content: String,
    pub font: String,
    #[serde(default = "default_weight")]
    pub weight: u16,
    pub size: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_card_radius")]
    pub radius: f32,
    pub card_top_color: String,
    pub card_bottom_color: String,
    pub text_color: String,
    pub divider_color: String,
    #[serde(default = "default_one")]
    pub opacity: f32,
}

const fn default_card_radius() -> f32 {
    16.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialStyle {
    #[default]
    SwissBaton,
    MinimalDots,
    QuarterMarks,
    Clean,
    BoldRing,
    OrbitalHud,
    PrecisionDial,
    RomanSkeleton,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalogLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    #[serde(default)]
    pub dial_style: DialStyle,
    pub face_color: String,
    pub rim_color: String,
    pub tick_color: String,
    pub hour_hand_color: String,
    pub minute_hand_color: String,
    pub second_hand_color: String,
    #[serde(default = "default_true")]
    pub show_seconds: bool,
    #[serde(default = "default_one")]
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsciiArtStyle {
    #[default]
    None,
    /// Classic FIGlet Standard ASCII art (`_`, `/`, `\`, `|`, `-`, `(` `)`).
    Figlet,
    /// Classic FIGlet Slant italic ASCII art.
    Slant,
    /// Retro terminal Unicode block-shadow ASCII art (`██╗`, `╚═╝`, `║`).
    AnsiShadow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DotMatrixLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub content: String,
    pub x: f32,
    pub y: f32,
    pub dot_radius: f32,
    pub dot_spacing: f32,
    pub active_color: String,
    pub inactive_color: String,
    #[serde(default)]
    pub glow_color: Option<String>,
    /// When `true`, renders each active 5x5 matrix cell as the digit's own glyph character (ASCII art clock).
    #[serde(default)]
    pub glyph_mode: bool,
    /// Optional multi-line ASCII art banner mode (FIGlet Standard, Slant, or ANSI Shadow).
    #[serde(default)]
    pub ascii_style: AsciiArtStyle,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default = "default_one")]
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressKind {
    #[default]
    Bar,
    Arc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressMetric {
    #[default]
    Seconds,
    Minutes,
    Day,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub kind: ProgressKind,
    pub metric: ProgressMetric,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_stroke_w")]
    pub thickness: f32,
    pub track_color: String,
    pub fill_color: String,
    #[serde(default = "default_one")]
    pub opacity: f32,
}

const fn default_stroke_w() -> f32 {
    4.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    #[default]
    RoundedRect,
    GlassCard,
    HudCorners,
    DividerLine,
    Circle,
    SemiCircle,
    OpenArc,
    PillBadge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub fill_color: Option<String>,
    #[serde(default)]
    pub stroke_color: Option<String>,
    #[serde(default)]
    pub stroke_width: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub effects: Vec<VisualEffect>,
}

/// Vertical full-month calendar column (`1 Fri` .. `31 Sun`) with enlarged active-day highlight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalendarStripLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub font: String,
    #[serde(default = "default_calendar_weight")]
    pub weight: u16,
    #[serde(default = "default_active_calendar_weight")]
    pub active_weight: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub item_size: f32,
    pub active_size: f32,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default = "default_secondary_color")]
    pub item_color: String,
    #[serde(default = "default_primary_color")]
    pub active_color: String,
    #[serde(default = "default_calendar_item_opacity")]
    pub item_opacity: f32,
    #[serde(default = "default_one")]
    pub active_opacity: f32,
    #[serde(default = "default_true")]
    pub show_weekday: bool,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub effects: Vec<VisualEffect>,
}

const fn default_calendar_weight() -> u16 {
    400
}

const fn default_active_calendar_weight() -> u16 {
    500
}

const fn default_calendar_item_opacity() -> f32 {
    0.84
}

fn default_primary_color() -> String {
    "@primary".to_owned()
}

fn default_secondary_color() -> String {
    "@secondary".to_owned()
}

/// Dynamic geometric barcode layer whose vertical bars encode the formatted time string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarcodeLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    pub content: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_primary_color")]
    pub bar_color: String,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub effects: Vec<VisualEffect>,
}

impl Theme {
    pub fn from_toml(src: &str) -> Result<Self, CoreError> {
        let theme: Self = toml::from_str(src)?;
        theme.validate()?;
        Ok(theme)
    }

    pub fn to_toml(&self) -> Result<String, CoreError> {
        Ok(toml::to_string_pretty(self)?)
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        if self.meta.id.trim().is_empty() {
            return Err(CoreError::ThemeValidation("meta.id must not be empty".into()));
        }
        if self.canvas.width == 0 || self.canvas.height == 0 {
            return Err(CoreError::ThemeValidation(
                "canvas dimensions must be greater than zero".into(),
            ));
        }
        if self.canvas.width > 4096 || self.canvas.height > 4096 {
            return Err(CoreError::ThemeValidation(
                "canvas dimensions must not exceed 4096px".into(),
            ));
        }
        Ok(())
    }

    /// Returns `true` when seconds are enabled and the clock must wake every second.
    #[must_use]
    pub fn needs_seconds_tick(&self) -> bool {
        self.display.show_seconds
    }

    /// Returns `true` when any visible layer uses a continuous animated fill (e.g. `hue_cycle`),
    /// signaling the host loop to redraw smoothly (~30fps) instead of sleeping until next second/minute.
    #[must_use]
    pub fn has_animated_fill(&self) -> bool {
        self.layers.iter().any(|layer| {
            matches!(
                layer,
                Layer::Text(t) if t.visible && matches!(t.fill, FillStyle::HueCycle { .. })
            )
        })
    }

    /// Returns `true` when this theme already has a dedicated seconds element (analog hand,
    /// seconds progress ring/bar, or text layer containing `{second}`).
    #[must_use]
    pub fn has_dedicated_seconds_layer(&self) -> bool {
        self.layers.iter().any(|layer| match layer {
            Layer::Text(t) => {
                t.content.contains("{second}")
                    && !contains_hour_token(&t.content)
                    && !t.content.contains("{minute}")
            }
            Layer::FlipCard(f) => f.content.contains("{second}"),
            Layer::DotMatrix(d) => {
                d.content.contains("{second}")
                    && !contains_hour_token(&d.content)
                    && !d.content.contains("{minute}")
            }
            Layer::Barcode(b) => {
                b.content.contains("{second}")
                    && !contains_hour_token(&b.content)
                    && !b.content.contains("{minute}")
            }
            Layer::Analog(_) => true,
            Layer::Progress(p) => p.metric == ProgressMetric::Seconds,
            Layer::Shape(_) | Layer::CalendarStrip(_) => false,
        })
    }

    /// Returns `true` when this theme has a combined `{hour}` + `{minute}` layer.
    #[must_use]
    pub fn has_combined_hour_minute_layer(&self) -> bool {
        self.layers.iter().any(|layer| match layer {
            Layer::Text(t) => contains_hour_token(&t.content) && t.content.contains("{minute}"),
            Layer::DotMatrix(d) => contains_hour_token(&d.content) && d.content.contains("{minute}"),
            Layer::Barcode(b) => contains_hour_token(&b.content) && b.content.contains("{minute}"),
            _ => false,
        })
    }

    /// Returns the primary display font used by the active time layer in this theme.
    #[must_use]
    pub fn primary_font(&self) -> String {
        // Prefer primary time-display layers first so equal-size day/date layers (e.g. Ribbon Bars)
        // never shadow the font updated by `set_primary_font`.
        let mut best_primary_size = 0.0_f32;
        let mut best_primary_font: Option<String> = None;
        for layer in &self.layers {
            match layer {
                Layer::Text(t) if is_primary_time_text(t) && t.size > best_primary_size => {
                    best_primary_size = t.size;
                    best_primary_font = Some(t.font.clone());
                }
                Layer::FlipCard(f) if f.size > best_primary_size => {
                    best_primary_size = f.size;
                    best_primary_font = Some(f.font.clone());
                }
                Layer::CalendarStrip(c) if c.active_size > best_primary_size => {
                    best_primary_size = c.active_size;
                    best_primary_font = Some(c.font.clone());
                }
                Layer::DotMatrix(d)
                    if (d.glyph_mode || d.ascii_style != AsciiArtStyle::None)
                        && (d.dot_spacing * 1.5) > best_primary_size =>
                {
                    best_primary_size = d.dot_spacing * 1.5;
                    best_primary_font = Some(
                        d.font
                            .clone()
                            .unwrap_or_else(|| "JetBrains Mono".to_owned()),
                    );
                }
                _ => {}
            }
        }
        if let Some(font) = best_primary_font {
            return font;
        }

        let mut best_size = 0.0_f32;
        let mut best_font = String::from("Plus Jakarta Sans");
        for layer in &self.layers {
            if let Layer::Text(t) = layer
                && t.size > best_size
            {
                best_size = t.size;
                best_font = t.font.clone();
            }
        }
        best_font
    }

    /// Applies `font_family` to the primary time-display layer(s) of this theme (including
    /// equal-sized peer bars like `Ribbon Bars`, while preserving smaller date/day subtitles).
    pub fn set_primary_font(&mut self, font_family: &str) {
        let has_calendar_strip = self
            .layers
            .iter()
            .any(|l| matches!(l, Layer::CalendarStrip(_)));
        let primary_text_size = self
            .layers
            .iter()
            .filter_map(|l| match l {
                Layer::Text(t) if is_primary_time_text(t) => Some(t.size),
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        let mut updated_any = false;
        for layer in &mut self.layers {
            match layer {
                Layer::Text(t)
                    if has_calendar_strip
                        || is_primary_time_text(t)
                        || (primary_text_size > 0.0
                            && (t.size - primary_text_size).abs() <= 1.0) =>
                {
                    t.font = font_family.to_owned();
                    updated_any = true;
                }
                Layer::FlipCard(f) => {
                    f.font = font_family.to_owned();
                    updated_any = true;
                }
                Layer::CalendarStrip(c) => {
                    c.font = font_family.to_owned();
                    updated_any = true;
                }
                Layer::DotMatrix(d) if d.glyph_mode || d.ascii_style != AsciiArtStyle::None => {
                    d.font = Some(font_family.to_owned());
                    updated_any = true;
                }
                _ => {}
            }
        }
        if !updated_any {
            for layer in &mut self.layers {
                if let Layer::Text(t) = layer {
                    t.font = font_family.to_owned();
                }
            }
        }
    }

    /// Updates a palette color token and immediately keeps any literal-hex primary fills in sync
    /// so color pickers always produce an instant visible change on every preset.
    pub fn set_palette_color(&mut self, token: &str, hex: String) {
        self.palette.set_hex(token, hex.clone());
        if token == "accent" {
            self.palette.set_hex("glow", hex.clone());
        } else if token == "secondary" {
            // Preserve low-alpha glass fade tokens (e.g. Editorial Glass) while tinting RGB.
            let prev_muted_a = self.palette.resolve("@muted").map_or(255, |c| c.a);
            if prev_muted_a < 100
                && let Ok(mut parsed) = crate::color::Rgba::parse_hex(&hex)
            {
                parsed.a = prev_muted_a;
                self.palette.set_hex("muted", parsed.to_hex());
            } else {
                self.palette.set_hex("muted", hex.clone());
            }
        }

        // Sync any literal-hex fills on primary text layers (e.g. custom gradients or imported skins).
        for layer in &mut self.layers {
            if let Layer::Text(t) = layer
                && is_primary_time_text(t)
            {
                match &mut t.fill {
                    FillStyle::Solid { color } if token == "primary" && !color.starts_with('@') => {
                        *color = "@primary".into();
                    }
                    FillStyle::LinearGradient {
                        start_color,
                        end_color,
                        ..
                    } => {
                        if token == "primary" && !start_color.starts_with('@') {
                            *start_color = hex.clone();
                        }
                        if token == "accent" && !end_color.starts_with('@') {
                            *end_color = hex.clone();
                        }
                    }
                    _ => {}
                }
                if token == "primary"
                    && let Some(st) = &mut t.stroke
                    && matches!(t.fill, FillStyle::Hollow)
                    && !st.color.starts_with('@')
                {
                    st.color = "@primary".into();
                }
            }
        }
    }

    /// Applies a full curated palette and re-binds literal-hex primary text fills so switching
    /// palettes always updates every preset immediately, even after custom gradient edits.
    pub fn apply_palette(&mut self, mut palette: ColorPalette) {
        if self.meta.id == "editorial_glass"
            && let Ok(mut primary) = palette.resolve("@primary")
        {
            primary.a = 0x28;
            palette.set_hex("muted", primary.to_hex());
        }
        self.palette = palette;

        for layer in &mut self.layers {
            if let Layer::Text(t) = layer
                && is_primary_time_text(t)
            {
                match &mut t.fill {
                    FillStyle::Solid { color } if !color.starts_with('@') => {
                        *color = "@primary".into();
                    }
                    FillStyle::LinearGradient {
                        start_color,
                        end_color,
                        ..
                    } => {
                        if !start_color.starts_with('@') {
                            *start_color = "@primary".into();
                        }
                        if !end_color.starts_with('@') {
                            *end_color = if self.meta.id == "editorial_glass" {
                                "@muted".into()
                            } else {
                                "@accent".into()
                            };
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Returns `true` when time tokens use 24-hour format.
    #[must_use]
    pub fn is_24h(&self) -> bool {
        !self.layers.iter().any(|l| match l {
            Layer::Text(t) => {
                t.content.contains("{hour_12}") || t.content.contains("{hour_12_short}")
            }
            Layer::FlipCard(f) => {
                f.content.contains("{hour_12}") || f.content.contains("{hour_12_short}")
            }
            Layer::DotMatrix(d) => {
                d.content.contains("{hour_12}") || d.content.contains("{hour_12_short}")
            }
            Layer::Barcode(b) => {
                b.content.contains("{hour_12}") || b.content.contains("{hour_12_short}")
            }
            _ => false,
        })
    }

    /// Switches all hour tokens between 24-hour (`{hour_24}`) and 12-hour (`{hour_12}`).
    pub fn set_24h(&mut self, use_24h: bool) {
        let (from, to, from_s, to_s) = if use_24h {
            ("{hour_12}", "{hour_24}", "{hour_12_short}", "{hour_24_short}")
        } else {
            ("{hour_24}", "{hour_12}", "{hour_24_short}", "{hour_12_short}")
        };
        for layer in &mut self.layers {
            match layer {
                Layer::Text(t) => t.content = t.content.replace(from, to).replace(from_s, to_s),
                Layer::FlipCard(f) => f.content = f.content.replace(from, to).replace(from_s, to_s),
                Layer::DotMatrix(d) => d.content = d.content.replace(from, to).replace(from_s, to_s),
                Layer::Barcode(b) => b.content = b.content.replace(from, to).replace(from_s, to_s),
                _ => {}
            }
        }
    }

    /// Returns `true` if date is currently enabled.
    #[must_use]
    pub const fn shows_date(&self) -> bool {
        self.display.show_date
    }

    /// Shows or hides date cleanly via `display.show_date`.
    pub fn set_show_date(&mut self, show: bool) {
        self.display.show_date = show;
    }

    /// Toggles seconds visibility cleanly via `display.show_seconds`.
    pub fn set_show_seconds(&mut self, show: bool) {
        self.display.show_seconds = show;
    }

    fn primary_text_layer(&self) -> Option<&TextLayer> {
        self.layers
            .iter()
            .filter_map(|l| match l {
                Layer::Text(t) if is_primary_time_text(t) => Some(t.as_ref()),
                _ => None,
            })
            .next()
            .or_else(|| {
                self.layers.iter().find_map(|l| match l {
                    Layer::Text(t) => Some(t.as_ref()),
                    _ => None,
                })
            })
    }

    fn for_each_primary_text_mut(&mut self, mut f: impl FnMut(&mut TextLayer)) {
        let mut touched = false;
        for layer in &mut self.layers {
            if let Layer::Text(t) = layer
                && is_primary_time_text(t)
            {
                f(t);
                touched = true;
            }
        }
        if !touched {
            for layer in &mut self.layers {
                if let Layer::Text(t) = layer {
                    f(t);
                    break;
                }
            }
        }
    }

    #[must_use]
    pub fn primary_text_is_bold(&self) -> bool {
        self.primary_text_layer().is_some_and(|t| t.weight >= 650)
    }

    pub fn set_primary_text_bold(&mut self, bold: bool) {
        self.for_each_primary_text_mut(|t| {
            t.weight = if bold {
                700
            } else if t.font.eq_ignore_ascii_case("Outfit") {
                300
            } else {
                400
            };
        });
        for layer in &mut self.layers {
            match layer {
                Layer::FlipCard(fc) => {
                    fc.weight = if bold { 700 } else { 400 };
                }
                Layer::CalendarStrip(c) => {
                    c.weight = if bold { 600 } else { 400 };
                    c.active_weight = if bold { 700 } else { 500 };
                }
                _ => {}
            }
        }
    }

    #[must_use]
    pub fn primary_text_is_italic(&self) -> bool {
        self.primary_text_layer().is_some_and(|t| t.italic)
    }

    pub fn set_primary_text_italic(&mut self, italic: bool) {
        self.for_each_primary_text_mut(|t| t.italic = italic);
    }

    #[must_use]
    pub fn primary_text_is_uppercase(&self) -> bool {
        self.layers.iter().any(|l| match l {
            Layer::Text(t) => t.uppercase,
            _ => false,
        })
    }

    pub fn set_primary_text_uppercase(&mut self, uppercase: bool) {
        for layer in &mut self.layers {
            if let Layer::Text(t) = layer {
                t.uppercase = uppercase;
            }
        }
    }

    #[must_use]
    pub fn primary_text_letter_spacing(&self) -> f32 {
        self.primary_text_layer()
            .map_or(0.0, |t| t.letter_spacing)
    }

    pub fn set_primary_text_letter_spacing(&mut self, spacing: f32) {
        let clamped = spacing.clamp(-6.0, 24.0);
        self.for_each_primary_text_mut(|t| t.letter_spacing = clamped);
    }

    #[must_use]
    pub fn primary_text_has_shadow(&self) -> bool {
        self.primary_text_layer().is_some_and(|t| {
            t.effects
                .iter()
                .any(|e| matches!(e, VisualEffect::SoftShadow { .. }))
        })
    }

    pub fn set_primary_text_shadow(&mut self, enabled: bool) {
        self.for_each_primary_text_mut(|t| {
            t.effects
                .retain(|e| !matches!(e, VisualEffect::SoftShadow { .. }));
            if enabled {
                t.effects.push(VisualEffect::SoftShadow {
                    dx: 0.0,
                    dy: 6.0,
                    blur: 16.0,
                    color: "#00000088".into(),
                });
            }
        });
        for layer in &mut self.layers {
            match layer {
                Layer::CalendarStrip(c) => {
                    c.effects
                        .retain(|e| !matches!(e, VisualEffect::SoftShadow { .. }));
                    if enabled {
                        c.effects.push(VisualEffect::SoftShadow {
                            dx: 0.0,
                            dy: 2.0,
                            blur: 8.0,
                            color: "#00000099".into(),
                        });
                    }
                }
                Layer::Barcode(b) => {
                    b.effects
                        .retain(|e| !matches!(e, VisualEffect::SoftShadow { .. }));
                    if enabled {
                        b.effects.push(VisualEffect::SoftShadow {
                            dx: 0.0,
                            dy: 4.0,
                            blur: 14.0,
                            color: "#00000066".into(),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    #[must_use]
    pub fn primary_text_fill_mode(&self) -> TextFillMode {
        match self.primary_text_layer().map(|t| &t.fill) {
            Some(FillStyle::LinearGradient { .. } | FillStyle::RadialGradient { .. }) => {
                TextFillMode::Gradient
            }
            Some(FillStyle::HueCycle { .. }) => TextFillMode::HueCycle,
            Some(FillStyle::Hollow) => TextFillMode::Outline,
            _ => TextFillMode::Solid,
        }
    }

    /// Returns the active `HueCycleConfig` for the UI editor.
    #[must_use]
    pub fn primary_text_hue_cycle_config(&self) -> HueCycleConfig {
        let total_texts = self
            .layers
            .iter()
            .filter(|l| matches!(l, Layer::Text(_)))
            .count();
        let hue_texts = self
            .layers
            .iter()
            .filter(|l| {
                matches!(
                    l,
                    Layer::Text(t) if matches!(t.fill, FillStyle::HueCycle { .. })
                )
            })
            .count();
        let all_texts = total_texts <= 1 || hue_texts >= total_texts;

        if let Some(t) = self.primary_text_layer()
            && let FillStyle::HueCycle {
                speed,
                saturation,
                lightness,
                per_char,
                colors,
                wave,
                spread,
                reverse,
                ..
            } = &t.fill
        {
            return HueCycleConfig {
                speed: *speed,
                saturation: *saturation,
                lightness: *lightness,
                per_char: *per_char,
                wave: *wave,
                spread: *spread,
                reverse: *reverse,
                colors: colors.clone(),
                all_texts,
            };
        }
        HueCycleConfig::default()
    }

    pub fn set_primary_text_hue_cycle_config(&mut self, cfg: &HueCycleConfig) {
        let speed = cfg.speed.clamp(0.02, 2.5);
        let saturation = cfg.saturation.clamp(0.0, 1.0);
        let lightness = cfg.lightness.clamp(0.15, 0.92);
        let spread = cfg.spread.clamp(5.0, 360.0);

        if cfg.all_texts {
            let text_count = self
                .layers
                .iter()
                .filter(|l| matches!(l, Layer::Text(_)))
                .count()
                .max(1);
            let step_deg = if text_count > 1 {
                (360.0 / text_count as f32).min(120.0)
            } else {
                0.0
            };
            let mut idx = 0_usize;
            for layer in &mut self.layers {
                if let Layer::Text(t) = layer {
                    let offset = match t.fill {
                        FillStyle::HueCycle { offset, .. } => offset,
                        _ => ((idx as f32) * step_deg).rem_euclid(360.0),
                    };
                    t.fill = FillStyle::HueCycle {
                        speed,
                        offset,
                        saturation,
                        lightness,
                        per_char: cfg.per_char,
                        colors: cfg.colors.clone(),
                        wave: cfg.wave,
                        spread,
                        reverse: cfg.reverse,
                    };
                    idx += 1;
                }
            }
        } else {
            let mut idx = 0_usize;
            for layer in &mut self.layers {
                if let Layer::Text(t) = layer {
                    if is_primary_time_text(t) {
                        let offset = match t.fill {
                            FillStyle::HueCycle { offset, .. } => offset,
                            _ => ((idx as f32) * 120.0).rem_euclid(360.0),
                        };
                        t.fill = FillStyle::HueCycle {
                            speed,
                            offset,
                            saturation,
                            lightness,
                            per_char: cfg.per_char,
                            colors: cfg.colors.clone(),
                            wave: cfg.wave,
                            spread,
                            reverse: cfg.reverse,
                        };
                        idx += 1;
                    } else if matches!(t.fill, FillStyle::HueCycle { .. }) {
                        t.fill = FillStyle::Solid {
                            color: "@secondary".into(),
                        };
                    }
                }
            }
        }
    }

    fn clear_non_primary_hue_cycle(&mut self) {
        for layer in &mut self.layers {
            if let Layer::Text(t) = layer
                && !is_primary_time_text(t)
                && matches!(t.fill, FillStyle::HueCycle { .. })
            {
                t.fill = FillStyle::Solid {
                    color: "@primary".into(),
                };
            }
        }
    }

    /// Returns `(start_hex, end_hex, angle_deg)` for the primary text gradient.
    #[must_use]
    pub fn primary_text_gradient(&self) -> (String, String, f32) {
        if let Some(t) = self.primary_text_layer()
            && let FillStyle::LinearGradient {
                start_color,
                end_color,
                angle_deg,
            } = &t.fill
        {
            let s = self
                .palette
                .resolve(start_color)
                .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
            let e = self
                .palette
                .resolve(end_color)
                .map_or_else(|_| "#38BDF8".to_owned(), crate::color::Rgba::to_hex);
            return (s, e, *angle_deg);
        }
        let s = self
            .palette
            .resolve("@primary")
            .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
        let e = self
            .palette
            .resolve("@accent")
            .map_or_else(|_| "#38BDF8".to_owned(), crate::color::Rgba::to_hex);
        (s, e, 135.0)
    }

    pub fn set_primary_text_solid(&mut self) {
        self.clear_non_primary_hue_cycle();
        self.for_each_primary_text_mut(|t| {
            t.fill = FillStyle::Solid {
                color: "@primary".into(),
            };
        });
    }

    pub fn set_primary_text_gradient(
        &mut self,
        start_color: String,
        end_color: String,
        angle_deg: f32,
    ) {
        self.clear_non_primary_hue_cycle();
        let angle = angle_deg.rem_euclid(360.0);
        self.for_each_primary_text_mut(|t| {
            t.fill = FillStyle::LinearGradient {
                start_color: start_color.clone(),
                end_color: end_color.clone(),
                angle_deg: angle,
            };
        });
    }

    pub fn set_primary_text_outline(&mut self) {
        self.clear_non_primary_hue_cycle();
        self.for_each_primary_text_mut(|t| {
            t.fill = FillStyle::Hollow;
            if t.stroke.as_ref().is_none_or(|s| s.width <= 0.1) {
                t.stroke = Some(StrokeStyle {
                    width: 2.2,
                    color: "@primary".into(),
                    double_echo_offset: 0.0,
                });
            }
        });
    }

    /// Returns `(color_hex, width_px, double_echo_offset)` for Outline mode controls.
    #[must_use]
    pub fn primary_text_outline_style(&self) -> (String, f32, f32) {
        if let Some(t) = self.primary_text_layer()
            && let Some(st) = &t.stroke
        {
            let hex = self
                .palette
                .resolve(&st.color)
                .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
            return (
                hex,
                st.width.clamp(0.5, 8.0),
                st.double_echo_offset.clamp(0.0, 8.0),
            );
        }
        let hex = self
            .palette
            .resolve("@primary")
            .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
        (hex, 2.2, 0.0)
    }

    pub fn set_primary_text_outline_style(
        &mut self,
        color_hex: String,
        width: f32,
        double_echo_offset: f32,
    ) {
        let w = width.clamp(0.5, 8.0);
        let echo = double_echo_offset.clamp(0.0, 8.0);
        self.clear_non_primary_hue_cycle();
        self.for_each_primary_text_mut(|t| {
            t.fill = FillStyle::Hollow;
            t.stroke = Some(StrokeStyle {
                width: w,
                color: color_hex.clone(),
                double_echo_offset: echo,
            });
        });
    }

    /// Returns `(enabled, color_hex, width_px)` for the primary text stroke.
    #[must_use]
    pub fn primary_text_stroke(&self) -> (bool, String, f32) {
        if let Some(t) = self.primary_text_layer()
            && let Some(st) = &t.stroke
            && st.width > 0.05
        {
            let hex = self
                .palette
                .resolve(&st.color)
                .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
            return (true, hex, st.width);
        }
        let hex = self
            .palette
            .resolve("@primary")
            .map_or_else(|_| "#FFFFFF".to_owned(), crate::color::Rgba::to_hex);
        (false, hex, 2.0)
    }

    pub fn set_primary_text_stroke(&mut self, enabled: bool, color_hex: String, width: f32) {
        let w = width.clamp(0.5, 8.0);
        self.for_each_primary_text_mut(|t| {
            if enabled {
                t.stroke = Some(StrokeStyle {
                    width: w,
                    color: color_hex.clone(),
                    double_echo_offset: 0.0,
                });
            } else {
                t.stroke = None;
                // Avoid invisible text if Outline (Hollow) mode was active without stroke.
                if matches!(t.fill, FillStyle::Hollow) {
                    t.fill = FillStyle::Solid {
                        color: "@primary".into(),
                    };
                }
            }
        });
    }

    /// Returns `(enabled, color_hex, intensity)` for the primary ambient/neon glow effect.
    #[must_use]
    pub fn primary_text_glow(&self) -> (bool, String, f32) {
        let fallback_hex = self
            .palette
            .resolve("@glow")
            .or_else(|_| self.palette.resolve("@accent"))
            .map_or_else(|_| "#38BDF8".to_owned(), crate::color::Rgba::to_hex);

        if let Some(t) = self.primary_text_layer()
            && let Some(VisualEffect::NeonGlow {
                color, intensity, ..
            }) = t
                .effects
                .iter()
                .find(|e| matches!(e, VisualEffect::NeonGlow { .. }))
        {
            let hex = self
                .palette
                .resolve(color)
                .map_or(fallback_hex, crate::color::Rgba::to_hex);
            return (true, hex, intensity.clamp(0.15, 1.5));
        }

        for layer in &self.layers {
            match layer {
                Layer::DotMatrix(d) => {
                    if let Some(c) = &d.glow_color {
                        let hex = self
                            .palette
                            .resolve(c)
                            .map_or(fallback_hex, crate::color::Rgba::to_hex);
                        return (true, hex, 0.75);
                    }
                }
                Layer::Barcode(b) => {
                    if let Some(VisualEffect::NeonGlow {
                        color, intensity, ..
                    }) = b
                        .effects
                        .iter()
                        .find(|e| matches!(e, VisualEffect::NeonGlow { .. }))
                    {
                        let hex = self
                            .palette
                            .resolve(color)
                            .map_or(fallback_hex, crate::color::Rgba::to_hex);
                        return (true, hex, intensity.clamp(0.15, 1.5));
                    }
                }
                Layer::CalendarStrip(c) => {
                    if let Some(VisualEffect::NeonGlow {
                        color, intensity, ..
                    }) = c
                        .effects
                        .iter()
                        .find(|e| matches!(e, VisualEffect::NeonGlow { .. }))
                    {
                        let hex = self
                            .palette
                            .resolve(color)
                            .map_or(fallback_hex, crate::color::Rgba::to_hex);
                        return (true, hex, intensity.clamp(0.15, 1.5));
                    }
                }
                _ => {}
            }
        }

        (false, fallback_hex, 0.75)
    }

    pub fn set_primary_text_glow(&mut self, enabled: bool, color_hex: String, intensity: f32) {
        let inten = intensity.clamp(0.15, 1.5);
        let radius = (7.0 + inten * 11.0).clamp(6.0, 22.0);
        if enabled {
            self.palette.set_hex("glow", color_hex);
        }
        self.for_each_primary_text_mut(|t| {
            t.effects
                .retain(|e| !matches!(e, VisualEffect::NeonGlow { .. }));
            if enabled {
                t.effects.push(VisualEffect::NeonGlow {
                    radius,
                    color: "@glow".into(),
                    intensity: inten,
                });
            }
        });
        for layer in &mut self.layers {
            match layer {
                Layer::DotMatrix(d) => {
                    d.glow_color = enabled.then(|| "@glow".into());
                }
                Layer::Barcode(b) => {
                    b.effects
                        .retain(|e| !matches!(e, VisualEffect::NeonGlow { .. }));
                    if enabled {
                        b.effects.push(VisualEffect::NeonGlow {
                            radius,
                            color: "@glow".into(),
                            intensity: inten,
                        });
                    }
                }
                Layer::CalendarStrip(c) => {
                    c.effects
                        .retain(|e| !matches!(e, VisualEffect::NeonGlow { .. }));
                    if enabled {
                        c.effects.push(VisualEffect::NeonGlow {
                            radius,
                            color: "@glow".into(),
                            intensity: inten,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn background_shape(&self) -> Option<&ShapeLayer> {
        self.layers.iter().find_map(|l| match l {
            Layer::Shape(s) if is_background_shape(s) => Some(s.as_ref()),
            _ => None,
        })
    }

    /// Returns `true` when this preset currently displays a configurable background card/panel.
    #[must_use]
    pub fn has_visible_background(&self) -> bool {
        self.background_shape().is_some_and(|s| s.visible)
    }

    /// Enables or disables the background card on ANY preset (creating a clean card if borderless).
    pub fn set_background_enabled(&mut self, enabled: bool) {
        let mut found = false;
        for layer in &mut self.layers {
            if let Layer::Shape(s) = layer
                && is_background_shape(s)
            {
                s.visible = enabled;
                found = true;
                break;
            }
        }
        if enabled && !found {
            // Ensure @surface is not fully transparent when turning background ON for borderless themes.
            let surf_alpha = self
                .palette
                .resolve("@surface")
                .map_or(0, |c| c.a);
            if surf_alpha < 20 {
                self.palette.set_hex("surface", "#16161ACC");
            }
            let w = (self.canvas.width as f32 - 16.0).max(40.0);
            let h = (self.canvas.height as f32 - 16.0).max(40.0);
            self.layers.insert(
                0,
                Layer::Shape(Box::new(ShapeLayer {
                    id: "custom_bg".into(),
                    visible: true,
                    kind: ShapeKind::RoundedRect,
                    x: 8.0,
                    y: 8.0,
                    w,
                    h,
                    radius: 16.0,
                    fill_color: Some("@surface".into()),
                    stroke_color: Some("@border".into()),
                    stroke_width: 1.0,
                    rotation_deg: 0.0,
                    opacity: 0.92,
                    effects: vec![VisualEffect::SoftShadow {
                        dx: 0.0,
                        dy: 8.0,
                        blur: 18.0,
                        color: "#00000068".into(),
                    }],
                })),
            );
        }
    }

    /// Returns `(fill_hex, opacity, corner_radius, has_border, border_hex)` for the background.
    #[must_use]
    pub fn background_style(&self) -> (String, f32, f32, bool, String) {
        let fallback_fill = self
            .palette
            .resolve("@surface")
            .ok()
            .filter(|c| c.a > 0)
            .map_or_else(|| "#16161ACC".to_owned(), crate::color::Rgba::to_hex);
        let fallback_border = self
            .palette
            .resolve("@border")
            .map_or_else(|_| "#FFFFFF28".to_owned(), crate::color::Rgba::to_hex);

        if let Some(s) = self.background_shape() {
            let fill = s
                .fill_color
                .as_deref()
                .and_then(|c| self.palette.resolve(c).ok())
                .map_or(fallback_fill, crate::color::Rgba::to_hex);
            let has_border = s.stroke_color.is_some() && s.stroke_width > 0.05;
            let border = s
                .stroke_color
                .as_deref()
                .and_then(|c| self.palette.resolve(c).ok())
                .map_or(fallback_border, crate::color::Rgba::to_hex);
            return (fill, s.opacity, s.radius, has_border, border);
        }
        (fallback_fill, 0.92, 16.0, true, fallback_border)
    }

    pub fn set_background_style(
        &mut self,
        fill_hex: String,
        opacity: f32,
        corner_radius: f32,
        has_border: bool,
        border_hex: String,
    ) {
        self.palette.set_hex("surface", fill_hex);
        self.palette.set_hex("border", border_hex);
        let op = opacity.clamp(0.0, 1.0);
        let rad = corner_radius.clamp(0.0, 64.0);
        for layer in &mut self.layers {
            if let Layer::Shape(s) = layer
                && is_background_shape(s)
            {
                s.fill_color = Some("@surface".into());
                s.opacity = op;
                s.radius = rad;
                if has_border {
                    s.stroke_color = Some("@border".into());
                    if s.stroke_width < 0.5 {
                        s.stroke_width = 1.0;
                    }
                } else {
                    s.stroke_color = None;
                    s.stroke_width = 0.0;
                }
                break;
            }
        }
    }
}

fn contains_hour_token(content: &str) -> bool {
    content.contains("{hour_24}")
        || content.contains("{hour_12}")
        || content.contains("{hour_24_short}")
        || content.contains("{hour_12_short}")
}

fn is_primary_time_text(t: &TextLayer) -> bool {
    contains_hour_token(&t.content) || t.content.contains("{minute}") || t.size >= 48.0
}

pub fn is_background_shape(s: &ShapeLayer) -> bool {
    if matches!(
        s.id.as_str(),
        "syne_pill"
            | "ca_dome"
            | "ca_inner_ring"
            | "rb_bar_day"
            | "rb_bar_date"
            | "rb_bar_time"
            | "fc_tile_tl"
            | "fc_tile_mid"
            | "fc_tile_br"
    ) || s.id.starts_with("dbl_")
        || matches!(s.kind, ShapeKind::SemiCircle | ShapeKind::OpenArc)
    {
        return false;
    }
    s.id == "custom_bg"
        || matches!(
            s.id.as_str(),
            "pill_bg"
                | "mono_card"
                | "capsule_bg"
                | "paper_card"
                | "dot_chassis"
                | "crt_bezel"
                | "tile_bg"
                | "dock_bg"
        )
        || (s.w >= 180.0 && s.h >= 64.0 && s.fill_color.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::builtin_presets;

    #[test]
    fn all_builtin_presets_roundtrip_toml_and_validate() {
        let presets = builtin_presets();
        assert!(presets.len() >= 8);
        for preset in presets {
            assert!(
                preset.validate().is_ok(),
                "preset {} failed validation",
                preset.meta.id
            );
            let encoded = preset.to_toml();
            assert!(encoded.is_ok(), "preset {} failed toml encode", preset.meta.id);
            let decoded = Theme::from_toml(encoded.as_deref().unwrap_or_default());
            assert!(
                decoded.is_ok(),
                "preset {} failed toml decode: {:?}",
                preset.meta.id,
                decoded.err()
            );
            assert_eq!(decoded.ok().as_ref(), Some(&preset));
        }
    }

    #[test]
    fn detects_seconds_tick_requirement_accurately() {
        let presets = builtin_presets();
        let capsule = presets.iter().find(|p| p.meta.id == "dieter_minimal");
        assert!(capsule.is_some_and(Theme::needs_seconds_tick));

        let flip = presets.iter().find(|p| p.meta.id == "braun_flip");
        assert!(flip.is_some_and(|t| !t.needs_seconds_tick()));
    }

    #[test]
    fn simple_style_helpers_update_font_format_seconds_and_date() {
        let mut theme = crate::presets::monolith_atelier();
        assert!(theme.is_24h());
        assert!(theme.shows_date());
        assert!(!theme.needs_seconds_tick());

        theme.set_primary_font("Instrument Serif");
        assert_eq!(theme.primary_font(), "Instrument Serif");

        // Regression test: equal-size stacked presets (like Ribbon Bars) must update and report all peer bars.
        let mut ribbon = crate::presets::ribbon_bars();
        ribbon.set_primary_font("JetBrains Mono");
        assert_eq!(ribbon.primary_font(), "JetBrains Mono");
        for layer in &ribbon.layers {
            if let Layer::Text(t) = layer {
                assert_eq!(t.font, "JetBrains Mono");
            }
        }

        theme.set_24h(false);
        assert!(!theme.is_24h());

        theme.set_show_seconds(true);
        assert!(theme.needs_seconds_tick());
        theme.set_show_seconds(false);
        assert!(!theme.needs_seconds_tick());

        theme.set_show_date(false);
        assert!(!theme.shows_date());

        // Text style helpers (bold, italic, gradient, stroke, outline)
        theme.set_primary_text_bold(true);
        assert!(theme.primary_text_is_bold());
        theme.set_primary_text_italic(true);
        assert!(theme.primary_text_is_italic());
        theme.set_primary_text_gradient("#FFFFFF".into(), "#38BDF8".into(), 120.0);
        assert_eq!(theme.primary_text_fill_mode(), TextFillMode::Gradient);
        theme.set_primary_text_stroke(true, "#F4F4F5".into(), 2.5);
        assert!(theme.primary_text_stroke().0);
        theme.set_primary_text_glow(true, "#38BDF8".into(), 0.9);
        let (glow_on, glow_hex, glow_inten) = theme.primary_text_glow();
        assert!(glow_on);
        assert_eq!(glow_hex, "#38BDF8");
        assert!((glow_inten - 0.9).abs() < 0.01);
        theme.set_primary_text_glow(false, "#38BDF8".into(), 0.9);
        assert!(!theme.primary_text_glow().0);
        theme.set_primary_text_outline();
        assert_eq!(theme.primary_text_fill_mode(), TextFillMode::Outline);

        // Background helpers on borderless preset
        assert!(!theme.has_visible_background());
        theme.set_background_enabled(true);
        assert!(theme.has_visible_background());
        theme.set_background_style("#1A1B20E0".into(), 0.85, 20.0, true, "#FFFFFF33".into());
        let (_, op, rad, has_b, _) = theme.background_style();
        assert!((op - 0.85).abs() < 0.01);
        assert!((rad - 20.0).abs() < 0.01);
        assert!(has_b);
        theme.set_background_enabled(false);
        assert!(!theme.has_visible_background());
    }

    #[test]
    fn palette_and_color_changes_always_update_signature_editorial_and_custom_gradients() {
        for mut theme in [
            crate::presets::justclock_signature(),
            crate::presets::editorial_glass(),
        ] {
            theme.set_palette_color("primary", "#38BDF8".into());
            assert_eq!(theme.palette.get_hex("primary"), Some("#38BDF8"));
            let (grad_start, _, _) = theme.primary_text_gradient();
            assert_eq!(grad_start, "#38BDF8");

            // Even after setting a literal-hex custom gradient, palette changes still apply immediately.
            theme.set_primary_text_gradient("#FF0000".into(), "#00FF00".into(), 90.0);
            theme.set_palette_color("primary", "#F59E0B".into());
            let (updated_start, _, _) = theme.primary_text_gradient();
            assert_eq!(updated_start, "#F59E0B");

            let cyan = crate::color::builtin_colorways()
                .into_iter()
                .find(|c| c.id == "cyber_cyan");
            assert!(cyan.is_some());
            if let Some(cw) = cyan {
                let expected = cw
                    .palette
                    .resolve("@primary")
                    .map_or_else(|_| String::new(), crate::color::Rgba::to_hex);
                theme.apply_palette(cw.palette);
                let (pal_start, _, _) = theme.primary_text_gradient();
                assert_eq!(pal_start, expected);
            }
        }
    }

    #[test]
    fn parses_hue_cycle_toml_with_full_and_omitted_optional_fields() {
        // 1. Minimal TOML with all optional hue_cycle fields omitted -> must apply defaults.
        let minimal_toml = r#"
[meta]
id = "hue_minimal"
name = "Hue Minimal"

[canvas]
width = 300
height = 120

[[layers]]
type = "text"
id = "t1"
content = "{hour_24}:{minute}"
font = "Outfit"
size = 48.0
x = 12.0
y = 12.0

[layers.fill]
kind = "hue_cycle"
"#;
        let parsed = Theme::from_toml(minimal_toml);
        assert!(parsed.is_ok(), "minimal hue_cycle TOML should parse: {parsed:?}");
        if let Ok(theme) = parsed {
            assert!(theme.has_animated_fill());
            if let Some(Layer::Text(t)) = theme.layers.first() {
                assert_eq!(
                    t.fill,
                    FillStyle::HueCycle {
                        speed: 0.2,
                        offset: 0.0,
                        saturation: 1.0,
                        lightness: 0.6,
                        per_char: false,
                        colors: Vec::new(),
                        wave: false,
                        spread: 25.0,
                        reverse: false,
                    }
                );
            } else {
                panic!("expected text layer");
            }
        }

        // 2. Full TOML including per_char = true.
        let full_toml = r#"
[meta]
id = "hue_full"
name = "Hue Full"

[canvas]
width = 300
height = 120

[[layers]]
type = "text"
id = "t1"
content = "{hour_24}:{minute}"
font = "Outfit"
size = 48.0
x = 12.0
y = 12.0

[layers.fill]
kind = "hue_cycle"
speed = 0.5
offset = 120.0
saturation = 0.9
lightness = 0.55
per_char = true
"#;
        let full = Theme::from_toml(full_toml);
        assert!(full.is_ok(), "full hue_cycle TOML should parse: {full:?}");
        if let Ok(theme) = full
            && let Some(Layer::Text(t)) = theme.layers.first()
        {
            assert_eq!(
                t.fill,
                FillStyle::HueCycle {
                    speed: 0.5,
                    offset: 120.0,
                    saturation: 0.9,
                    lightness: 0.55,
                    per_char: true,
                    colors: Vec::new(),
                    wave: false,
                    spread: 25.0,
                    reverse: false,
                }
            );
        }

        // 3. Static preset must report has_animated_fill() == false.
        assert!(!crate::presets::ribbon_bars().has_animated_fill());

        // 4. Unknown fill kind error message must list `hue_cycle`.
        let bad_toml = minimal_toml.replace("hue_cycle", "rainbow");
        let err = Theme::from_toml(&bad_toml);
        assert!(err.is_err());
        if let Err(e) = err {
            let msg = e.to_string();
            assert!(
                msg.contains("hue_cycle"),
                "parser error should mention `hue_cycle`, got: {msg}"
            );
        }

        // 5. Workspace Ribbon Bars example file must parse and use 0 / 120 / 240 offsets.
        let example = include_str!("../../../examples/ribbon_bars_hue_cycle.toml");
        let parsed_example = Theme::from_toml(example);
        assert!(
            parsed_example.is_ok(),
            "examples/ribbon_bars_hue_cycle.toml should parse: {parsed_example:?}"
        );
        if let Ok(theme) = parsed_example {
            assert!(theme.has_animated_fill());
            let offsets: Vec<f32> = theme
                .layers
                .iter()
                .filter_map(|l| match l {
                    Layer::Text(t) => match t.fill {
                        FillStyle::HueCycle { offset, .. } => Some(offset),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            assert_eq!(offsets, vec![0.0, 120.0, 240.0]);
        }
    }
}
