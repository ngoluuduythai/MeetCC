//! ASR errors.

/// Failures while loading models or running recognition.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AsrError {
    /// Model files are missing from the cache.
    #[error("model `{0}` is not in the cache; run `meetcc models download`")]
    MissingModel(String),
    /// Download or decompress failed.
    #[error("model download failed: {0}")]
    Download(String),
    /// `TinyASR` rejected the model bytes or language.
    #[error("tinyasr: {0}")]
    Engine(String),
    /// I/O error.
    #[error("io: {0}")]
    Io(String),
}
