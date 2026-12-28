//! LLM errors.

/// Failures during OAuth, credential I/O, or inference.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LlmError {
    /// Unknown provider id.
    #[error("unknown LLM provider `{0}`")]
    UnknownProvider(String),
    /// Required API key or token is missing.
    #[error("missing credential: {0}")]
    MissingCredential(String),
    /// HTTP or protocol failure.
    #[error("llm http: {0}")]
    Http(String),
    /// OAuth flow failed.
    #[error("oauth: {0}")]
    OAuth(String),
    /// Local credential store failed.
    #[error("credential store: {0}")]
    Store(String),
    /// The `claude` CLI failed.
    #[error("claude cli: {0}")]
    Cli(String),
}
