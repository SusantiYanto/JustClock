use thiserror::Error;

/// Platform / OS integration errors returned by `justclock-platform`.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("platform operation unsupported on this operating system")]
    UnsupportedOs,

    #[error("win32 api `{api}` failed with code {code}")]
    Win32 { api: &'static str, code: u32 },

    #[error("platform backend `{api}` failed: {detail}")]
    Backend { api: &'static str, detail: String },

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("another JustClock instance is already running")]
    AlreadyRunning,

    #[error("invalid window handle")]
    InvalidHandle,
}
