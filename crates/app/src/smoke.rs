//! End-to-end smoke test: synthetic audio → live CC → mock LLM → Markdown notes.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use meetcc_actions::{ActionsFile, DEFAULT_ACTIONS_TOML};
use meetcc_asr::MockTranscriber;
use meetcc_audio::WavRecorder;
use meetcc_core::TranscriptEvent;
use meetcc_llm::CredentialStore;
use tokio::sync::broadcast;

use crate::pipeline::{run_source, synthetic_source};
use crate::server::AppState;

/// Run the smoke test and print a report.
///
/// # Errors
///
/// Returns an error when any stage fails.
pub(crate) async fn run(dir: Option<PathBuf>) -> anyhow::Result<()> {
    let root = dir.unwrap_or_else(|| std::env::temp_dir().join("meetcc-smoke"));
    std::fs::create_dir_all(&root)?;
    let notes_dir = root.join("notes");
    let wav_path = root.join("synthetic.wav");
    std::fs::create_dir_all(&notes_dir)?;

    let (captions, _) = broadcast::channel(64);
    let state = AppState {
        captions: captions.clone(),
        stream_asr: crate::modes::StreamAsr::Mock,
        models_dir: root.join("models"),
        asr_model: "en-ru-uk".into(),
        asr_language: Some("en".into()),
        asr_auto_language: false,
        actions: ActionsFile::from_toml(DEFAULT_ACTIONS_TOML)?,
        notes_dir: notes_dir.clone(),
        llm_provider: "mock".into(),
        llm_model: "mock-meeting".into(),
        credentials: CredentialStore::new(root.join("credentials")),
        openai_compat_base_url: None,
        transcript: std::sync::Arc::new(tokio::sync::Mutex::new(String::new())),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr: SocketAddr = listener.local_addr()?;
    let app = crate::server::router(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut source = synthetic_source();
    let mut transcriber = MockTranscriber::new();
    let mut recorder = WavRecorder::create(&wav_path)?;
    let events = run_source(
        &mut source,
        &mut transcriber,
        Some(&mut recorder),
        Some(&captions),
    )
    .await?;
    recorder.finalize()?;

    println!("CC events:");
    let mut transcript = String::new();
    let mut saw_partial = false;
    let mut saw_commit = false;
    let mut saw_eou = false;
    for event in &events {
        println!("{}", serde_json::to_string(event)?);
        match event {
            TranscriptEvent::Partial { .. } => saw_partial = true,
            TranscriptEvent::Commit { text, .. } => {
                saw_commit = true;
                if !transcript.is_empty() {
                    transcript.push(' ');
                }
                transcript.push_str(text);
            }
            TranscriptEvent::EndOfUtterance { .. } => saw_eou = true,
            TranscriptEvent::Language { .. } | _ => {}
        }
    }
    anyhow::ensure!(saw_partial, "expected a partial caption event");
    anyhow::ensure!(saw_commit, "expected a commit caption event");
    anyhow::ensure!(saw_eou, "expected an eou caption event");

    let ws_events = websocket_roundtrip(addr)
        .await
        .context("websocket stream")?;
    anyhow::ensure!(
        !ws_events.is_empty(),
        "websocket returned no caption events"
    );
    println!("websocket events: {}", ws_events.len());

    let summary_response = post_action(addr, &transcript, "summary").await?;
    println!("summary response: {summary_response}");
    let summary = notes_dir.join("summary.md");
    anyhow::ensure!(summary.is_file(), "summary markdown was not written");
    let notes = std::fs::read_to_string(&summary)?;
    anyhow::ensure!(
        notes.contains("Mock meeting notes"),
        "markdown notes missing mock LLM output"
    );
    println!("wrote {}", summary.display());
    println!("smoke-test ok");
    Ok(())
}

async fn websocket_roundtrip(addr: SocketAddr) -> anyhow::Result<Vec<String>> {
    let url = format!("ws://{addr}/v1/stream");
    let (mut ws, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|err| anyhow::anyhow!(err.to_string()))?;
    let samples = meetcc_audio::synthetic_tone(meetcc_core::SampleRateHz::HZ_16_000, 800, 440.0);
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    ws.send(tokio_tungstenite::tungstenite::Message::Binary(
        bytes.into(),
    ))
    .await?;
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        "{\"type\":\"finish\"}".into(),
    ))
    .await?;
    let mut events = Vec::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(250), ws.next()).await {
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text)))) => {
                events.push(text.to_string());
            }
            Ok(Some(Ok(_))) => {}
            _ => {
                if !events.is_empty() {
                    break;
                }
            }
        }
    }
    Ok(events)
}

async fn post_action(addr: SocketAddr, transcript: &str, action: &str) -> anyhow::Result<String> {
    let client = reqwest::Client::new();
    let response = client
        .post(format!("http://{addr}/v1/actions/run"))
        .json(&serde_json::json!({ "transcript": transcript, "action": action }))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(response)
}
