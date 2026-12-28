//! Audio source trait and PCM frames.

use meetcc_core::SampleRateHz;

use crate::error::AudioError;

/// One buffer of interleaved `f32` samples.
#[derive(Clone, Debug)]
pub struct PcmFrame {
    /// Sample rate of `samples`.
    pub sample_rate: SampleRateHz,
    /// Channel count.
    pub channels: u16,
    /// Interleaved samples, typically in `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
}

/// Pull-based audio source.
///
/// `cpal::Stream` is not `Send` on every platform, so this trait is not `Send`.
/// Capture stays on the thread that opened the device.
pub trait AudioSource {
    /// Read the next frame, blocking until samples are available.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError`] when the device fails or the mock source is exhausted.
    fn read_frame(&mut self) -> Result<PcmFrame, AudioError>;
}
