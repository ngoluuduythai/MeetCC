//! Detector errors.

/// Failures while probing the OS or matching meeting apps.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DetectorError {
    /// A helper command (`pactl`, `pw-dump`, `log`) failed.
    #[error("command `{program}` failed: {detail}")]
    Command {
        /// Program name.
        program: String,
        /// Failure detail.
        detail: String,
    },
    /// JSON or text from a probe could not be parsed.
    #[error("parse error: {0}")]
    Parse(String),
    /// This crate was built for an OS without a backend.
    #[error("meeting detection is not supported on this platform")]
    UnsupportedPlatform,
    /// Native API failure.
    #[error("platform backend: {0}")]
    Platform(String),
}
