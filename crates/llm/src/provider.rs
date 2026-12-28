//! Provider trait.

use async_trait::async_trait;

use crate::error::LlmError;

/// One completion request.
#[derive(Clone, Debug)]
pub struct CompletionRequest {
    /// Model slug.
    pub model: String,
    /// User prompt (already templated).
    pub prompt: String,
}

/// Model listing entry.
#[derive(Clone, Debug)]
pub struct ModelInfo {
    /// Slug passed to inference.
    pub slug: String,
    /// Display name.
    pub display_name: String,
}

/// Async LLM backend.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Provider id (`mock`, `chatgpt`, ...).
    fn id(&self) -> &'static str;

    /// Run a completion and return the full text.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError`] when the backend fails.
    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError>;

    /// List models when the backend supports it.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError`] when listing fails.
    async fn list_models(&self) -> Result<Vec<ModelInfo>, LlmError> {
        tokio::task::yield_now().await;
        Ok(Vec::new())
    }
}
