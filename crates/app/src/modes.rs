//! CLI/config modes that replace bool flags.

/// Which speech backend to run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AsrMode {
    /// Deterministic mock transcriber.
    Mock,
    /// Follow `config.toml` (`asr.mock` or `TinyASR`).
    Configured,
}

impl AsrMode {
    /// True when this mode forces the mock transcriber.
    #[must_use]
    pub(crate) const fn forces_mock(self) -> bool {
        matches!(self, Self::Mock)
    }
}

/// Which LLM backend to run for a manual action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LlmMode {
    /// Deterministic mock provider.
    Mock,
    /// Follow `config.toml`.
    Configured,
}

/// Speech backend used by `ws://…/v1/stream`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamAsr {
    /// Deterministic mock transcriber.
    Mock,
    /// On-device `TinyASR` when models are present.
    TinyAsr,
}
