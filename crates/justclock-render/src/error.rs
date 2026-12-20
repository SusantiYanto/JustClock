use thiserror::Error;

/// Rendering and asset errors returned by `justclock-render`.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("invalid render surface dimensions {width}x{height}")]
    InvalidDimensions { width: u32, height: u32 },

    #[error("failed to allocate pixmap buffer of size {width}x{height}")]
    PixmapAlloc { width: u32, height: u32 },
}
