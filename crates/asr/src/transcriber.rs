//! Transcriber trait used by the daemon and tests.

use meetcc_core::TranscriptEvent;

use crate::error::AsrError;

/// Which backend produced a transcriber.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TranscriberKind {
    /// Deterministic mock.
    Mock,
    /// On-device `TinyASR`.
    TinyAsr,
}

/// Streaming speech recognizer. CPU-heavy implementations should be called from `spawn_blocking`.
pub trait Transcriber: Send {
    /// Feed 16 kHz mono `f32` samples and return any new events.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when the engine fails.
    fn push(&mut self, samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError>;

    /// Finish the stream and flush remaining commits.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when the engine fails.
    fn finish(&mut self) -> Result<Vec<TranscriptEvent>, AsrError>;

    /// Optional second-pass transcription of a finished recording.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when the engine fails.
    fn second_pass(&mut self, samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError> {
        let _ = samples;
        Ok(Vec::new())
    }

    /// Backend kind.
    fn kind(&self) -> TranscriberKind;
}
