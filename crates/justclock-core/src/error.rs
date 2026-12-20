use thiserror::Error;

/// Domain errors returned by `justclock-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid hex color `{0}`")]
    InvalidColor(String),

    #[error("unknown palette token `{0}`")]
    UnknownPaletteToken(String),

    #[error("failed to parse theme toml: {0}")]
    ThemeParse(#[from] toml::de::Error),

    #[error("failed to serialize theme toml: {0}")]
    ThemeSerialize(#[from] toml::ser::Error),

    #[error("invalid theme configuration: {0}")]
    ThemeValidation(String),

    #[error("failed to import preset: {0}")]
    ImportFailed(String),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
