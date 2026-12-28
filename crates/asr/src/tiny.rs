//! `TinyASR` streaming engine (`Session::push`, tinylid, optional second pass).
//!
//! `tinyasr::Session` borrows `tinyasr::Models`, so the live session runs on a
//! dedicated worker thread that owns both. Callers talk to it through channels
//! and should invoke [`Transcriber`] methods from `spawn_blocking`.

use std::fs;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use meetcc_core::{CaptionWord, LanguageCode, TranscriptEvent};
use tinyasr::lid::{Mode, Model as LidModel};
use tinyasr::{Event, Models, Options, Session, Transcription, Word};

use crate::error::AsrError;
use crate::models::{ModelCache, ModelId};
use crate::transcriber::{Transcriber, TranscriberKind};

/// Whether tinylid should pick the language from a preview buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LanguageDetectMode {
    /// Use the configured language code as-is.
    Fixed,
    /// Run tinylid on the preview audio when a model is present.
    Auto,
}

enum Command {
    Push {
        samples: Vec<f32>,
        reply: Sender<Result<Vec<TranscriptEvent>, AsrError>>,
    },
    Finish {
        reply: Sender<Result<Vec<TranscriptEvent>, AsrError>>,
    },
    SecondPass {
        samples: Vec<f32>,
        reply: Sender<Result<Vec<TranscriptEvent>, AsrError>>,
    },
    Shutdown,
}

struct WorkerStart {
    rx: Receiver<Command>,
    ready: Sender<Result<LanguageCode, AsrError>>,
    asr_bytes: Vec<u8>,
    vad_bytes: Vec<u8>,
    lid_bytes: Option<Vec<u8>>,
    language: String,
    detect: LanguageDetectMode,
    preview_audio: Vec<f32>,
}

/// Handle to a `TinyASR` worker thread.
pub struct LiveTinyAsr {
    tx: Sender<Command>,
    worker: Option<JoinHandle<()>>,
    language: LanguageCode,
}

impl std::fmt::Debug for LiveTinyAsr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveTinyAsr")
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl LiveTinyAsr {
    /// Load models from disk and start the worker.
    ///
    /// Missing cache files are downloaded from `HuggingFace` first.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when files are missing or `TinyASR` cannot parse them.
    pub fn open(
        cache: &ModelCache,
        id: &ModelId,
        language: &str,
        detect: LanguageDetectMode,
        preview_audio: &[f32],
    ) -> Result<Self, AsrError> {
        cache.ensure_blocking(id)?;
        if !cache.is_ready(id) {
            return Err(AsrError::MissingModel(id.as_str().into()));
        }
        let asr_bytes =
            fs::read(cache.asr_path(id)).map_err(|err| AsrError::Io(err.to_string()))?;
        let vad_bytes = fs::read(cache.vad_path()).map_err(|err| AsrError::Io(err.to_string()))?;
        let lid_bytes = fs::read(cache.lid_path()).ok();
        Self::from_bytes(
            asr_bytes,
            vad_bytes,
            lid_bytes,
            language,
            detect,
            preview_audio.to_vec(),
        )
    }

    /// Start a worker from decompressed model bytes.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError::Engine`] when `TinyASR` rejects the files or the worker cannot start.
    pub fn from_bytes(
        asr_bytes: Vec<u8>,
        vad_bytes: Vec<u8>,
        lid_bytes: Option<Vec<u8>>,
        language: &str,
        detect: LanguageDetectMode,
        preview_audio: Vec<f32>,
    ) -> Result<Self, AsrError> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let start = WorkerStart {
            rx,
            ready: ready_tx,
            asr_bytes,
            vad_bytes,
            lid_bytes,
            language: language.to_string(),
            detect,
            preview_audio,
        };
        let worker = thread::Builder::new()
            .name("meetcc-tinyasr".into())
            .spawn(move || worker_main(start))
            .map_err(|err| AsrError::Engine(err.to_string()))?;
        let language = ready_rx
            .recv()
            .map_err(|err| AsrError::Engine(err.to_string()))??;
        Ok(Self {
            tx,
            worker: Some(worker),
            language,
        })
    }

    fn call(
        &self,
        build: impl FnOnce(Sender<Result<Vec<TranscriptEvent>, AsrError>>) -> Command,
    ) -> Result<Vec<TranscriptEvent>, AsrError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(build(reply_tx))
            .map_err(|err| AsrError::Engine(err.to_string()))?;
        reply_rx
            .recv()
            .map_err(|err| AsrError::Engine(err.to_string()))?
    }
}

impl Transcriber for LiveTinyAsr {
    fn push(&mut self, samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError> {
        let samples = samples.to_vec();
        self.call(|reply| Command::Push { samples, reply })
    }

    fn finish(&mut self) -> Result<Vec<TranscriptEvent>, AsrError> {
        self.call(|reply| Command::Finish { reply })
    }

    fn second_pass(&mut self, samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError> {
        let samples = samples.to_vec();
        self.call(|reply| Command::SecondPass { samples, reply })
    }

    fn kind(&self) -> TranscriberKind {
        TranscriberKind::TinyAsr
    }
}

impl Drop for LiveTinyAsr {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_main(start: WorkerStart) {
    let models = match Models::load(tinyasr::Files {
        asr: &start.asr_bytes,
        vad: &start.vad_bytes,
    }) {
        Ok(models) => models,
        Err(err) => {
            let _ = start.ready.send(Err(AsrError::Engine(err.to_string())));
            return;
        }
    };

    let mut lang = start.language;
    if start.detect == LanguageDetectMode::Auto {
        if let Some(detected) = detect_language(
            start.lid_bytes.as_deref(),
            &start.vad_bytes,
            &start.preview_audio,
            &models,
        ) {
            lang = detected;
        }
    }
    if lang.is_empty() {
        lang = models.langs().first().copied().unwrap_or("en").to_string();
    }

    let langs = [lang.as_str()];
    let mut session = Session::new(&models, &langs, Options::default());
    let language_code =
        LanguageCode::new(session.lang()).unwrap_or_else(|_| LanguageCode::english());
    if start.ready.send(Ok(language_code.clone())).is_err() {
        return;
    }

    let mut recorded = Vec::new();
    while let Ok(command) = start.rx.recv() {
        match command {
            Command::Push { samples, reply } => {
                recorded.extend_from_slice(&samples);
                let events = convert_events(session.push(&samples), Some(&language_code));
                let _ = reply.send(Ok(events));
            }
            Command::Finish { reply } => {
                let events = convert_events(session.finish(), Some(&language_code));
                let _ = reply.send(Ok(events));
            }
            Command::SecondPass { samples, reply } => {
                let audio = if samples.is_empty() {
                    recorded.as_slice()
                } else {
                    samples.as_slice()
                };
                let events = run_second_pass(&models, audio, &language_code);
                let _ = reply.send(Ok(events));
            }
            Command::Shutdown => break,
        }
    }
}

fn run_second_pass(
    models: &Models,
    audio: &[f32],
    language: &LanguageCode,
) -> Vec<TranscriptEvent> {
    let langs = [language.as_str()];
    let transcription = Transcription::new(models, audio, &langs, tinyasr::DEFAULT_BEAM);
    let mut words = Vec::new();
    for piece in transcription {
        words.extend(piece);
    }
    let caption_words = convert_words(&words);
    let text = TranscriptEvent::join_words(&caption_words);
    vec![TranscriptEvent::Commit {
        text,
        words: caption_words,
        language: Some(language.clone()),
    }]
}

fn detect_language(
    lid_bytes: Option<&[u8]>,
    vad_bytes: &[u8],
    audio: &[f32],
    models: &Models,
) -> Option<String> {
    let bytes = lid_bytes?;
    if audio.is_empty() {
        return None;
    }
    let mut lid = LidModel::from_bytes(bytes).ok()?;
    let _ = lid.set_vad(vad_bytes);
    let speech = lid.speech(audio).unwrap_or_else(|| audio.to_vec());
    let probs = lid.predict(&speech, Mode::Fast);
    let allowed = models.langs();
    let restricted = lid.restrict(&probs, &allowed);
    lid.top(&restricted, 1)
        .first()
        .map(|(code, _)| (*code).to_string())
}

fn convert_events(events: Vec<Event>, language: Option<&LanguageCode>) -> Vec<TranscriptEvent> {
    events
        .into_iter()
        .map(|event| match event {
            Event::Commit(words) | Event::Replace(words) => {
                let caption_words = convert_words(&words);
                TranscriptEvent::Commit {
                    text: TranscriptEvent::join_words(&caption_words),
                    words: caption_words,
                    language: language.cloned(),
                }
            }
            Event::Partial { open, tail } => {
                let mut words = convert_words(&open);
                words.extend(convert_words(&tail));
                TranscriptEvent::Partial {
                    text: TranscriptEvent::join_words(&words),
                    words,
                    language: language.cloned(),
                }
            }
            Event::Language(code) => TranscriptEvent::Language {
                language: LanguageCode::new(code).unwrap_or_else(|_| LanguageCode::undetermined()),
            },
            Event::Eou { at, p } => TranscriptEvent::EndOfUtterance { at, probability: p },
        })
        .collect()
}

fn convert_words(words: &[Word]) -> Vec<CaptionWord> {
    words
        .iter()
        .map(|word| CaptionWord {
            text: word.text.clone(),
            start: word.start,
            end: word.end,
            join: word.join,
        })
        .collect()
}

/// Back-compat alias used by the daemon.
pub type TinyAsrEngine = LiveTinyAsr;
