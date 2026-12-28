//! Domain types shared by `MeetCC` crates.
//!
//! Identifiers and physical quantities are newtypes so call sites cannot mix a
//! sample rate with a duration or a process id. Transcript events follow the
//! `TinyASR` streaming vocabulary: [`TranscriptEvent::Partial`],
//! [`TranscriptEvent::Commit`], and [`TranscriptEvent::EndOfUtterance`].

mod clock;
mod config;
mod convert;
mod error;
mod events;
mod ids;

pub use clock::{Clock, FakeClock, SystemClock};
pub use config::{
    ActionsFileHint, AppConfig, AsrConfig, AudioConfig, AutoStartMode, DetectorConfig, LlmConfig,
    ServerConfig,
};
pub use convert::{
    f32_from_i16, f32_from_u32, millis_from_samples, samples_for_millis, u64_from_usize,
    usize_from_u64,
};
pub use error::CoreError;
pub use events::{CaptionWord, TranscriptEvent};
pub use ids::{DurationMs, LanguageCode, MeetingAppId, Pid, SampleRateHz, SessionId};

/// Canonical capture format expected by `TinyASR`: 16 kHz mono `f32` in `[-1.0, 1.0]`.
pub const TINYASR_SAMPLE_RATE: SampleRateHz = SampleRateHz::HZ_16_000;

/// Streaming chunk duration used when feeding `TinyASR` (`320 ms`).
pub const STREAM_CHUNK_MS: DurationMs = DurationMs::from_millis(320);
