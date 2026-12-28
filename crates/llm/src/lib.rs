//! Pluggable LLM providers for post-caption actions.
//!
//! `ChatGPT` subscription access uses the official Sign in with `ChatGPT` PKCE flow.
//! Claude uses the official Messages API or a local `claude` CLI. Unofficial
//! `Claude.ai` OAuth is intentionally not implemented.

mod chatgpt;
mod claude;
mod error;
mod mock;
mod oauth;
mod openai;
mod provider;
mod store;

pub use chatgpt::ChatGptProvider;
pub use claude::{ClaudeApiProvider, ClaudeCliProvider};
pub use error::LlmError;
pub use mock::MockLlm;
pub use oauth::{
    authorization_url, generate_pkce, random_token, AuthorizationRequest, ChatGptOAuth,
    OAuthTokens, PkcePair, RegistrationKind, AGENT_NAME_HINT, AUTHORIZE_URL, DYNAMIC_CLIENT_ID,
    RESOURCE, SCOPES, TOKEN_URL,
};
pub use openai::{OpenAiCompatProvider, OpenAiKeyProvider};
pub use provider::{CompletionRequest, LlmProvider, ModelInfo};
pub use store::{CredentialStore, StoredAccount};

/// Build a provider from a config id.
///
/// # Errors
///
/// Returns [`LlmError`] when the provider id is unknown or required credentials are missing.
pub fn provider_from_id(
    id: &str,
    model: &str,
    openai_compat_base_url: Option<&str>,
    store: &CredentialStore,
) -> Result<Box<dyn LlmProvider>, LlmError> {
    match id {
        "mock" => Ok(Box::new(MockLlm::new())),
        "openai" => Ok(Box::new(OpenAiKeyProvider::from_env(model)?)),
        "openai_compat" => Ok(Box::new(OpenAiCompatProvider::new(
            openai_compat_base_url.unwrap_or("http://127.0.0.1:11434/v1"),
            model,
        ))),
        "chatgpt" => Ok(Box::new(ChatGptProvider::from_store(store, model)?)),
        "claude" => Ok(Box::new(ClaudeApiProvider::from_env(model)?)),
        "claude_cli" => Ok(Box::new(ClaudeCliProvider::new(model))),
        other => Err(LlmError::UnknownProvider(other.into())),
    }
}
