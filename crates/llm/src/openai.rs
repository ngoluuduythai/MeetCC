//! `OpenAI` API key and `OpenAI`-compatible local endpoints (Ollama, etc.).

use async_trait::async_trait;
use serde_json::json;

use crate::error::LlmError;
use crate::provider::{CompletionRequest, LlmProvider, ModelInfo};

/// Official `OpenAI` API using `OPENAI_API_KEY`.
#[derive(Clone, Debug)]
pub struct OpenAiKeyProvider {
    api_key: String,
    model: String,
    http: reqwest::Client,
}

impl OpenAiKeyProvider {
    /// Construct a provider from an explicit API key.
    #[must_use]
    pub fn new(api_key: impl Into<String>, model: &str) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.to_string(),
            http: reqwest::Client::new(),
        }
    }

    /// Read `OPENAI_API_KEY`.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::MissingCredential`] when the variable is unset.
    pub fn from_env(model: &str) -> Result<Self, LlmError> {
        let api_key = std::env::var("OPENAI_API_KEY")
            .map_err(|_| LlmError::MissingCredential("OPENAI_API_KEY".into()))?;
        Ok(Self::new(api_key, model))
    }
}

#[async_trait]
impl LlmProvider for OpenAiKeyProvider {
    fn id(&self) -> &'static str {
        "openai"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        chat_complete(
            &self.http,
            "https://api.openai.com/v1/chat/completions",
            Some(&self.api_key),
            request,
            &self.model,
        )
        .await
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, LlmError> {
        list_openai_models(
            &self.http,
            "https://api.openai.com/v1/models",
            Some(&self.api_key),
        )
        .await
    }
}

/// OpenAI-compatible server such as Ollama.
#[derive(Clone, Debug)]
pub struct OpenAiCompatProvider {
    base_url: String,
    model: String,
    http: reqwest::Client,
}

impl OpenAiCompatProvider {
    /// `base_url` should include `/v1`.
    #[must_use]
    pub fn new(base_url: &str, model: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model: model.to_string(),
            http: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    fn id(&self) -> &'static str {
        "openai_compat"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        let url = format!("{}/chat/completions", self.base_url);
        chat_complete(&self.http, &url, None, request, &self.model).await
    }
}

async fn chat_complete(
    http: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
    request: &CompletionRequest,
    default_model: &str,
) -> Result<String, LlmError> {
    let model = if request.model.is_empty() {
        default_model
    } else {
        request.model.as_str()
    };
    let mut builder = http.post(url).json(&json!({
        "model": model,
        "messages": [{ "role": "user", "content": request.prompt }]
    }));
    if let Some(key) = api_key {
        builder = builder.bearer_auth(key);
    }
    let value: serde_json::Value = builder
        .send()
        .await
        .map_err(|err| LlmError::Http(err.to_string()))?
        .error_for_status()
        .map_err(|err| LlmError::Http(err.to_string()))?
        .json()
        .await
        .map_err(|err| LlmError::Http(err.to_string()))?;
    value
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| LlmError::Http("chat completion missing content".into()))
}

async fn list_openai_models(
    http: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
) -> Result<Vec<ModelInfo>, LlmError> {
    let mut builder = http.get(url);
    if let Some(key) = api_key {
        builder = builder.bearer_auth(key);
    }
    let value: serde_json::Value = builder
        .send()
        .await
        .map_err(|err| LlmError::Http(err.to_string()))?
        .json()
        .await
        .map_err(|err| LlmError::Http(err.to_string()))?;
    let mut models = Vec::new();
    if let Some(items) = value.get("data").and_then(|v| v.as_array()) {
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
