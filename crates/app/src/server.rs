//! Local HTTP + `WebSocket` API for the caption overlay and browser extension.

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use meetcc_actions::{run_action, run_triggered, ActionContext, ActionTrigger, ActionsFile};
use meetcc_asr::{
    LanguageDetectMode, LiveTinyAsr, MockTranscriber, ModelCache, ModelId, Transcriber,
};
use meetcc_core::TranscriptEvent;
use meetcc_llm::{provider_from_id, CredentialStore, MockLlm};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex};
use tower_http::cors::CorsLayer;

/// Shared daemon state.
#[derive(Clone)]
pub(crate) struct AppState {
    /// Caption broadcast.
    pub(crate) captions: broadcast::Sender<TranscriptEvent>,
    /// Speech backend for extension streams.
    pub(crate) stream_asr: crate::modes::StreamAsr,
    /// Model cache directory.
    pub(crate) models_dir: std::path::PathBuf,
    /// Model family stem.
    pub(crate) asr_model: String,
    /// Optional fixed language.
    pub(crate) asr_language: Option<String>,
    /// Run tinylid before opening a session.
    pub(crate) asr_auto_language: bool,
    /// Actions file.
    pub(crate) actions: ActionsFile,
    /// Notes directory.
    pub(crate) notes_dir: std::path::PathBuf,
    /// Default LLM provider id.
    pub(crate) llm_provider: String,
    /// Default model.
    pub(crate) llm_model: String,
    /// Credential store.
    pub(crate) credentials: CredentialStore,
    /// OpenAI-compat URL.
    pub(crate) openai_compat_base_url: Option<String>,
    /// Last transcript assembled from commits.
    pub(crate) transcript: Arc<Mutex<String>>,
}

/// Bind and serve until the process exits.
///
/// # Errors
///
/// Returns an error when the listener cannot bind.
pub(crate) async fn serve(bind: &str, port: u16, state: AppState) -> anyhow::Result<()> {
    let app = router(state);
    let addr: SocketAddr = format!("{bind}:{port}")
        .parse()
        .with_context(|| format!("invalid bind {bind}:{port}"))?;
    tracing::info!("MeetCC API listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

/// Build the router (used by tests and the daemon).
pub(crate) fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/stream", get(ws_handler))
        .route("/v1/actions/run", post(run_actions))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "service": "meetcc" }))
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sink, mut stream) = socket.split();
    let mut rx = state.captions.subscribe();
    let mut transcriber = stream_transcriber(&state);

    let caption_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let Ok(text) = serde_json::to_string(&event) {
                if sink.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(message)) = stream.next().await {
        match message {
            Message::Binary(bytes) => {
                if let Some(samples) = decode_pcm(&bytes) {
                    let (returned, result) = match tokio::task::spawn_blocking(move || {
                        let result = transcriber.push(&samples);
                        (transcriber, result)
                    })
                    .await
                    {
                        Ok(pair) => pair,
                        Err(err) => {
                            tracing::warn!("asr worker join failed: {err}");
                            break;
                        }
                    };
                    transcriber = returned;
                    match result {
                        Ok(events) => {
                            for event in events {
                                if let TranscriptEvent::Commit { text, .. } = &event {
                                    let mut guard = state.transcript.lock().await;
                                    if !guard.is_empty() {
                                        guard.push(' ');
                                    }
                                    guard.push_str(text);
                                }
                                let _ = state.captions.send(event);
                            }
                        }
                        Err(err) => tracing::warn!("asr push failed: {err}"),
                    }
                }
            }
            Message::Text(text) => {
                if text.contains("\"finish\"") {
                    let (returned, result) = match tokio::task::spawn_blocking(move || {
                        let result = transcriber.finish();
                        (transcriber, result)
                    })
                    .await
                    {
                        Ok(pair) => pair,
                        Err(err) => {
                            tracing::warn!("asr worker join failed: {err}");
                            break;
                        }
                    };
                    transcriber = returned;
                    if let Ok(events) = result {
                        for event in events {
                            let _ = state.captions.send(event);
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    caption_task.abort();
}

fn stream_transcriber(state: &AppState) -> Box<dyn Transcriber> {
    match state.stream_asr {
        crate::modes::StreamAsr::Mock => Box::new(MockTranscriber::new()),
        crate::modes::StreamAsr::TinyAsr => {
            let cache = ModelCache::new(&state.models_dir);
            let id = ModelId::parse(&state.asr_model);
            let language = state.asr_language.as_deref().unwrap_or("en");
            let detect = if state.asr_auto_language {
                LanguageDetectMode::Auto
            } else {
                LanguageDetectMode::Fixed
            };
            match LiveTinyAsr::open(&cache, &id, language, detect, &[]) {
                Ok(engine) => Box::new(engine),
                Err(err) => {
                    tracing::warn!("TinyASR unavailable for /v1/stream ({err}); using mock");
                    Box::new(MockTranscriber::new())
                }
            }
        }
    }
}

fn decode_pcm(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() % 4 == 0 {
        let mut samples = Vec::with_capacity(bytes.len() / 4);
        for chunk in bytes.chunks_exact(4) {
            let array: [u8; 4] = chunk.try_into().ok()?;
            samples.push(f32::from_le_bytes(array));
        }
        return Some(samples);
    }
    if bytes.len() % 2 == 0 {
        let mut samples = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.chunks_exact(2) {
            let array: [u8; 2] = chunk.try_into().ok()?;
            samples.push(meetcc_core::f32_from_i16(i16::from_le_bytes(array)));
        }
        return Some(samples);
    }
    None
}

#[derive(Debug, Deserialize)]
struct RunActionsBody {
    transcript: Option<String>,
    action: Option<String>,
    app: Option<String>,
    language: Option<String>,
    duration: Option<String>,
}

#[derive(Debug, Serialize)]
struct RunActionsResponse {
    results: Vec<ActionResultDto>,
}

#[derive(Debug, Serialize)]
struct ActionResultDto {
    id: String,
    text: String,
    path: Option<String>,
}

async fn run_actions(
    State(state): State<AppState>,
    Json(body): Json<RunActionsBody>,
) -> Result<Json<RunActionsResponse>, (StatusCode, String)> {
    let transcript = if let Some(text) = body.transcript {
        text
    } else {
        state.transcript.lock().await.clone()
    };
    let ctx = ActionContext {
        transcript,
        app: body.app.unwrap_or_else(|| "browser".into()),
        date: chrono::Local::now().date_naive().to_string(),
        duration: body.duration.unwrap_or_else(|| "unknown".into()),
        language: body.language.unwrap_or_else(|| "en".into()),
        notes_dir: state.notes_dir.clone(),
    };
    let provider: Box<dyn meetcc_llm::LlmProvider> = if state.llm_provider == "mock" {
        Box::new(MockLlm::new())
    } else {
        provider_from_id(
            &state.llm_provider,
            &state.llm_model,
            state.openai_compat_base_url.as_deref(),
            &state.credentials,
        )
        .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?
    };

    let results = if let Some(id) = body.action {
        vec![run_action(
            &state.actions,
            &id,
            &ctx,
            provider.as_ref(),
            &state.llm_model,
        )
        .await
        .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?]
    } else {
        run_triggered(
            &state.actions,
            ActionTrigger::OnManual,
            &ctx,
            provider.as_ref(),
            &state.llm_model,
        )
        .await
        .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?
    };

    Ok(Json(RunActionsResponse {
        results: results
            .into_iter()
            .map(|result| ActionResultDto {
                id: result.id,
                text: result.text,
                path: result.path.map(|p| p.display().to_string()),
            })
            .collect(),
    }))
}
