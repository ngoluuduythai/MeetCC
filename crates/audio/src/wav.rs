//! Local WAV recording writer (16-bit PCM, 16 kHz mono).

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use hound::{SampleFormat, WavSpec, WavWriter};
use meetcc_core::SampleRateHz;

use crate::error::AudioError;

/// Writes 16 kHz mono WAV while a meeting is recorded.
pub struct WavRecorder {
    path: PathBuf,
    writer: WavWriter<BufWriter<File>>,
}

impl std::fmt::Debug for WavRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavRecorder")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl WavRecorder {
    /// Create a WAV file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::Wav`] when the file cannot be created.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, AudioError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| AudioError::Wav(err.to_string()))?;
        }
        let spec = WavSpec {
            channels: 1,
            sample_rate: SampleRateHz::HZ_16_000.get(),
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let writer =
            WavWriter::create(&path, spec).map_err(|err| AudioError::Wav(err.to_string()))?;
        Ok(Self { path, writer })
    }

    /// Append `f32` samples in `[-1.0, 1.0]`.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::Wav`] when a sample cannot be written.
    pub fn write_f32(&mut self, samples: &[f32]) -> Result<(), AudioError> {
        for sample in samples {
            let clipped = sample.clamp(-1.0, 1.0);
            let pcm = f32_to_i16(clipped);
            self.writer
                .write_sample(pcm)
                .map_err(|err| AudioError::Wav(err.to_string()))?;
        }
        Ok(())
    }

    /// Finalize the WAV header.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::Wav`] when the header cannot be written.
    pub fn finalize(self) -> Result<PathBuf, AudioError> {
        self.writer
            .finalize()
            .map_err(|err| AudioError::Wav(err.to_string()))?;
        Ok(self.path)
    }
}

fn f32_to_i16(sample: f32) -> i16 {
    let scaled = sample * 32767.0;
    let rounded = scaled.round();
    if rounded >= f32::from(i16::MAX) {
        i16::MAX
    } else if rounded <= f32::from(i16::MIN) {
        i16::MIN
    } else {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "rounded value is clamped to the i16 range"
        )]
        {
            rounded as i16
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WavRecorder;

    #[test]
    fn writes_readable_wav() {
        let dir = std::env::temp_dir().join("meetcc-wav-test");
        let path = dir.join("clip.wav");
        let mut recorder = WavRecorder::create(&path).expect("wav creates");
        recorder
            .write_f32(&[0.0, 0.5, -0.5])
            .expect("samples write");
        let written = recorder.finalize().expect("wav finalizes");
        let reader = hound::WavReader::open(&written).expect("wav opens");
        assert_eq!(reader.spec().sample_rate, 16_000);
        assert_eq!(reader.len(), 3);
    }
}
