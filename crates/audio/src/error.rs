//! Audio errors.

/// Failures during capture, resampling, or WAV I/O.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AudioError {
    /// No input device was available.
    #[error("no audio input device: {0}")]
    NoDevice(String),
    /// The capture backend failed.
    #[error("capture error: {0}")]
    Capture(String),
    /// WAV file I/O failed.
    #[error("wav error: {0}")]
    Wav(String),
    /// The mock source has no more frames.
    #[error("audio source ended")]
    Ended,
    /// No samples arrived before the capture timeout.
    #[error("audio capture timed out")]
    Timeout,
}
