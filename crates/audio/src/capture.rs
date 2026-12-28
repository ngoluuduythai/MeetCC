//! `cpal` microphone capture.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, Stream};
use meetcc_core::SampleRateHz;

use crate::error::AudioError;
use crate::source::{AudioSource, PcmFrame};

/// Live capture from the default (or named) input device.
pub struct CpalSource {
    _stream: Stream,
    rx: Receiver<PcmFrame>,
    sample_rate: SampleRateHz,
    channels: u16,
}

impl std::fmt::Debug for CpalSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpalSource")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl CpalSource {
    /// Open an input device. `device_substr` selects a device whose name contains that string.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::NoDevice`] when no matching input exists, or [`AudioError::Capture`]
    /// when the stream cannot be built.
    pub fn open(device_substr: Option<&str>) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = pick_device(&host, device_substr)?;
        let config = device
            .default_input_config()
            .map_err(|err| AudioError::Capture(err.to_string()))?;
        let sample_rate = SampleRateHz::new(config.sample_rate().0)
            .map_err(|err| AudioError::Capture(err.to_string()))?;
        let channels = config.channels();
        let (tx, rx) = mpsc::sync_channel::<PcmFrame>(8);
        let stream = build_stream(&device, &config, tx)?;
        stream
            .play()
            .map_err(|err| AudioError::Capture(err.to_string()))?;
        Ok(Self {
            _stream: stream,
            rx,
            sample_rate,
            channels,
        })
    }
}

impl AudioSource for CpalSource {
    fn read_frame(&mut self) -> Result<PcmFrame, AudioError> {
        self.rx
            .recv_timeout(Duration::from_millis(250))
            .map_err(|err| {
                if matches!(err, mpsc::RecvTimeoutError::Timeout) {
                    AudioError::Timeout
                } else {
                    AudioError::Capture(err.to_string())
                }
            })
    }
}

fn pick_device(host: &cpal::Host, device_substr: Option<&str>) -> Result<cpal::Device, AudioError> {
    if let Some(substr) = device_substr {
        let devices = host
            .input_devices()
            .map_err(|err| AudioError::NoDevice(err.to_string()))?;
        for device in devices {
            let name = device.name().unwrap_or_default();
            if name
                .to_ascii_lowercase()
                .contains(&substr.to_ascii_lowercase())
            {
                return Ok(device);
            }
        }
        return Err(AudioError::NoDevice(format!(
            "no input device matching `{substr}`"
        )));
    }
    host.default_input_device()
        .ok_or_else(|| AudioError::NoDevice("no default input device".into()))
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    tx: SyncSender<PcmFrame>,
) -> Result<Stream, AudioError> {
    let sample_rate = SampleRateHz::new(config.sample_rate().0)
        .map_err(|err| AudioError::Capture(err.to_string()))?;
    let channels = config.channels();
    let err_fn = |err| tracing::error!("audio stream error: {err}");
    let stream_config: cpal::StreamConfig = config.clone().into();
    match config.sample_format() {
        SampleFormat::F32 => device
            .build_input_stream(
                &stream_config,
                move |data: &[f32], _| {
                    let _ = tx.try_send(PcmFrame {
                        sample_rate,
                        channels,
                        samples: data.to_vec(),
                    });
                },
                err_fn,
                None,
            )
            .map_err(|err| AudioError::Capture(err.to_string())),
        SampleFormat::I16 => device
            .build_input_stream(
                &stream_config,
                move |data: &[i16], _| {
                    let samples = data.iter().map(|s| s.to_float_sample()).collect();
                    let _ = tx.try_send(PcmFrame {
                        sample_rate,
                        channels,
                        samples,
                    });
                },
                err_fn,
                None,
            )
            .map_err(|err| AudioError::Capture(err.to_string())),
        SampleFormat::U16 => device
            .build_input_stream(
                &stream_config,
                move |data: &[u16], _| {
                    let samples = data.iter().map(|s| s.to_float_sample()).collect();
                    let _ = tx.try_send(PcmFrame {
                        sample_rate,
                        channels,
                        samples,
                    });
                },
                err_fn,
                None,
            )
            .map_err(|err| AudioError::Capture(err.to_string())),
        other => Err(AudioError::Capture(format!(
            "unsupported sample format {other:?}"
        ))),
    }
}
