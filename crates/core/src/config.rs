//! On-disk configuration schema (`config.toml`).

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::DurationMs;

/// Whether a detected meeting starts recording immediately or asks first.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AutoStartMode {
    /// Emit a consent prompt; do not record until the user accepts.
    #[default]
    Prompt,
    /// Start recording and captions as soon as a meeting is confirmed.
    Automatic,
}

/// Detector timing and consent settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DetectorConfig {
    /// How often platform backends are polled.
    pub poll_interval: DurationMs,
    /// Time a candidate meeting must remain visible before it is confirmed.
    pub debounce: DurationMs,
    /// Time after the last positive observation before a meeting may end.
    pub grace: DurationMs,
    /// Consecutive negative polls required, together with grace, to end a meeting.
    pub consecutive_miss_threshold: u32,
    /// Consent vs auto-start.
    pub auto_start: AutoStartMode,
}

impl Default for DetectorConfig {
    fn default() -> Self {
        Self {
            poll_interval: DurationMs::from_millis(1_000),
            debounce: DurationMs::from_millis(1_500),
            grace: DurationMs::from_millis(8_000),
            consecutive_miss_threshold: 3,
            auto_start: AutoStartMode::Prompt,
        }
    }
}

/// Audio capture settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioConfig {
    /// Optional input device name substring.
    pub device: Option<String>,
    /// Directory for WAV recordings.
    pub recordings_dir: Option<String>,
}

/// ASR model selection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AsrConfig {
    /// `HuggingFace` model family file stem, e.g. `en-ru-uk` or `vi`.
    pub model: String,
    /// When true, run tinylid before opening a session.
    pub auto_language: bool,
    /// Optional fixed language when auto detection is off.
    pub language: Option<String>,
    /// Run a second-pass `Transcription` after recording ends.
    pub second_pass: bool,
    /// Use the deterministic mock transcriber (CI / smoke tests).
    pub mock: bool,
}

impl Default for AsrConfig {
    fn default() -> Self {
        Self {
            model: "en-ru-uk".into(),
            auto_language: true,
            language: Some("en".into()),
            second_pass: true,
            mock: false,
        }
    }
}

/// Default LLM provider settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LlmConfig {
    /// Provider id: `mock`, `chatgpt`, `openai`, `openai_compat`, `claude`, `claude_cli`.
    pub provider: String,
    /// Model slug.
    pub model: String,
    /// OpenAI-compatible base URL (Ollama: `http://127.0.0.1:11434/v1`).
    pub openai_compat_base_url: Option<String>,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: "mock".into(),
            model: "mock-meeting".into(),
            openai_compat_base_url: Some("http://127.0.0.1:11434/v1".into()),
        }
    }
}

/// Local HTTP/`WebSocket` server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Bind address. Loopback only by default.
    pub bind: String,
    /// TCP port.
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port: 17_890,
        }
    }
}

/// Hint stored in config pointing at `actions.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActionsFileHint {
    /// Path to the actions file; empty means the default next to config.toml.
    pub path: Option<String>,
}

/// Root `config.toml` document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    /// Meeting detector.
    #[serde(default)]
    pub detector: DetectorConfig,
    /// Audio capture.
    #[serde(default)]
    pub audio: AudioConfig,
    /// Speech recognition.
    #[serde(default)]
    pub asr: AsrConfig,
    /// LLM defaults.
    #[serde(default)]
    pub llm: LlmConfig,
    /// Local API server.
    #[serde(default)]
    pub server: ServerConfig,
    /// Actions file location.
    #[serde(default)]
    pub actions: ActionsFileHint,
}

impl AppConfig {
    /// Parse TOML text.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidConfig`] when the document is not valid TOML for this schema.
    pub fn from_toml(text: &str) -> Result<Self, CoreError> {
        toml::from_str(text).map_err(|err| CoreError::InvalidConfig(err.to_string()))
    }

    /// Serialize to pretty TOML.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidConfig`] when serialization fails.
    pub fn to_toml(&self) -> Result<String, CoreError> {
        toml::to_string_pretty(self).map_err(|err| CoreError::InvalidConfig(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, AutoStartMode};

    #[test]
    fn default_config_round_trips_toml() {
        let cfg = AppConfig::default();
        let text = cfg.to_toml().expect("default config serializes");
        let parsed = AppConfig::from_toml(&text).expect("serialized config parses");
        assert_eq!(parsed.detector.auto_start, AutoStartMode::Prompt);
        assert_eq!(parsed.server.port, 17_890);
        assert_eq!(parsed.asr.model, "en-ru-uk");
    }
}
