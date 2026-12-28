//! Declarative post-caption actions loaded from `actions.toml`.

mod config;
mod engine;
mod error;
mod template;

pub use config::{ActionDef, ActionOutput, ActionTrigger, ActionsFile};
pub use engine::{run_action, run_triggered, ActionContext, ActionResult};
pub use error::ActionError;
pub use template::render_template;

/// Default `actions.toml` written by `meetcc init`.
pub const DEFAULT_ACTIONS_TOML: &str = r#"# MeetCC post-caption actions.
# Triggers: on_meeting_end, on_manual, on_keyword
# Variables: {{transcript}} {{app}} {{date}} {{duration}} {{language}}

[[actions]]
id = "summary"
trigger = "on_meeting_end"
prompt = """
Summarize this meeting transcript in Markdown.
App: {{app}}
Date: {{date}}
Duration: {{duration}}
Language: {{language}}

Transcript:
{{transcript}}
"""
output = "markdown"
filename = "summary.md"

[[actions]]
id = "meeting_notes"
trigger = "on_meeting_end"
prompt = """
Write meeting notes with Decisions and Action items.
App: {{app}}
Date: {{date}}
Duration: {{duration}}
Language: {{language}}

Transcript:
{{transcript}}
"""
output = "markdown"
filename = "meeting_notes.md"

[[actions]]
id = "tasks_json"
trigger = "on_manual"
prompt = """
Extract action items as a JSON array of objects with keys owner, task, due.
Transcript:
{{transcript}}
"""
output = "stdout"

[[actions]]
id = "keyword_followup"
trigger = "on_keyword"
keyword = "follow up"
prompt = """
The transcript mentioned a follow-up. List the follow-up items.
{{transcript}}
"""
output = "markdown"
filename = "followups.md"
"#;
