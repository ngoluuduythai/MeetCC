//! Background worker: detection, recording, captions, local API, and actions.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Context;
use cpal::traits::{DeviceTrait, HostTrait};
use meetcc_actions::{
    run_action, run_triggered, ActionContext, ActionTrigger, ActionsFile, DEFAULT_ACTIONS_TOML,
};
use meetcc_asr::{
    LanguageDetectMode, LiveTinyAsr, MockTranscriber, ModelCache, ModelId, Transcriber,
    STREAM_CHUNK_SAMPLES,
};
use meetcc_audio::{
    synthetic_tone, AudioSource, Chunker, CpalSource, PcmFrame, Resampler, WavRecorder,
};
use meetcc_core::{AppConfig, SampleRateHz, SystemClock, TranscriptEvent};
use meetcc_detector::{
    platform_probe, AppCatalog, DetectorMachine, MeetingApp, MeetingEvent, MeetingProbe,
};
#[cfg(test)]
use meetcc_detector::{ProbeHit, StaticProbe};
use meetcc_llm::{
    provider_from_id, ChatGptOAuth, ClaudeApiProvider, CredentialStore, MockLlm,
    OpenAiCompatProvider, OpenAiKeyProvider,
};
use tokio::sync::{broadcast, Mutex};

use crate::model::{
    ActionRunStatus, AutoRun, ChatGptStatus, DetectorStatus, ModelStatus, ServerStatus,
};
use crate::server::{serve, ApiState};

/// Which speech backend the worker should open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum AsrBackend {
    /// Deterministic mock transcriber.
    Mock,
    /// On-device `TinyASR`.
    TinyAsr,
}

/// How the worker obtains meeting observations.
pub(crate) enum ProbeSource {
    /// Real OS probe.
    Platform,
    /// Scripted observations for tests.
    #[cfg(test)]
    Scripted(StaticProbe),
}

/// Startup options for [`Worker`].
pub(crate) struct WorkerOptions {
    /// Resolved directories.
    pub(crate) paths: GuiPaths,
    /// Loaded config.
    pub(crate) config: AppConfig,
    /// Speech backend.
    pub(crate) asr: AsrBackend,
    /// Detector backend.
    pub(crate) probe: ProbeSource,
    /// Bind port; `0` picks an ephemeral port (tests).
    pub(crate) port: u16,
    /// Custom meeting app names.
    pub(crate) custom_apps: Vec<String>,
    /// Auto-run actions when a meeting ends.
    pub(crate) auto_run: AutoRun,
    /// Optional provider API keys entered in the GUI.
    pub(crate) openai_key: Option<String>,
    /// Optional Anthropic API key entered in the GUI.
    pub(crate) anthropic_key: Option<String>,
}

/// Commands sent from the UI thread.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub(crate) enum WorkerCommand {
    /// Accept the consent prompt and start recording.
    AcceptPrompt,
    /// Dismiss the consent prompt.
    DismissPrompt,
    /// Start a manual recording session.
    StartRecording,
    /// Stop the current recording.
    StopRecording,
    /// Run one configured action on the current transcript.
    RunAction {
        /// Action id.
        id: String,
    },
    /// Download the selected `TinyASR` family.
    DownloadModels,
    /// Start `ChatGPT` PKCE sign-in.
    SignInChatGpt,
    /// Delete the stored `ChatGPT` account.
    SignOutChatGpt,
    /// Persist and apply settings.
    ApplySettings(Box<SettingsPatch>),
    /// Stop the worker.
    Shutdown,
}

/// Settings snapshot applied by the worker.
#[derive(Clone, Debug)]
pub(crate) struct SettingsPatch {
    /// Provider id.
    pub(crate) provider: String,
    /// Model slug.
    pub(crate) model: String,
    /// OpenAI-compatible base URL.
    pub(crate) openai_compat_base_url: Option<String>,
    /// Language selector (`auto` or a code).
    pub(crate) language: String,
    /// Model family stem.
    pub(crate) asr_model: String,
    /// Input device substring.
    pub(crate) device: Option<String>,
    /// Notes output directory.
    pub(crate) notes_dir: PathBuf,
    /// Custom meeting apps.
    pub(crate) custom_apps: Vec<String>,
    /// Auto-run on meeting end.
    pub(crate) auto_run: AutoRun,
    /// Optional `OpenAI` key.
    pub(crate) openai_key: Option<String>,
    /// Optional Anthropic key.
    pub(crate) anthropic_key: Option<String>,
}

/// Events delivered to the UI thread.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub(crate) enum WorkerEvent {
    /// Detector / recording status.
    Status(DetectorStatus),
    /// Consent prompt.
    Prompt {
        /// Application name.
        app: String,
    },
    /// Live caption event.
    Caption(TranscriptEvent),
    /// Clear captions for a new session.
    SessionReset,
    /// Action row update.
    Action {
        /// Action id.
        id: String,
        /// New status.
        status: ActionRunStatus,
        /// Rendered output when done.
        preview: Option<String>,
    },
    /// Local API status.
    Server(ServerStatus),
    /// Model cache status.
    Models(ModelStatus),
    /// `ChatGPT` account status.
    ChatGpt(ChatGptStatus),
    /// Available input devices.
    Devices(Vec<String>),
    /// Non-fatal notice.
    Notice(String),
    /// Error message.
    Error(String),
}

/// Resolved GUI directories.
#[derive(Clone, Debug)]
pub(crate) struct GuiPaths {
    /// `config.toml`.
    pub(crate) config_file: PathBuf,
    /// `actions.toml`.
    pub(crate) actions_file: PathBuf,
    /// Model cache.
    pub(crate) models_dir: PathBuf,
    /// WAV recordings.
    pub(crate) recordings_dir: PathBuf,
    /// Markdown notes.
    pub(crate) notes_dir: PathBuf,
    /// OAuth credentials.
    pub(crate) credentials_dir: PathBuf,
    /// Custom app list.
    pub(crate) custom_apps_file: PathBuf,
}

impl GuiPaths {
    /// Discover platform directories.
    ///
    /// # Errors
    ///
    /// Returns an error when the home directory cannot be resolved.
    pub(crate) fn discover() -> anyhow::Result<Self> {
        let dirs = directories::ProjectDirs::from("org", "meetcc", "MeetCC")
            .context("cannot resolve project directories")?;
        let config_dir = dirs.config_dir().to_path_buf();
        let data_dir = dirs.data_dir().to_path_buf();
        Ok(Self {
            config_file: config_dir.join("config.toml"),
            actions_file: config_dir.join("actions.toml"),
            models_dir: data_dir.join("models"),
            recordings_dir: data_dir.join("recordings"),
            notes_dir: data_dir.join("notes"),
            credentials_dir: config_dir.join("credentials"),
            custom_apps_file: config_dir.join("custom_apps.txt"),
        })
    }

    /// Create directories and default files.
    ///
    /// # Errors
    ///
    /// Returns an error when a path cannot be created.
    pub(crate) fn ensure(&self) -> anyhow::Result<()> {
        for dir in [
            self.config_file.parent(),
            Some(self.models_dir.as_path()),
            Some(self.recordings_dir.as_path()),
            Some(self.notes_dir.as_path()),
            Some(self.credentials_dir.as_path()),
        ]
        .into_iter()
        .flatten()
        {
            std::fs::create_dir_all(dir)?;
        }
        if !self.config_file.exists() {
            std::fs::write(&self.config_file, AppConfig::default().to_toml()?)?;
        }
        if !self.actions_file.exists() {
            std::fs::write(&self.actions_file, DEFAULT_ACTIONS_TOML)?;
        }
        Ok(())
    }

    /// Load config or defaults.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed.
    pub(crate) fn load_config(&self) -> anyhow::Result<AppConfig> {
        if self.config_file.exists() {
            Ok(AppConfig::from_toml(&std::fs::read_to_string(
                &self.config_file,
            )?)?)
        } else {
            Ok(AppConfig::default())
        }
    }

    /// Load custom meeting app names.
    #[must_use]
    pub(crate) fn load_custom_apps(&self) -> Vec<String> {
        std::fs::read_to_string(&self.custom_apps_file)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    }
}

/// Handle to the background worker.
pub(crate) struct Worker {
    commands: Sender<WorkerCommand>,
    events: Receiver<WorkerEvent>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    /// Start the worker thread.
    ///
    /// # Errors
    ///
    /// Returns an error when directories cannot be prepared.
    pub(crate) fn start(options: WorkerOptions) -> anyhow::Result<Self> {
        options.paths.ensure()?;
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("meetcc-gui-worker".into())
            .spawn(move || {
                if let Err(err) = run_worker(options, &cmd_rx, &evt_tx) {
                    let _ = evt_tx.send(WorkerEvent::Error(err.to_string()));
                }
            })?;
        Ok(Self {
            commands: cmd_tx,
            events: evt_rx,
            join: Some(join),
        })
    }

    /// Send a command. Drops the command when the worker has stopped.
    pub(crate) fn send(&self, command: WorkerCommand) {
        let _ = self.commands.send(command);
    }

    /// Drain pending events without blocking.
    pub(crate) fn poll(&self) -> Vec<WorkerEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    /// Wait for the next event (tests).
    ///
    /// # Errors
    ///
    /// Returns an error when the timeout elapses.
    #[cfg(test)]
    pub(crate) fn recv_timeout(&self, timeout: Duration) -> anyhow::Result<WorkerEvent> {
        self.events
            .recv_timeout(timeout)
            .context("worker event timeout")
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.commands.send(WorkerCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct ActiveRecording {
    stop: Arc<AtomicBool>,
    join: JoinHandle<anyhow::Result<RecordingOutcome>>,
}

struct RecordingOutcome {
    app_name: String,
    transcript: String,
    duration: String,
}

struct Session {
    options: WorkerOptions,
    machine: DetectorMachine<SystemClock>,
    probe: Box<dyn MeetingProbe>,
    probe_is_platform: bool,
    recording: Option<ActiveRecording>,
    captions: broadcast::Sender<TranscriptEvent>,
    transcript: Arc<Mutex<String>>,
    actions: ActionsFile,
    prompt_app: Option<String>,
    active_app: String,
}

fn run_worker(
    mut options: WorkerOptions,
    commands: &Receiver<WorkerCommand>,
    events: &Sender<WorkerEvent>,
) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("tokio runtime")?;
    let (captions, _) = broadcast::channel(128);
    let transcript = Arc::new(Mutex::new(String::new()));
    let actions = load_actions(&options.paths)?;
    start_server(&runtime, &options, &captions, &transcript, &actions, events);
    ensure_models_on_start(&runtime, &options, events);
    emit_startup(events, &options);
    let (probe, probe_is_platform) = take_probe(&mut options)?;
    let mut session = Session {
        machine: DetectorMachine::new(options.config.detector.clone(), SystemClock),
        probe,
        probe_is_platform,
        recording: None,
        captions,
        transcript,
        actions,
        prompt_app: None,
        active_app: "Manual".into(),
        options,
    };
    let _ = events.send(WorkerEvent::Status(DetectorStatus::Watching));
    let poll = session
        .options
        .config
        .detector
        .poll_interval
        .as_duration()
        .max(Duration::from_millis(50));
    let mut next_poll = Instant::now();
    loop {
        match commands.recv_timeout(Duration::from_millis(40)) {
            Ok(WorkerCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                stop_recording(&runtime, &mut session, events);
                break;
            }
            Ok(command) => handle_command(&runtime, &mut session, command, events),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next_poll {
            poll_detector(&runtime, &mut session, events);
            next_poll = Instant::now() + poll;
        }
        drain_finished_recording(&runtime, &mut session, events);
    }
    Ok(())
}

fn start_server(
    runtime: &tokio::runtime::Runtime,
    options: &WorkerOptions,
    captions: &broadcast::Sender<TranscriptEvent>,
    transcript: &Arc<Mutex<String>>,
    actions: &ActionsFile,
    events: &Sender<WorkerEvent>,
) {
    let state = ApiState {
        captions: captions.clone(),
        asr: options.asr,
        models_dir: options.paths.models_dir.clone(),
        asr_model: options.config.asr.model.clone(),
        asr_language: options.config.asr.language.clone(),
        asr_auto_language: detect_mode(&options.config),
        actions: actions.clone(),
        notes_dir: options.paths.notes_dir.clone(),
        llm_provider: options.config.llm.provider.clone(),
        llm_model: options.config.llm.model.clone(),
        credentials: CredentialStore::new(&options.paths.credentials_dir),
        openai_compat_base_url: options.config.llm.openai_compat_base_url.clone(),
        transcript: Arc::clone(transcript),
    };
    let bind = options.config.server.bind.clone();
    let port = options.port;
    match runtime.block_on(serve(&bind, port, state)) {
        Ok(addr) => {
            let url = format!("ws://{addr}/v1/stream");
            let _ = events.send(WorkerEvent::Server(ServerStatus::Listening { url }));
        }
        Err(err) => {
            let _ = events.send(WorkerEvent::Server(ServerStatus::Failed(err.to_string())));
        }
    }
}

fn emit_startup(events: &Sender<WorkerEvent>, options: &WorkerOptions) {
    let cache = ModelCache::new(&options.paths.models_dir);
    let ready = cache.is_ready(&ModelId::parse(&options.config.asr.model));
    let _ = events.send(WorkerEvent::Models(if ready {
        ModelStatus::Ready
    } else {
        ModelStatus::Missing
    }));
    let store = CredentialStore::new(&options.paths.credentials_dir);
    let chatgpt = match store.load_account() {
        Ok(Some(account)) => ChatGptStatus::SignedIn {
            label: account.email.unwrap_or(account.subject),
        },
        _ => ChatGptStatus::SignedOut,
    };
    let _ = events.send(WorkerEvent::ChatGpt(chatgpt));
    let devices = match options.probe {
        ProbeSource::Platform => list_input_devices(),
        #[cfg(test)]
        ProbeSource::Scripted(_) => Vec::new(),
    };
    let _ = events.send(WorkerEvent::Devices(devices));
}

fn take_probe(options: &mut WorkerOptions) -> anyhow::Result<(Box<dyn MeetingProbe>, bool)> {
    match std::mem::replace(&mut options.probe, ProbeSource::Platform) {
        ProbeSource::Platform => Ok((build_probe(options)?, true)),
        #[cfg(test)]
        ProbeSource::Scripted(scripted) => Ok((Box::new(scripted), false)),
    }
}

fn build_probe(options: &WorkerOptions) -> anyhow::Result<Box<dyn MeetingProbe>> {
    match &options.probe {
        ProbeSource::Platform => {
            let mut catalog = AppCatalog::with_defaults();
            for name in &options.custom_apps {
                catalog.add_custom_meeting_app(MeetingApp::new(name, name, &[name.as_str()]));
            }
            Ok(platform_probe(catalog)?)
        }
        #[cfg(test)]
        ProbeSource::Scripted(_) => {
            // Replaced in `run_worker`; this arm keeps the match exhaustive.
            Ok(Box::new(StaticProbe::new(Vec::new())))
        }
    }
}

fn handle_command(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    command: WorkerCommand,
    events: &Sender<WorkerEvent>,
) {
    match command {
        WorkerCommand::AcceptPrompt => accept_prompt(session, events),
        WorkerCommand::DismissPrompt => {
            session.machine.decline_prompt();
            session.prompt_app = None;
            let _ = events.send(WorkerEvent::Status(DetectorStatus::Watching));
        }
        WorkerCommand::StartRecording => {
            start_session(session, "Manual".into(), events);
        }
        WorkerCommand::StopRecording => stop_recording(runtime, session, events),
        WorkerCommand::RunAction { id } => run_one_action(runtime, session, &id, events),
        WorkerCommand::DownloadModels => download_models(runtime, session, events),
        WorkerCommand::SignInChatGpt => sign_in(runtime, session, events),
        WorkerCommand::SignOutChatGpt => sign_out(session, events),
        WorkerCommand::ApplySettings(patch) => apply_settings(runtime, session, *patch, events),
        WorkerCommand::Shutdown => {}
    }
}

fn accept_prompt(session: &mut Session, events: &Sender<WorkerEvent>) {
    if let Some(MeetingEvent::Started { app_name, .. }) = session.machine.accept_prompt() {
        start_session(session, app_name, events);
    }
}

fn start_session(session: &mut Session, app_name: String, events: &Sender<WorkerEvent>) {
    if session.recording.is_some() {
        return;
    }
    session.active_app.clone_from(&app_name);
    session.prompt_app = None;
    let _ = events.send(WorkerEvent::SessionReset);
    let _ = events.send(WorkerEvent::Status(DetectorStatus::RecordingLiveCc {
        app: app_name.clone(),
    }));
    session.recording = Some(spawn_recording(session, app_name, events.clone()));
}

fn spawn_recording(
    session: &Session,
    app_name: String,
    events: Sender<WorkerEvent>,
) -> ActiveRecording {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let paths = session.options.paths.clone();
    let config = session.options.config.clone();
    let asr = session.options.asr;
    let captions = session.captions.clone();
    let join = thread::spawn(move || {
        record_until_stopped(
            &app_name, &config, &paths, asr, &captions, &events, &stop_flag,
        )
    });
    ActiveRecording { stop, join }
}

fn stop_recording(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    events: &Sender<WorkerEvent>,
) {
    let Some(active) = session.recording.take() else {
        return;
    };
    active.stop.store(true, Ordering::SeqCst);
    match active.join.join() {
        Ok(Ok(outcome)) => finish_outcome(runtime, session, &outcome, events),
        Ok(Err(err)) => {
            let _ = events.send(WorkerEvent::Error(err.to_string()));
        }
        Err(_) => {
            let _ = events.send(WorkerEvent::Error("recording thread panicked".into()));
        }
    }
    let _ = events.send(WorkerEvent::Status(DetectorStatus::Watching));
}

fn drain_finished_recording(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    events: &Sender<WorkerEvent>,
) {
    let finished = session
        .recording
        .as_ref()
        .is_some_and(|active| active.join.is_finished());
    if finished {
        stop_recording(runtime, session, events);
    }
}

fn finish_outcome(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    outcome: &RecordingOutcome,
    events: &Sender<WorkerEvent>,
) {
    runtime.block_on(async {
        *session.transcript.lock().await = outcome.transcript.clone();
    });
    if session.options.auto_run == AutoRun::On {
        run_end_actions(runtime, session, outcome, events);
    }
}

fn poll_detector(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    events: &Sender<WorkerEvent>,
) {
    let observation = match session.probe.observe() {
        Ok(observation) => observation,
        Err(err) => {
            let _ = events.send(WorkerEvent::Notice(format!("detector: {err}")));
            return;
        }
    };
    for event in session.machine.observe(&observation) {
        match event {
            MeetingEvent::Prompt { app_name, .. } => {
                session.prompt_app = Some(app_name.clone());
                let _ = events.send(WorkerEvent::Prompt {
                    app: app_name.clone(),
                });
                let _ = events.send(WorkerEvent::Status(DetectorStatus::MeetingDetected {
                    app: app_name,
                }));
            }
            MeetingEvent::Started { app_name, .. } => start_session(session, app_name, events),
            MeetingEvent::Ended { .. } => stop_recording(runtime, session, events),
            _ => {}
        }
    }
}

fn record_until_stopped(
    app_name: &str,
    config: &AppConfig,
    paths: &GuiPaths,
    asr: AsrBackend,
    captions: &broadcast::Sender<TranscriptEvent>,
    events: &Sender<WorkerEvent>,
    stop: &Arc<AtomicBool>,
) -> anyhow::Result<RecordingOutcome> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let wav_path = paths.recordings_dir.join(format!("{stamp}.wav"));
    let mut recorder = WavRecorder::create(&wav_path)?;
    let started = Instant::now();
    let mut transcriber = open_transcriber(config, paths, asr, &[])?;
    let mut collected = Vec::new();
    if asr == AsrBackend::Mock || config.asr.mock {
        let mut source = LoopTone::new(Arc::clone(stop));
        collected.extend(pump(
            &mut source,
            transcriber.as_mut(),
            &mut recorder,
            captions,
            events,
            stop.as_ref(),
        )?);
    } else {
        let mut source = CpalSource::open(config.audio.device.as_deref()).context("microphone")?;
        collected.extend(pump(
            &mut source,
            transcriber.as_mut(),
            &mut recorder,
            captions,
            events,
            stop.as_ref(),
        )?);
    }
    let _ = recorder.finalize()?;
    let mut transcript = String::new();
    for event in &collected {
        if let TranscriptEvent::Commit { text, .. } = event {
            if !transcript.is_empty() {
                transcript.push(' ');
            }
            transcript.push_str(text);
        }
    }
    Ok(RecordingOutcome {
        app_name: app_name.to_string(),
        transcript,
        duration: format!("{}s", started.elapsed().as_secs()),
    })
}

fn pump(
    source: &mut dyn AudioSource,
    transcriber: &mut dyn Transcriber,
    recorder: &mut WavRecorder,
    captions: &broadcast::Sender<TranscriptEvent>,
    events: &Sender<WorkerEvent>,
    stop: &AtomicBool,
) -> anyhow::Result<Vec<TranscriptEvent>> {
    let mut collected = Vec::new();
    let mut resampler: Option<Resampler> = None;
    let mut chunker = Chunker::new(STREAM_CHUNK_SAMPLES);
    while !stop.load(Ordering::SeqCst) {
        let frame = match source.read_frame() {
            Ok(frame) => frame,
            Err(meetcc_audio::AudioError::Ended | meetcc_audio::AudioError::Timeout) => continue,
            Err(err) => return Err(err.into()),
        };
        let resampler = resampler.get_or_insert_with(|| Resampler::to_tinyasr(frame.sample_rate));
        let mono = resampler.push(&frame);
        recorder.write_f32(&mono)?;
        for chunk in chunker.push(&mono) {
            let produced = transcriber.push(&chunk)?;
            forward_events(&produced, captions, events, &mut collected);
        }
    }
    let rest = chunker.flush();
    if !rest.is_empty() {
        let produced = transcriber.push(&rest)?;
        forward_events(&produced, captions, events, &mut collected);
    }
    let finished = transcriber.finish()?;
    forward_events(&finished, captions, events, &mut collected);
    Ok(collected)
}

fn forward_events(
    produced: &[TranscriptEvent],
    captions: &broadcast::Sender<TranscriptEvent>,
    events: &Sender<WorkerEvent>,
    collected: &mut Vec<TranscriptEvent>,
) {
    for event in produced {
        let _ = captions.send(event.clone());
        let _ = events.send(WorkerEvent::Caption(event.clone()));
        collected.push(event.clone());
    }
}

fn open_transcriber(
    config: &AppConfig,
    paths: &GuiPaths,
    asr: AsrBackend,
    preview: &[f32],
) -> anyhow::Result<Box<dyn Transcriber>> {
    if asr == AsrBackend::Mock || config.asr.mock {
        return Ok(Box::new(MockTranscriber::new()));
    }
    let cache = ModelCache::new(&paths.models_dir);
    let id = ModelId::parse(&config.asr.model);
    let language = config.asr.language.as_deref().unwrap_or("en");
    Ok(Box::new(LiveTinyAsr::open(
        &cache,
        &id,
        language,
        detect_mode(config),
        preview,
    )?))
}

fn detect_mode(config: &AppConfig) -> LanguageDetectMode {
    if config.asr.auto_language {
        LanguageDetectMode::Auto
    } else {
        LanguageDetectMode::Fixed
    }
}

struct LoopTone {
    stop: Arc<AtomicBool>,
}

impl LoopTone {
    fn new(stop: Arc<AtomicBool>) -> Self {
        Self { stop }
    }
}

impl AudioSource for LoopTone {
    fn read_frame(&mut self) -> Result<PcmFrame, meetcc_audio::AudioError> {
        if self.stop.load(Ordering::SeqCst) {
            return Err(meetcc_audio::AudioError::Ended);
        }
        thread::sleep(Duration::from_millis(80));
        Ok(PcmFrame {
            sample_rate: SampleRateHz::HZ_16_000,
            channels: 1,
            samples: synthetic_tone(SampleRateHz::HZ_16_000, 80, 440.0),
        })
    }
}

fn run_one_action(
    runtime: &tokio::runtime::Runtime,
    session: &Session,
    id: &str,
    events: &Sender<WorkerEvent>,
) {
    let _ = events.send(WorkerEvent::Action {
        id: id.to_string(),
        status: ActionRunStatus::Running,
        preview: None,
    });
    let transcript = runtime.block_on(async { session.transcript.lock().await.clone() });
    let ctx = action_context(session, &transcript);
    match build_provider(session) {
        Ok(provider) => match runtime.block_on(run_action(
            &session.actions,
            id,
            &ctx,
            provider.as_ref(),
            &session.options.config.llm.model,
        )) {
            Ok(result) => {
                let _ = events.send(WorkerEvent::Action {
                    id: id.to_string(),
                    status: ActionRunStatus::Done,
                    preview: Some(result.text),
                });
            }
            Err(err) => {
                let _ = events.send(WorkerEvent::Action {
                    id: id.to_string(),
                    status: ActionRunStatus::Failed(err.to_string()),
                    preview: None,
                });
            }
        },
        Err(err) => {
            let _ = events.send(WorkerEvent::Action {
                id: id.to_string(),
                status: ActionRunStatus::Failed(err.to_string()),
                preview: None,
            });
        }
    }
}

fn run_end_actions(
    runtime: &tokio::runtime::Runtime,
    session: &Session,
    outcome: &RecordingOutcome,
    events: &Sender<WorkerEvent>,
) {
    let ctx = ActionContext {
        transcript: outcome.transcript.clone(),
        app: outcome.app_name.clone(),
        date: chrono::Local::now().date_naive().to_string(),
        duration: outcome.duration.clone(),
        language: session
            .options
            .config
            .asr
            .language
            .clone()
            .unwrap_or_else(|| "en".into()),
        notes_dir: session.options.paths.notes_dir.clone(),
    };
    let Ok(provider) = build_provider(session) else {
        let _ = events.send(WorkerEvent::Error("LLM provider is not configured".into()));
        return;
    };
    match runtime.block_on(run_triggered(
        &session.actions,
        ActionTrigger::OnMeetingEnd,
        &ctx,
        provider.as_ref(),
        &session.options.config.llm.model,
    )) {
        Ok(results) => {
            for result in results {
                let _ = events.send(WorkerEvent::Action {
                    id: result.id,
                    status: ActionRunStatus::Done,
                    preview: Some(result.text),
                });
            }
        }
        Err(err) => {
            let _ = events.send(WorkerEvent::Error(err.to_string()));
        }
    }
}

fn action_context(session: &Session, transcript: &str) -> ActionContext {
    ActionContext {
        transcript: transcript.to_string(),
        app: session.active_app.clone(),
        date: chrono::Local::now().date_naive().to_string(),
        duration: "unknown".into(),
        language: session
            .options
            .config
            .asr
            .language
            .clone()
            .unwrap_or_else(|| "en".into()),
        notes_dir: session.options.paths.notes_dir.clone(),
    }
}

fn build_provider(session: &Session) -> anyhow::Result<Box<dyn meetcc_llm::LlmProvider>> {
    let cfg = &session.options.config;
    let store = CredentialStore::new(&session.options.paths.credentials_dir);
    match cfg.llm.provider.as_str() {
        "mock" => Ok(Box::new(MockLlm::new())),
        "openai" => {
            if let Some(key) = session
                .options
                .openai_key
                .as_deref()
                .filter(|key| !key.is_empty())
            {
                Ok(Box::new(OpenAiKeyProvider::new(key, &cfg.llm.model)))
            } else {
                Ok(Box::new(OpenAiKeyProvider::from_env(&cfg.llm.model)?))
            }
        }
        "claude" => {
            if let Some(key) = session
                .options
                .anthropic_key
                .as_deref()
                .filter(|key| !key.is_empty())
            {
                Ok(Box::new(ClaudeApiProvider::new(key, &cfg.llm.model)))
            } else {
                Ok(provider_from_id("claude", &cfg.llm.model, None, &store)?)
            }
        }
        "openai_compat" => Ok(Box::new(OpenAiCompatProvider::new(
            cfg.llm
                .openai_compat_base_url
                .as_deref()
                .unwrap_or("http://127.0.0.1:11434/v1"),
            &cfg.llm.model,
        ))),
        other => Ok(provider_from_id(
            other,
            &cfg.llm.model,
            cfg.llm.openai_compat_base_url.as_deref(),
            &store,
        )?),
    }
}

fn download_models(
    runtime: &tokio::runtime::Runtime,
    session: &Session,
    events: &Sender<WorkerEvent>,
) {
    download_models_for(
        runtime,
        &session.options.paths.models_dir,
        &session.options.config.asr.model,
        events,
    );
}

fn ensure_models_on_start(
    runtime: &tokio::runtime::Runtime,
    options: &WorkerOptions,
    events: &Sender<WorkerEvent>,
) {
    if options.asr == AsrBackend::Mock || options.config.asr.mock {
        return;
    }
    download_models_for(
        runtime,
        &options.paths.models_dir,
        &options.config.asr.model,
        events,
    );
}

fn download_models_for(
    runtime: &tokio::runtime::Runtime,
    models_dir: &std::path::Path,
    model: &str,
    events: &Sender<WorkerEvent>,
) {
    let cache = ModelCache::new(models_dir);
    let id = ModelId::parse(model);
    if cache.is_ready(&id) {
        let _ = events.send(WorkerEvent::Models(ModelStatus::Ready));
        return;
    }
    let _ = events.send(WorkerEvent::Models(ModelStatus::Downloading));
    let _ = events.send(WorkerEvent::Notice(format!(
        "Downloading TinyASR model `{model}`…"
    )));
    match runtime.block_on(cache.ensure(&id)) {
        Ok(()) => {
            let _ = events.send(WorkerEvent::Models(ModelStatus::Ready));
            let _ = events.send(WorkerEvent::Notice(format!(
                "TinyASR model `{model}` is ready"
            )));
        }
        Err(err) => {
            let _ = events.send(WorkerEvent::Models(ModelStatus::Missing));
            let _ = events.send(WorkerEvent::Error(err.to_string()));
        }
    }
}

fn sign_in(runtime: &tokio::runtime::Runtime, session: &Session, events: &Sender<WorkerEvent>) {
    let _ = events.send(WorkerEvent::ChatGpt(ChatGptStatus::SigningIn));
    let store = CredentialStore::new(&session.options.paths.credentials_dir);
    match runtime.block_on(ChatGptOAuth::new(store).sign_in()) {
        Ok(account) => {
            let _ = events.send(WorkerEvent::ChatGpt(ChatGptStatus::SignedIn {
                label: account.email.unwrap_or(account.subject),
            }));
        }
        Err(err) => {
            let _ = events.send(WorkerEvent::ChatGpt(ChatGptStatus::SignedOut));
            let _ = events.send(WorkerEvent::Error(err.to_string()));
        }
    }
}

fn sign_out(session: &Session, events: &Sender<WorkerEvent>) {
    let path = session.options.paths.credentials_dir.join("chatgpt.json");
    let _ = std::fs::remove_file(path);
    let _ = events.send(WorkerEvent::ChatGpt(ChatGptStatus::SignedOut));
}

fn apply_settings(
    runtime: &tokio::runtime::Runtime,
    session: &mut Session,
    patch: SettingsPatch,
    events: &Sender<WorkerEvent>,
) {
    session.options.config.llm.provider = patch.provider;
    session.options.config.llm.model = patch.model;
    session.options.config.llm.openai_compat_base_url = patch.openai_compat_base_url;
    session.options.config.audio.device = patch.device;
    session.options.config.asr.model = patch.asr_model;
    if patch.language == "auto" {
        session.options.config.asr.auto_language = true;
    } else {
        session.options.config.asr.auto_language = false;
        session.options.config.asr.language = Some(patch.language);
    }
    session.options.paths.notes_dir = patch.notes_dir;
    session.options.custom_apps.clone_from(&patch.custom_apps);
    session.options.auto_run = patch.auto_run;
    session.options.openai_key = patch.openai_key;
    session.options.anthropic_key = patch.anthropic_key;
    if let Ok(text) = session.options.config.to_toml() {
        let _ = std::fs::write(&session.options.paths.config_file, text);
    }
    let _ = std::fs::write(
        &session.options.paths.custom_apps_file,
        patch.custom_apps.join("\n"),
    );
    if session.probe_is_platform {
        match build_probe(&session.options) {
            Ok(probe) => session.probe = probe,
            Err(err) => {
                let _ = events.send(WorkerEvent::Notice(format!("detector reload: {err}")));
            }
        }
    }
    let _ = events.send(WorkerEvent::Notice("Settings saved".into()));
    ensure_models_on_start(runtime, &session.options, events);
}

fn load_actions(paths: &GuiPaths) -> anyhow::Result<ActionsFile> {
    let text = if paths.actions_file.exists() {
        std::fs::read_to_string(&paths.actions_file)?
    } else {
        DEFAULT_ACTIONS_TOML.to_string()
    };
    Ok(ActionsFile::from_toml(&text)?)
}

fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|devices| {
            devices
                .filter_map(|device| device.name().ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

/// Build a Zoom hit used by worker tests.
#[cfg(test)]
#[must_use]
pub(crate) fn zoom_hit() -> ProbeHit {
    ProbeHit {
        app_name: "Zoom".into(),
        app_id: meetcc_core::MeetingAppId::new("us.zoom.xos"),
        pid: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        zoom_hit, AsrBackend, GuiPaths, ProbeSource, Worker, WorkerCommand, WorkerEvent,
        WorkerOptions,
    };
    use crate::model::{ActionRunStatus, AutoRun, DetectorStatus, ServerStatus};
    use meetcc_core::{AppConfig, DetectorConfig, DurationMs};
    use meetcc_detector::{Observation, StaticProbe};
    use std::time::Duration;

    fn test_paths(root: &std::path::Path) -> GuiPaths {
        GuiPaths {
            config_file: root.join("config.toml"),
            actions_file: root.join("actions.toml"),
            models_dir: root.join("models"),
            recordings_dir: root.join("recordings"),
            notes_dir: root.join("notes"),
            credentials_dir: root.join("credentials"),
            custom_apps_file: root.join("custom_apps.txt"),
        }
    }

    fn wait_for(worker: &Worker, pred: impl Fn(&WorkerEvent) -> bool) -> WorkerEvent {
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = worker
                .recv_timeout(remaining)
                .expect("worker event before timeout");
            if pred(&event) {
                return event;
            }
        }
    }

    #[test]
    fn worker_emits_prompt_then_captions_after_accept() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = test_paths(dir.path());
        paths.ensure().expect("dirs");
        let mut config = AppConfig::default();
        config.asr.mock = true;
        config.llm.provider = "mock".into();
        config.detector = DetectorConfig {
            poll_interval: DurationMs::from_millis(50),
            debounce: DurationMs::from_millis(50),
            grace: DurationMs::from_millis(50),
            consecutive_miss_threshold: 1,
            auto_start: meetcc_core::AutoStartMode::Prompt,
        };
        let probe = StaticProbe::new(vec![Observation {
            hit: Some(zoom_hit()),
            frontmost: None,
        }]);
        let worker = Worker::start(WorkerOptions {
            paths,
            config,
            asr: AsrBackend::Mock,
            probe: ProbeSource::Scripted(probe),
            port: 0,
            custom_apps: Vec::new(),
            auto_run: AutoRun::On,
            openai_key: None,
            anthropic_key: None,
        })
        .expect("worker starts");

        let _ = wait_for(&worker, |event| {
            matches!(event, WorkerEvent::Server(ServerStatus::Listening { .. }))
        });
        let prompt = wait_for(&worker, |event| matches!(event, WorkerEvent::Prompt { .. }));
        assert!(
            matches!(prompt, WorkerEvent::Prompt { app } if app == "Zoom"),
            "consent prompt names Zoom"
        );
        worker.send(WorkerCommand::AcceptPrompt);
        let _ = wait_for(&worker, |event| {
            matches!(
                event,
                WorkerEvent::Status(DetectorStatus::RecordingLiveCc { .. })
            )
        });
        let caption = wait_for(&worker, |event| {
            matches!(
                event,
                WorkerEvent::Caption(meetcc_core::TranscriptEvent::Commit { .. })
            )
        });
        assert!(
            matches!(
                caption,
                WorkerEvent::Caption(meetcc_core::TranscriptEvent::Commit { .. })
            ),
            "mock ASR commits a caption"
        );
        worker.send(WorkerCommand::StopRecording);
        let action = wait_for(&worker, |event| {
            matches!(
                event,
                WorkerEvent::Action {
                    status: ActionRunStatus::Done,
                    ..
                }
            )
        });
        assert!(
            matches!(
                action,
                WorkerEvent::Action {
                    status: ActionRunStatus::Done,
                    preview: Some(_),
                    ..
                }
            ),
            "auto-run writes mock meeting notes"
        );
    }

    #[test]
    fn dismiss_prompt_returns_to_watching() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = test_paths(dir.path());
        paths.ensure().expect("dirs");
        let mut config = AppConfig::default();
        config.asr.mock = true;
        config.detector.poll_interval = DurationMs::from_millis(50);
        config.detector.debounce = DurationMs::from_millis(50);
        let probe = StaticProbe::new(vec![Observation {
            hit: Some(zoom_hit()),
            frontmost: None,
        }]);
        let worker = Worker::start(WorkerOptions {
            paths,
            config,
            asr: AsrBackend::Mock,
            probe: ProbeSource::Scripted(probe),
            port: 0,
            custom_apps: Vec::new(),
            auto_run: AutoRun::Off,
            openai_key: None,
            anthropic_key: None,
        })
        .expect("worker starts");
        let _ = wait_for(&worker, |event| matches!(event, WorkerEvent::Prompt { .. }));
        worker.send(WorkerCommand::DismissPrompt);
        let status = wait_for(&worker, |event| {
            matches!(event, WorkerEvent::Status(DetectorStatus::Watching))
        });
        assert!(matches!(
            status,
            WorkerEvent::Status(DetectorStatus::Watching)
        ));
    }
}
