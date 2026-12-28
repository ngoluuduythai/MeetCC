//! Detector loop, consent prompt, recording, captions, and the local API.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use anyhow::Context;
use meetcc_actions::{
    run_triggered, ActionContext, ActionTrigger, ActionsFile, DEFAULT_ACTIONS_TOML,
};
use meetcc_asr::{MockTranscriber, ModelCache, ModelId};
use meetcc_audio::{AudioSource, CpalSource, WavRecorder};
use meetcc_core::{AppConfig, SystemClock, TranscriptEvent};
use meetcc_detector::{platform_probe, AppCatalog, DetectorMachine, MeetingEvent};
use meetcc_llm::{provider_from_id, CredentialStore, MockLlm};
use std::io::IsTerminal;
use tokio::sync::{broadcast, mpsc, Mutex};

use crate::paths::AppPaths;
use crate::pipeline::{build_transcriber, hound_read, run_source_until};
use crate::server::{serve, AppState};

/// Run the daemon until Ctrl+C.
///
/// # Errors
///
/// Returns an error when the server or detector cannot start.
pub(crate) async fn run(asr_mode: crate::modes::AsrMode, port: Option<u16>) -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    paths.ensure_dirs()?;
    let mut cfg = paths.load_config()?;
    if asr_mode.forces_mock() {
        cfg.asr.mock = true;
    }
    if let Some(port) = port {
        cfg.server.port = port;
    }
    if !cfg.asr.mock {
        ensure_models(&paths, &cfg).await?;
    }

    let actions = load_actions(&paths)?;
    let (captions, _) = broadcast::channel(128);
    let state = AppState {
        captions: captions.clone(),
        stream_asr: if cfg.asr.mock {
            crate::modes::StreamAsr::Mock
        } else {
            crate::modes::StreamAsr::TinyAsr
        },
        models_dir: paths.models_dir.clone(),
        asr_model: cfg.asr.model.clone(),
        asr_language: cfg.asr.language.clone(),
        asr_auto_language: cfg.asr.auto_language,
        actions: actions.clone(),
        notes_dir: paths.notes_dir.clone(),
        llm_provider: cfg.llm.provider.clone(),
        llm_model: cfg.llm.model.clone(),
        credentials: CredentialStore::new(&paths.credentials_dir),
        openai_compat_base_url: cfg.llm.openai_compat_base_url.clone(),
        transcript: Arc::new(Mutex::new(String::new())),
    };

    let bind = cfg.server.bind.clone();
    let port = cfg.server.port;
    tokio::spawn(async move {
        if let Err(err) = serve(&bind, port, state).await {
            tracing::error!("api server stopped: {err}");
        }
    });

    println!(
        "MeetCC daemon on http://{}:{}  (consent-first meeting detection)",
        cfg.server.bind, cfg.server.port
    );
    detector_loop(cfg, paths, actions, captions).await
}

async fn ensure_models(paths: &AppPaths, cfg: &AppConfig) -> anyhow::Result<()> {
    let cache = ModelCache::new(&paths.models_dir);
    let id = ModelId::parse(&cfg.asr.model);
    if cache.is_ready(&id) {
        return Ok(());
    }
    println!(
        "TinyASR model `{}` is not in the cache; downloading…",
        id.as_str()
    );
    cache
        .ensure(&id)
        .await
        .with_context(|| format!("download TinyASR model `{}`", id.as_str()))?;
    println!("TinyASR model `{}` is ready.", id.as_str());
    Ok(())
}

/// Print one probe observation.
///
/// # Errors
///
/// Returns an error when the platform probe fails.
pub(crate) fn detect_once() -> anyhow::Result<()> {
    let mut probe = platform_probe(AppCatalog::with_defaults())?;
    let obs = probe.observe()?;
    println!("{}", serde_json::to_string_pretty(&obs_json(&obs))?);
    Ok(())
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

async fn detector_loop(
    cfg: AppConfig,
    paths: AppPaths,
    actions: ActionsFile,
    captions: broadcast::Sender<TranscriptEvent>,
) -> anyhow::Result<()> {
    let mut probe = platform_probe(AppCatalog::with_defaults())?;
    let mut machine = DetectorMachine::new(cfg.detector.clone(), SystemClock);
    let poll = cfg.detector.poll_interval.as_duration();
    let (accept_tx, mut accept_rx) = mpsc::channel::<()>(1);
    let mut recording: Option<ActiveRecording> = None;

    loop {
        tokio::select! {
            () = async {
                let _ = tokio::signal::ctrl_c().await;
            } => {
                println!("shutting down");
                break;
            }
            Some(()) = accept_rx.recv() => {
                if let Some(started) = machine.accept_prompt() {
                    handle_event(
                        &started,
                        &cfg,
                        &paths,
                        &captions,
                        &mut recording,
                    );
                }
            }
            () = tokio::time::sleep(poll) => {
                let obs = match probe.observe() {
                    Ok(obs) => obs,
                    Err(err) => {
                        tracing::warn!("probe failed: {err}");
                        continue;
                    }
                };
                for event in machine.observe(&obs) {
                    if matches!(event, MeetingEvent::Ended { .. }) {
                        finish_recording(&mut recording, &cfg, &paths, &actions).await?;
                    }
                    handle_event(
                        &event,
                        &cfg,
                        &paths,
                        &captions,
                        &mut recording,
                    );
                    if matches!(event, MeetingEvent::Prompt { .. })
                        && std::io::stdin().is_terminal()
                    {
                        let tx = accept_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let mut line = String::new();
                            let _ = std::io::stdin().read_line(&mut line);
                            let _ = tx.blocking_send(());
                        });
                    }
                }
            }
        }
    }
    finish_recording(&mut recording, &cfg, &paths, &actions).await?;
    Ok(())
}

fn handle_event(
    event: &MeetingEvent,
    cfg: &AppConfig,
    paths: &AppPaths,
    captions: &broadcast::Sender<TranscriptEvent>,
    recording: &mut Option<ActiveRecording>,
) {
    match event {
        MeetingEvent::Prompt { app_name, .. } => {
            println!("Meeting detected — start recording & CC? [{app_name}]");
            println!("Press Enter to start recording, or wait to skip. Set detector.auto_start = \"automatic\" to skip the prompt.");
        }
        MeetingEvent::Started { app_name, .. } => {
            println!("Recording & CC started for {app_name}");
            if recording.is_none() {
                *recording = Some(start_recording(
                    app_name.clone(),
                    cfg.clone(),
                    paths.clone(),
                    captions.clone(),
                ));
            }
        }
        MeetingEvent::Ended { app_name, .. } => {
            println!("Meeting ended: {app_name}");
        }
        _ => {}
    }
}

fn start_recording(
    app_name: String,
    cfg: AppConfig,
    paths: AppPaths,
    captions: broadcast::Sender<TranscriptEvent>,
) -> ActiveRecording {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let join = std::thread::spawn(move || {
        record_until_stopped(&app_name, &cfg, &paths, &captions, &stop_flag)
    });
    ActiveRecording { stop, join }
}

async fn finish_recording(
    recording: &mut Option<ActiveRecording>,
    cfg: &AppConfig,
    paths: &AppPaths,
    actions: &ActionsFile,
) -> anyhow::Result<()> {
    let Some(active) = recording.take() else {
        return Ok(());
    };
    active.stop.store(true, Ordering::SeqCst);
    let outcome = tokio::task::spawn_blocking(move || {
        active
            .join
            .join()
            .map_err(|_| anyhow::anyhow!("recording thread panicked"))?
    })
    .await
    .context("join recording task")??;
    run_end_actions(
        &outcome.app_name,
        &outcome.transcript,
        &outcome.duration,
        cfg,
        paths,
        actions,
    )
    .await
}

fn record_until_stopped(
    app_name: &str,
    cfg: &AppConfig,
    paths: &AppPaths,
    captions: &broadcast::Sender<TranscriptEvent>,
    stop: &AtomicBool,
) -> anyhow::Result<RecordingOutcome> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let wav_path = paths.recordings_dir.join(format!("{stamp}.wav"));
    let mut recorder = WavRecorder::create(&wav_path)?;
    let started = std::time::Instant::now();

    let mut events = if cfg.asr.mock {
        let mut source = crate::pipeline::synthetic_source();
        let mut transcriber = MockTranscriber::new();
        run_source_until(
            &mut source,
            &mut transcriber,
            Some(&mut recorder),
            Some(captions),
            Some(stop),
        )?
    } else {
        let mut source = CpalSource::open(cfg.audio.device.as_deref()).context("microphone")?;
        let preview_frame = loop {
            if stop.load(Ordering::SeqCst) {
                recorder.finalize()?;
                return Ok(RecordingOutcome {
                    app_name: app_name.to_string(),
                    transcript: String::new(),
                    duration: format!("{}s", started.elapsed().as_secs()),
                });
            }
            match source.read_frame() {
                Ok(frame) => break frame,
                Err(meetcc_audio::AudioError::Timeout) => {}
                Err(err) => return Err(err.into()),
            }
        };
        let mut resampler = meetcc_audio::Resampler::to_tinyasr(preview_frame.sample_rate);
        let preview = resampler.push(&preview_frame);
        let mut transcriber =
            build_transcriber(cfg, paths, crate::modes::AsrMode::Configured, &preview)?;
        recorder.write_f32(&preview)?;
        let mut collected = transcriber.push(&preview)?;
        for event in &collected {
            let _ = captions.send(event.clone());
        }
        collected.extend(run_source_until(
            &mut source,
            transcriber.as_mut(),
            Some(&mut recorder),
            Some(captions),
            Some(stop),
        )?);
        collected
    };
    let written = recorder.finalize()?;
    if cfg.asr.second_pass && !cfg.asr.mock {
        if let Ok(samples) = hound_read(&written) {
            let mut transcriber =
                build_transcriber(cfg, paths, crate::modes::AsrMode::Configured, &samples)?;
            events.extend(transcriber.second_pass(&samples)?);
        }
    }

    let mut transcript = String::new();
    for event in &events {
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

async fn run_end_actions(
    app_name: &str,
    transcript: &str,
    duration: &str,
    cfg: &AppConfig,
    paths: &AppPaths,
    actions: &ActionsFile,
) -> anyhow::Result<()> {
    let store = CredentialStore::new(&paths.credentials_dir);
    let provider: Box<dyn meetcc_llm::LlmProvider> = if cfg.llm.provider == "mock" {
        Box::new(MockLlm::new())
    } else {
        provider_from_id(
            &cfg.llm.provider,
            &cfg.llm.model,
            cfg.llm.openai_compat_base_url.as_deref(),
            &store,
        )?
    };
    let ctx = ActionContext {
        transcript: transcript.to_string(),
        app: app_name.to_string(),
        date: chrono::Local::now().date_naive().to_string(),
        duration: duration.to_string(),
        language: cfg.asr.language.clone().unwrap_or_else(|| "en".into()),
        notes_dir: paths.notes_dir.clone(),
    };
    let results = run_triggered(
        actions,
        ActionTrigger::OnMeetingEnd,
        &ctx,
        provider.as_ref(),
        &cfg.llm.model,
    )
    .await?;
    for result in results {
        if let Some(path) = result.path {
            println!("wrote {}", path.display());
        }
    }
    Ok(())
}

fn load_actions(paths: &AppPaths) -> anyhow::Result<ActionsFile> {
    let text = if paths.actions_file.exists() {
        std::fs::read_to_string(&paths.actions_file)?
    } else {
        DEFAULT_ACTIONS_TOML.to_string()
    };
    Ok(ActionsFile::from_toml(&text)?)
}

fn obs_json(obs: &meetcc_detector::Observation) -> serde_json::Value {
    serde_json::json!({
        "hit": obs.hit.as_ref().map(|hit| serde_json::json!({
            "app_name": hit.app_name,
            "app_id": hit.app_id.as_str(),
            "pid": hit.pid.map(meetcc_core::Pid::get),
        })),
        "frontmost": obs.frontmost.as_ref().map(|app| serde_json::json!({
            "name": app.name,
            "id": app.id.as_str(),
        })),
    })
}
