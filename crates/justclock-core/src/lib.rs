pub mod color;
pub mod config;
pub mod error;
pub mod importer;
pub mod presets;
pub mod theme;
pub mod time;

pub use color::{ColorPalette, Colorway, Rgba, builtin_colorways};
pub use config::{AppConfig, AppPaths, DesktopSettings, RectI32, ScreenAnchor, ZOrderMode};
pub use error::CoreError;
pub use importer::{
    ImportResult, delete_user_theme, import_preset_from_path, load_user_themes, save_user_theme,
};
pub use presets::{builtin_presets, default_preset};
pub use theme::{
    AnalogLayer, AsciiArtStyle, BarcodeLayer, CalendarStripLayer, CanvasConfig, DialStyle,
    DisplayElements, DotMatrixLayer, FillStyle, FlipCardLayer, HueCycleConfig, Layer, ProgressKind,
    ProgressLayer, ProgressMetric, ShapeKind, ShapeLayer, StrokeStyle, TextAlign, TextFillMode,
    TextLayer, Theme, ThemeMeta, VisualEffect, is_background_shape,
};
pub use time::{
    Locale, TimeSnapshot, compute_next_wake, day_short, days_in_month, format_tokens,
    resolve_display_template,
};
