//! Deterministic mock audio source for tests and the smoke-test CLI.

use meetcc_core::{f32_from_u32, SampleRateHz};

use crate::error::AudioError;
use crate::source::{AudioSource, PcmFrame};

/// Yields pre-baked frames, then [`AudioError::Ended`].
#[derive(Debug)]
pub struct MockSource {
    frames: Vec<PcmFrame>,
    index: usize,
}

impl MockSource {
    /// Create a source from frames.
    #[must_use]
    pub fn new(frames: Vec<PcmFrame>) -> Self {
        Self { frames, index: 0 }
    }

    /// 16 kHz mono tone lasting `millis`.
    #[must_use]
    pub fn tone_16k(millis: u64, hz: f32) -> Self {
        let samples = synthetic_tone(SampleRateHz::HZ_16_000, millis, hz);
        Self::new(vec![PcmFrame {
            sample_rate: SampleRateHz::HZ_16_000,
            channels: 1,
            samples,
        }])
    }
}

impl AudioSource for MockSource {
    fn read_frame(&mut self) -> Result<PcmFrame, AudioError> {
        if self.index >= self.frames.len() {
            Err(AudioError::Ended)
        } else {
            let frame = self.frames[self.index].clone();
            self.index += 1;
            Ok(frame)
        }
    }
}

/// Generate a sine tone at `sample_rate` lasting `millis`.
#[must_use]
pub fn synthetic_tone(sample_rate: SampleRateHz, millis: u64, hz: f32) -> Vec<f32> {
    let n =
        meetcc_core::samples_for_millis(sample_rate, meetcc_core::DurationMs::from_millis(millis));
    let rate = f32_from_u32(sample_rate.get());
    (0..n)
        .map(|i| {
            let t = f32_from_u32(u32::try_from(i).unwrap_or(u32::MAX)) / rate;
            (t * hz * std::f32::consts::TAU).sin() * 0.2
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{synthetic_tone, MockSource};
    use crate::source::AudioSource;
    use meetcc_core::SampleRateHz;

    #[test]
    fn mock_source_ends_after_frames() {
        let mut source = MockSource::tone_16k(20, 440.0);
        let frame = source.read_frame().expect("first frame");
        assert_eq!(frame.samples.len(), 320, "20 ms at 16 kHz");
        assert!(source.read_frame().is_err(), "source ends");
    }

    #[test]
    fn tone_stays_in_unit_range() {
        let samples = synthetic_tone(SampleRateHz::HZ_16_000, 10, 440.0);
        assert!(samples.iter().all(|s| s.abs() <= 1.0));
    }
}
