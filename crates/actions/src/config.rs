//! `actions.toml` schema.

use serde::{Deserialize, Serialize};

use crate::error::ActionError;

/// When an action runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ActionTrigger {
    /// After a meeting ends.
    OnMeetingEnd,
    /// Explicit `meetcc actions run` or `POST /v1/actions/run`.
    OnManual,
    /// When the transcript contains `keyword`.
    OnKeyword,
}

/// Where the model output goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ActionOutput {
    /// Write a Markdown (or text) file into the notes folder.
    Markdown,
    /// Print to stdout (library callers receive the text).
    Stdout,
    /// HTTP POST the text to `webhook_url`.
    Webhook,
}

/// One user-defined action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionDef {
    /// Stable id (`summary`, `meeting_notes`, ...).
    pub id: String,
    /// Trigger.
    pub trigger: ActionTrigger,
    /// Prompt template.
    pub prompt: String,
    /// Optional provider override.
    pub provider: Option<String>,
    /// Optional model override.
    pub model: Option<String>,
    /// Output kind.
    pub output: ActionOutput,
    /// File name for markdown output.
    pub filename: Option<String>,
    /// Keyword for `on_keyword`.
    pub keyword: Option<String>,
    /// Webhook URL.
    pub webhook_url: Option<String>,
}

/// Root document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionsFile {
    /// Configured actions.
    #[serde(default)]
    pub actions: Vec<ActionDef>,
}

impl ActionsFile {
    /// Parse TOML.
    ///
    /// # Errors
    ///
    /// Returns [`ActionError::Config`] when the document is invalid.
    pub fn from_toml(text: &str) -> Result<Self, ActionError> {
        toml::from_str(text).map_err(|err| ActionError::Config(err.to_string()))
    }

    /// Find an action by id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ActionDef> {
        self.actions.iter().find(|action| action.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::{ActionOutput, ActionTrigger, ActionsFile};
    use crate::DEFAULT_ACTIONS_TOML;

    #[test]
    fn default_actions_include_summary_notes_and_tasks() {
        let file = ActionsFile::from_toml(DEFAULT_ACTIONS_TOML).expect("default toml parses");
        assert!(file.get("summary").is_some(), "summary action");
        assert!(file.get("meeting_notes").is_some(), "meeting_notes action");
        assert!(file.get("tasks_json").is_some(), "tasks_json action");
        let summary = file.get("summary").expect("summary");
        assert_eq!(summary.trigger, ActionTrigger::OnMeetingEnd);
        assert_eq!(summary.output, ActionOutput::Markdown);
    }
}
