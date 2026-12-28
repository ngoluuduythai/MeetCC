//! Speech recognition: a [`Transcriber`] trait, `TinyASR` streaming, model cache, and a mock.

mod error;
mod mock;
mod models;
mod tiny;
mod transcriber;

pub use error::AsrError;
pub use mock::MockTranscriber;
pub use models::{gunzip_bytes, ModelCache, ModelId};
pub use tiny::{LanguageDetectMode, LiveTinyAsr, TinyAsrEngine};
pub use transcriber::{Transcriber, TranscriberKind};

/// 320 ms of 16 kHz audio.
pub const STREAM_CHUNK_SAMPLES: usize = 5_120;
