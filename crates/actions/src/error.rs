//! Action engine errors.

/// Failures while loading or running actions.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ActionError {
    /// `actions.toml` is invalid.
    #[error("invalid actions.toml: {0}")]
    Config(String),
    /// Unknown action id.
    #[error("unknown action `{0}`")]
    UnknownAction(String),
    /// LLM call failed.
    #[error("llm: {0}")]
    Llm(String),
    /// Output write or webhook failed.
    #[error("output: {0}")]
    Output(String),
}
