//! Audio → 16 kHz chunks → transcriber → caption events.

use std::path::Path;

use anyhow::Context;
use meetcc_asr::{
    LanguageDetectMode, LiveTinyAsr, MockTranscriber, ModelCache, ModelId, Transcriber,
    STREAM_CHUNK_SAMPLES,
};
use meetcc_audio::{synthetic_tone, AudioSource, Chunker, MockSource, Resampler, WavRecorder};
use meetcc_core::{AppConfig, SampleRateHz, TranscriptEvent};
use tokio::sync::broadcast;

use crate::modes::AsrMode;
use crate::paths::AppPaths;

/// Run a transcriber over an audio source, optionally recording WAV and broadcasting events.
///
/// # Errors
///
/// Returns an error when capture, recording, or recognition fails.
pub(crate) async fn run_source(
    source: &mut dyn AudioSource,
    transcriber: &mut dyn Transcriber,
    recorder: Option<&mut WavRecorder>,
    events: Option<&broadcast::Sender<TranscriptEvent>>,
) -> anyhow::Result<Vec<TranscriptEvent>> {
    run_source_until(source, transcriber, recorder, events, None)
}

/// Same as [`run_source`], but stops when `stop` is set.
///
/// # Errors
///
/// Returns an error when capture, recording, or recognition fails.
pub(crate) fn run_source_until(
    source: &mut dyn AudioSource,
    transcriber: &mut dyn Transcriber,
    recorder: Option<&mut WavRecorder>,
    events: Option<&broadcast::Sender<TranscriptEvent>>,
    stop: Option<&std::sync::atomic::AtomicBool>,
) -> anyhow::Result<Vec<TranscriptEvent>> {
    let mut collected = Vec::new();
    let mut resampler: Option<Resampler> = None;
    let mut chunker = Chunker::new(STREAM_CHUNK_SAMPLES);
    let mut recorder = recorder;

    loop {
        if stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst)) {
            break;
        }
        let frame = match source.read_frame() {
            Ok(frame) => frame,
            Err(meetcc_audio::AudioError::Ended) => break,
            Err(meetcc_audio::AudioError::Timeout) => continue,
            Err(err) => return Err(err.into()),
        };
        let resampler = resampler.get_or_insert_with(|| Resampler::to_tinyasr(frame.sample_rate));
        let mono = resampler.push(&frame);
        if let Some(wav) = recorder.as_mut() {
            wav.write_f32(&mono)?;
        }
        for chunk in chunker.push(&mono) {
            let produced = transcriber.push(&chunk)?;
            emit(&produced, events, &mut collected);
        }
    }
    let rest = chunker.flush();
    if !rest.is_empty() {
        let produced = transcriber.push(&rest)?;
        emit(&produced, events, &mut collected);
    }
    let finished = transcriber.finish()?;
    emit(&finished, events, &mut collected);
    Ok(collected)
}

fn emit(
    produced: &[TranscriptEvent],
    events: Option<&broadcast::Sender<TranscriptEvent>>,
    collected: &mut Vec<TranscriptEvent>,
) {
    for event in produced {
        if let Some(tx) = events {
            let _ = tx.send(event.clone());
        }
        collected.push(event.clone());
    }
}

/// Build a transcriber from config.
///
/// # Errors
///
/// Returns an error when `TinyASR` models are missing.
pub(crate) fn build_transcriber(
    cfg: &AppConfig,
    paths: &AppPaths,
    asr_mode: AsrMode,
    preview: &[f32],
) -> anyhow::Result<Box<dyn Transcriber>> {
    if asr_mode.forces_mock() || cfg.asr.mock {
        return Ok(Box::new(MockTranscriber::new()));
    }
    let cache = ModelCache::new(&paths.models_dir);
    let id = ModelId::parse(&cfg.asr.model);
    let language = cfg.asr.language.as_deref().unwrap_or("en");
    let detect = if cfg.asr.auto_language {
        LanguageDetectMode::Auto
    } else {
        LanguageDetectMode::Fixed
    };
    let engine = LiveTinyAsr::open(&cache, &id, language, detect, preview)
        .context("open TinyASR (download models with `meetcc models download`)")?;
    Ok(Box::new(engine))
}

/// Transcribe a WAV file (expects readable PCM).
///
/// # Errors
///
/// Returns an error when the file cannot be read or recognition fails.
pub(crate) fn transcribe_file(path: &Path, asr_mode: AsrMode) -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    let cfg = paths.load_config()?;
    let mut reader = hound_read(path)?;
    let mut transcriber = build_transcriber(&cfg, &paths, asr_mode, &reader)?;
    let mut chunker = Chunker::new(STREAM_CHUNK_SAMPLES);
    for chunk in chunker.push(&reader) {
        for event in transcriber.push(&chunk)? {
            println!("{}", serde_json::to_string(&event)?);
        }
    }
    let rest = chunker.flush();
    if !rest.is_empty() {
        for event in transcriber.push(&rest)? {
            println!("{}", serde_json::to_string(&event)?);
        }
    }
    for event in transcriber.finish()? {
        println!("{}", serde_json::to_string(&event)?);
    }
    if cfg.asr.second_pass {
        for event in transcriber.second_pass(&reader)? {
            println!("{}", serde_json::to_string(&event)?);
        }
    }
    let _ = &mut reader;
    Ok(())
}

pub(crate) fn hound_read(path: &Path) -> anyhow::Result<Vec<f32>> {
    let mut reader =
        hound::WavReader::open(path).with_context(|| format!("open {}", path.display()))?;
    let spec = reader.spec();
    let mut samples = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Int => {
            for sample in reader.samples::<i16>() {
                samples.push(meetcc_core::f32_from_i16(sample?));
            }
        }
        hound::SampleFormat::Float => {
            for sample in reader.samples::<f32>() {
                samples.push(sample?);
            }
        }
    }
    if spec.sample_rate != SampleRateHz::HZ_16_000.get() || spec.channels != 1 {
        let frame = meetcc_audio::PcmFrame {
            sample_rate: SampleRateHz::new(spec.sample_rate)?,
            channels: spec.channels,
            samples,
        };
        let mut resampler = Resampler::to_tinyasr(frame.sample_rate);
        Ok(resampler.push(&frame))
    } else {
        Ok(samples)
    }
}

/// Synthetic source used by smoke tests.
#[must_use]
pub(crate) fn synthetic_source() -> MockSource {
    let samples = synthetic_tone(SampleRateHz::HZ_16_000, 800, 440.0);
    MockSource::new(vec![meetcc_audio::PcmFrame {
        sample_rate: SampleRateHz::HZ_16_000,
        channels: 1,
        samples,
    }])
}
