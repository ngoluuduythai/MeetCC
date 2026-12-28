//! Audio capture, resampling to `TinyASR`'s 16 kHz mono `f32` format, WAV writing, and mocks.

mod capture;
mod chunk;
mod error;
mod mock;
mod resample;
mod source;
mod wav;

pub use capture::CpalSource;
pub use chunk::Chunker;
pub use error::AudioError;
pub use mock::{synthetic_tone, MockSource};
pub use resample::Resampler;
pub use source::{AudioSource, PcmFrame};
pub use wav::WavRecorder;

/// `TinyASR` streaming chunk: 320 ms at 16 kHz = 5120 samples.
pub const STREAM_CHUNK_SAMPLES: usize = 5_120;
