//! Official Anthropic Messages API and optional local `claude` CLI.
//!
//! `Claude.ai` subscription OAuth is not implemented: Anthropic prohibits
//! third-party apps from offering `Claude.ai` OAuth.

use async_trait::async_trait;
use serde_json::json;
use tokio::process::Command;

use crate::error::LlmError;
use crate::provider::{CompletionRequest, LlmProvider};

/// Anthropic Messages API (`x-api-key`).
#[derive(Clone, Debug)]
pub struct ClaudeApiProvider {
    api_key: String,
    model: String,
    http: reqwest::Client,
}

impl ClaudeApiProvider {
    /// Construct a provider from an explicit API key.
    #[must_use]
    pub fn new(api_key: impl Into<String>, model: &str) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.to_string(),
            http: reqwest::Client::new(),
        }
    }

    /// Read `ANTHROPIC_API_KEY`.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::MissingCredential`] when the variable is unset.
    pub fn from_env(model: &str) -> Result<Self, LlmError> {
        let api_key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| LlmError::MissingCredential("ANTHROPIC_API_KEY".into()))?;
        Ok(Self::new(api_key, model))
    }
}

#[async_trait]
impl LlmProvider for ClaudeApiProvider {
    fn id(&self) -> &'static str {
        "claude"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        let model = if request.model.is_empty() {
            self.model.as_str()
        } else {
            request.model.as_str()
        };
        let value: serde_json::Value = self
            .http
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": model,
                "max_tokens": 4096,
                "messages": [{ "role": "user", "content": request.prompt }]
            }))
            .send()
            .await
            .map_err(|err| LlmError::Http(err.to_string()))?
            .error_for_status()
            .map_err(|err| LlmError::Http(err.to_string()))?
            .json()
            .await
            .map_err(|err| LlmError::Http(err.to_string()))?;
        value
            .pointer("/content/0/text")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned)
            .ok_or_else(|| LlmError::Http("Claude response missing text".into()))
    }
}

/// Runs the locally installed official `claude` CLI (`claude -p`).
#[derive(Clone, Debug)]
pub struct ClaudeCliProvider {
    model: String,
}

impl ClaudeCliProvider {
    /// Create a CLI provider.
    #[must_use]
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
        }
    }
}

#[async_trait]
impl LlmProvider for ClaudeCliProvider {
    fn id(&self) -> &'static str {
        "claude_cli"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        let model = if request.model.is_empty() {
            self.model.as_str()
        } else {
            request.model.as_str()
        };
        let mut command = Command::new("claude");
        command.arg("-p").arg(&request.prompt);
        if !model.is_empty() && model != "claude_cli" {
            command.arg("--model").arg(model);
        }
        let output = command
            .output()
            .await
            .map_err(|err| LlmError::Cli(err.to_string()))?;
        if !output.status.success() {
            return Err(LlmError::Cli(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ));
        }
        String::from_utf8(output.stdout).map_err(|err| LlmError::Cli(err.to_string()))
    }
}
