//! Downmix to mono and linearly resample to 16 kHz.

use meetcc_core::{f32_from_u32, SampleRateHz};

use crate::source::PcmFrame;

/// Streaming linear resampler targeting `TinyASR`'s 16 kHz mono format.
#[derive(Debug)]
pub struct Resampler {
    source_rate: SampleRateHz,
    target_rate: SampleRateHz,
    position: f64,
    last_sample: f32,
    primed: bool,
}

impl Resampler {
    /// Create a resampler from `source_rate` to 16 kHz.
    #[must_use]
    pub fn to_tinyasr(source_rate: SampleRateHz) -> Self {
        Self {
            source_rate,
            target_rate: SampleRateHz::HZ_16_000,
            position: 0.0,
            last_sample: 0.0,
            primed: false,
        }
    }

    /// Convert a captured frame to 16 kHz mono samples.
    #[must_use]
    pub fn push(&mut self, frame: &PcmFrame) -> Vec<f32> {
        let mono = downmix(frame);
        if frame.sample_rate == self.target_rate {
            return mono;
        }
        self.resample_mono(&mono)
    }

    fn resample_mono(&mut self, mono: &[f32]) -> Vec<f32> {
        if mono.is_empty() {
            return Vec::new();
        }
        let ratio = f64::from(self.source_rate.get()) / f64::from(self.target_rate.get());
        let mut out = Vec::new();
        if !self.primed {
            self.last_sample = mono[0];
            self.primed = true;
        }
        let mut input = Vec::with_capacity(mono.len() + 1);
        input.push(self.last_sample);
        input.extend_from_slice(mono);

        let input_len = f64_from_usize(input.len());
        while self.position + 1.0 < input_len {
            let idx = self.position.floor();
            let frac = self.position - idx;
            let i = usize_from_f64(idx);
            let a = input[i];
            let b = input[i + 1];
            out.push(lerp(a, b, frac));
            self.position += ratio;
        }
        self.position -= f64_from_usize(input.len().saturating_sub(1));
        if self.position < 0.0 {
            self.position = 0.0;
        }
        self.last_sample = *mono.last().unwrap_or(&self.last_sample);
        out
    }
}

fn downmix(frame: &PcmFrame) -> Vec<f32> {
    let channels = usize::from(frame.channels.max(1));
    if channels == 1 {
        return frame.samples.clone();
    }
    frame
        .samples
        .chunks(channels)
        .map(|chunk| {
            let sum: f32 = chunk.iter().copied().sum();
            sum / f32_from_u32(u32::try_from(chunk.len()).unwrap_or(1))
        })
        .collect()
}

fn lerp(a: f32, b: f32, t: f64) -> f32 {
    let t = f32_from_f64(t);
    a + (b - a) * t
}

fn f32_from_f64(value: f64) -> f32 {
    // Linear interpolation fractions are in [0, 1].
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "interpolation fractions are in [0, 1] and fit in f32"
    )]
    {
        value as f32
    }
}

fn f64_from_usize(value: usize) -> f64 {
    // Buffer lengths used in a live session fit in the f64 mantissa.
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "audio buffer lengths in a session are far below 2^53"
    )]
    {
        value as f64
    }
}

fn usize_from_f64(value: f64) -> usize {
    let truncated = value.trunc();
    if truncated <= 0.0 {
        0
    } else {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "index is a non-negative finite sample position within the current buffer"
        )]
        {
            truncated as usize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Resampler;
    use crate::source::PcmFrame;
    use meetcc_core::SampleRateHz;

    #[test]
    fn identity_when_already_16khz_mono() {
        let mut resampler = Resampler::to_tinyasr(SampleRateHz::HZ_16_000);
        let frame = PcmFrame {
            sample_rate: SampleRateHz::HZ_16_000,
            channels: 1,
            samples: vec![0.1, -0.2, 0.3],
        };
        assert_eq!(resampler.push(&frame), vec![0.1, -0.2, 0.3]);
    }

    #[test]
    fn downmix_stereo_and_resample_48k_to_16k() {
        let mut resampler = Resampler::to_tinyasr(SampleRateHz::new(48_000).expect("48 kHz"));
        let mut samples = Vec::new();
        for _ in 0..48 {
            samples.push(0.5);
            samples.push(0.5);
        }
        let frame = PcmFrame {
            sample_rate: SampleRateHz::new(48_000).expect("48 kHz"),
            channels: 2,
            samples,
        };
        let out = resampler.push(&frame);
        assert!(
            (14..=18).contains(&out.len()),
            "48 stereo frames at 48 kHz ~= 16 mono samples at 16 kHz, got {}",
            out.len()
        );
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 0.01));
    }
}
