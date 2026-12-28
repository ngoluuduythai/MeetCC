//! `ChatGPT` plan usage via the public Responses API (`store: false`, `stream: true`).

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::json;

use crate::error::LlmError;
use crate::oauth::ChatGptOAuth;
use crate::provider::{CompletionRequest, LlmProvider, ModelInfo};
use crate::store::CredentialStore;

/// Inference using a stored `ChatGPT` OAuth access token.
#[derive(Clone, Debug)]
pub struct ChatGptProvider {
    store: CredentialStore,
    model: String,
    http: reqwest::Client,
}

impl ChatGptProvider {
    /// Load the saved account.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::MissingCredential`] when the user has not signed in.
    pub fn from_store(store: &CredentialStore, model: &str) -> Result<Self, LlmError> {
        if store.load_account()?.is_none() {
            return Err(LlmError::MissingCredential(
                "run `meetcc auth chatgpt` first".into(),
            ));
        }
        Ok(Self {
            store: store.clone(),
            model: model.to_string(),
            http: reqwest::Client::new(),
        })
    }

    fn access_token(&self) -> Result<String, LlmError> {
        let account = self
            .store
            .load_account()?
            .ok_or_else(|| LlmError::MissingCredential("ChatGPT account".into()))?;
        Ok(account.access_token)
    }
}

#[async_trait]
impl LlmProvider for ChatGptProvider {
    fn id(&self) -> &'static str {
        "chatgpt"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        let token = self.access_token()?;
        let model = if request.model.is_empty() {
            self.model.as_str()
        } else {
            request.model.as_str()
        };
        let body = json!({
            "model": model,
            "input": [{ "role": "user", "content": request.prompt }],
            "store": false,
            "stream": true
        });
        let response = self
            .http
            .post("https://api.openai.com/v1/responses")
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .map_err(|err| LlmError::Http(err.to_string()))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            refresh_if_needed(&self.store).await?;
            return self.complete(request).await;
        }
        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(LlmError::Http(format!("{status}: {text}")));
        }
        drain_sse(response).await
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, LlmError> {
        let token = self.access_token()?;
        let value: serde_json::Value = self
            .http
            .get("https://api.openai.com/v1/models")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| LlmError::Http(err.to_string()))?
            .json()
            .await
            .map_err(|err| LlmError::Http(err.to_string()))?;
        let mut models = Vec::new();
        if let Some(items) = value.get("models").and_then(|v| v.as_array()) {
            for item in items {
                let visibility = item
                    .get("visibility")
                    .and_then(|v| v.as_str())
                    .unwrap_or("list");
                if visibility != "list" {
                    continue;
                }
                let slug = item
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let display_name = item
                    .get("display_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&slug)
                    .to_string();
                if !slug.is_empty() {
                    models.push(ModelInfo { slug, display_name });
                }
            }
        } else if let Some(items) = value.get("data").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    models.push(ModelInfo {
                        slug: id.to_string(),
                        display_name: id.to_string(),
                    });
                }
            }
        }
        Ok(models)
    }
}

async fn drain_sse(response: reqwest::Response) -> Result<String, LlmError> {
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut output = String::new();
    let mut completed = false;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| LlmError::Http(err.to_string()))?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(idx) = buffer.find('\n') {
            let line = buffer[..idx].trim_end_matches('\r').to_string();
            buffer.drain(..=idx);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                let event: serde_json::Value =
                    serde_json::from_str(data).map_err(|err| LlmError::Http(err.to_string()))?;
                match event.get("type").and_then(|v| v.as_str()) {
                    Some("response.output_text.delta") => {
                        if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                            output.push_str(delta);
                        }
                    }
                    Some("response.failed") => {
                        let code = event
                            .pointer("/response/error/code")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown_error");
                        return Err(LlmError::Http(format!("response.failed: {code}")));
                    }
                    Some("response.completed") => completed = true,
                    Some("response.incomplete") => {
                        return Err(LlmError::Http("response.incomplete".into()));
                    }
                    _ => {}
                }
            }
        }
    }
    if !completed {
        return Err(LlmError::Http(
            "stream ended without response.completed".into(),
        ));
    }
    Ok(output)
}

/// Refresh helper used by the CLI when a request fails with 401.
///
/// # Errors
///
/// Returns [`LlmError`] when no refresh token is stored or refresh fails.
pub(crate) async fn refresh_if_needed(store: &CredentialStore) -> Result<(), LlmError> {
    let account = store
        .load_account()?
        .ok_or_else(|| LlmError::MissingCredential("ChatGPT account".into()))?;
    let refresh = account
        .refresh_token
        .ok_or_else(|| LlmError::MissingCredential("refresh_token".into()))?;
    ChatGptOAuth::new(store.clone())
        .refresh(&account.client_id, &refresh)
        .await?;
    Ok(())
}
