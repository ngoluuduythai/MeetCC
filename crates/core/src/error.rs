//! Typed errors for the core crate.

/// Failures while parsing identifiers or configuration.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CoreError {
    /// A sample rate of zero is not usable.
    #[error("sample rate must be greater than zero")]
    ZeroSampleRate,
    /// Configuration TOML could not be parsed.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    /// A language code was empty.
    #[error("language code must not be empty")]
    EmptyLanguage,
}
