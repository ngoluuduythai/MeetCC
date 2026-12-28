//! Numeric conversions that avoid silent `as` casts.

/// Convert an `i16` PCM sample to `f32` in `[-1.0, 1.0]`.
#[must_use]
pub fn f32_from_i16(sample: i16) -> f32 {
    f32::from(sample) / 32768.0
}

/// Convert a small unsigned integer (sample rates, channel counts) to `f32`.
///
/// Values above 2^24 lose integer precision; sample rates used here are far below that.
#[must_use]
pub fn f32_from_u32(value: u32) -> f32 {
    // Sample rates fit in the 24-bit mantissa of f32.
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "sample rates and channel counts are far below 2^24"
    )]
    {
        value as f32
    }
}

/// Convert `usize` to `u64`, saturating on 16-bit platforms.
#[must_use]
pub fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Convert `u64` to `usize`, saturating when the value does not fit.
#[must_use]
pub fn usize_from_u64(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Number of samples in `millis` at `sample_rate`.
#[must_use]
pub fn samples_for_millis(sample_rate: crate::SampleRateHz, millis: crate::DurationMs) -> usize {
    let samples = u64::from(sample_rate.get()).saturating_mul(millis.as_millis()) / 1_000;
    usize_from_u64(samples)
}

/// Duration in milliseconds for `samples` at `sample_rate`.
#[must_use]
pub fn millis_from_samples(sample_rate: crate::SampleRateHz, samples: usize) -> crate::DurationMs {
    let rate = u64::from(sample_rate.get()).max(1);
    let ms = u64_from_usize(samples).saturating_mul(1_000) / rate;
    crate::DurationMs::from_millis(ms)
}

#[cfg(test)]
mod tests {
    use super::{f32_from_i16, millis_from_samples, samples_for_millis};
    use crate::{DurationMs, SampleRateHz};

    #[test]
    fn pcm_i16_maps_to_unit_range() {
        assert!((f32_from_i16(0) - 0.0).abs() < f32::EPSILON);
        assert!(f32_from_i16(i16::MAX) < 1.0);
        assert!(f32_from_i16(i16::MIN) >= -1.0);
    }

    #[test]
    fn chunk_size_for_320ms_at_16khz_is_5120() {
        let n = samples_for_millis(SampleRateHz::HZ_16_000, DurationMs::from_millis(320));
        assert_eq!(n, 5_120, "320 ms * 16 samples/ms = 5120");
        assert_eq!(
            millis_from_samples(SampleRateHz::HZ_16_000, 5_120).as_millis(),
            320
        );
    }
}
