//! Deterministic LLM used by tests and the smoke-test CLI.

use async_trait::async_trait;

use crate::error::LlmError;
use crate::provider::{CompletionRequest, LlmProvider};

/// Returns a markdown summary derived from the prompt.
#[derive(Clone, Debug, Default)]
pub struct MockLlm;

impl MockLlm {
    /// Create a mock provider.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl LlmProvider for MockLlm {
    fn id(&self) -> &'static str {
        "mock"
    }

    async fn complete(&self, request: &CompletionRequest) -> Result<String, LlmError> {
        tokio::task::yield_now().await;
        let snippet: String = request.prompt.chars().take(240).collect();
        Ok(format!(
            "# Mock meeting notes\n\nProvider: mock\nModel: {}\n\n## Transcript excerpt\n\n{}\n",
            request.model, snippet
        ))
    }
}
