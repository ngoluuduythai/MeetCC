//! Execute actions against an [`LlmProvider`].

use std::path::PathBuf;

use meetcc_llm::{CompletionRequest, LlmProvider};

use crate::config::{ActionDef, ActionOutput, ActionTrigger, ActionsFile};
use crate::error::ActionError;
use crate::template::{render_template, TemplateVars};

/// Inputs for one action run.
#[derive(Clone, Debug)]
pub struct ActionContext {
    /// Transcript text.
    pub transcript: String,
    /// Meeting app.
    pub app: String,
    /// Date.
    pub date: String,
    /// Duration.
    pub duration: String,
    /// Language.
    pub language: String,
    /// Folder for markdown files.
    pub notes_dir: PathBuf,
}

/// Result of running one action.
#[derive(Clone, Debug)]
pub struct ActionResult {
    /// Action id.
    pub id: String,
    /// Model output.
    pub text: String,
    /// Written file, if any.
    pub path: Option<PathBuf>,
}

/// Run a single action by id.
///
/// # Errors
///
/// Returns [`ActionError`] when the action is missing, the LLM fails, or output cannot be written.
pub async fn run_action(
    file: &ActionsFile,
    id: &str,
    ctx: &ActionContext,
    provider: &dyn LlmProvider,
    default_model: &str,
) -> Result<ActionResult, ActionError> {
    let action = file
        .get(id)
        .ok_or_else(|| ActionError::UnknownAction(id.into()))?;
    execute(action, ctx, provider, default_model).await
}

/// Run every action matching `trigger`. For `OnKeyword`, `transcript` is scanned.
///
/// # Errors
///
/// Returns [`ActionError`] when any matching action fails.
pub async fn run_triggered(
    file: &ActionsFile,
    trigger: ActionTrigger,
    ctx: &ActionContext,
    provider: &dyn LlmProvider,
    default_model: &str,
) -> Result<Vec<ActionResult>, ActionError> {
    let mut results = Vec::new();
    for action in &file.actions {
        if action.trigger != trigger {
            continue;
        }
        if trigger == ActionTrigger::OnKeyword {
            let Some(keyword) = &action.keyword else {
                continue;
            };
            if !ctx
                .transcript
                .to_ascii_lowercase()
                .contains(&keyword.to_ascii_lowercase())
            {
                continue;
            }
        }
        results.push(execute(action, ctx, provider, default_model).await?);
    }
    Ok(results)
}

async fn execute(
    action: &ActionDef,
    ctx: &ActionContext,
    provider: &dyn LlmProvider,
    default_model: &str,
) -> Result<ActionResult, ActionError> {
    let vars = TemplateVars {
        transcript: ctx.transcript.clone(),
        app: ctx.app.clone(),
        date: ctx.date.clone(),
        duration: ctx.duration.clone(),
        language: ctx.language.clone(),
    };
    let prompt = render_template(&action.prompt, &vars);
    let model = action
        .model
        .clone()
        .unwrap_or_else(|| default_model.to_string());
    let text = provider
        .complete(&CompletionRequest { model, prompt })
        .await
        .map_err(|err| ActionError::Llm(err.to_string()))?;
    let path = write_output(action, ctx, &text).await?;
    Ok(ActionResult {
        id: action.id.clone(),
        text,
        path,
    })
}

async fn write_output(
    action: &ActionDef,
    ctx: &ActionContext,
    text: &str,
) -> Result<Option<PathBuf>, ActionError> {
    match action.output {
        ActionOutput::Stdout => Ok(None),
        ActionOutput::Markdown => {
            tokio::fs::create_dir_all(&ctx.notes_dir)
                .await
                .map_err(|err| ActionError::Output(err.to_string()))?;
            let name = action
                .filename
                .clone()
                .unwrap_or_else(|| format!("{}.md", action.id));
            let path = ctx.notes_dir.join(name);
            tokio::fs::write(&path, text)
                .await
                .map_err(|err| ActionError::Output(err.to_string()))?;
            Ok(Some(path))
        }
        ActionOutput::Webhook => {
            let url = action
                .webhook_url
                .as_deref()
                .ok_or_else(|| ActionError::Output("webhook output requires webhook_url".into()))?;
            reqwest::Client::new()
                .post(url)
                .body(text.to_string())
                .send()
                .await
                .map_err(|err| ActionError::Output(err.to_string()))?
                .error_for_status()
                .map_err(|err| ActionError::Output(err.to_string()))?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{run_action, ActionContext};
    use crate::config::ActionsFile;
    use crate::DEFAULT_ACTIONS_TOML;
    use meetcc_llm::MockLlm;

    #[tokio::test]
    async fn summary_writes_markdown() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = ActionsFile::from_toml(DEFAULT_ACTIONS_TOML).expect("toml");
        let ctx = ActionContext {
            transcript: "Hello from MeetCC mock ASR.".into(),
            app: "Zoom".into(),
            date: "2026-12-28".into(),
            duration: "1m".into(),
            language: "en".into(),
            notes_dir: dir.path().to_path_buf(),
        };
        let result = run_action(&file, "summary", &ctx, &MockLlm::new(), "mock-meeting")
            .await
            .expect("action runs");
        let path = result.path.expect("markdown path");
        let body = std::fs::read_to_string(&path).expect("read notes");
        assert!(
            body.contains("Mock meeting notes"),
            "mock llm output: {body}"
        );
        assert!(path.ends_with("summary.md"));
    }
}
