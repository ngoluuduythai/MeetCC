//! Pure UI state, validation, and formatting. Safe to unit-test without a display.

use std::path::{Path, PathBuf};

use meetcc_core::TranscriptEvent;

/// Detector / recording status shown in the top banner.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum DetectorStatus {
    /// App started; detector has not reported yet.
    Idle,
    /// Polling for meeting apps.
    Watching,
    /// Consent prompt is waiting for Start or Dismiss.
    MeetingDetected {
        /// Application display name.
        app: String,
    },
    /// Microphone capture and live captions are running.
    RecordingLiveCc {
        /// Application display name, or `Manual` for a user-started session.
        app: String,
    },
}

impl DetectorStatus {
    /// Short label for the status pill.
    #[must_use]
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Idle => "Idle".into(),
            Self::Watching => "Watching".into(),
            Self::MeetingDetected { app } => format!("Meeting detected: {app}"),
            Self::RecordingLiveCc { app } => format!("Recording + Live CC · {app}"),
        }
    }
}

/// One rendered caption line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CaptionLine {
    /// Seconds from session start when known.
    pub(crate) at: Option<f32>,
    /// Committed vs in-progress.
    pub(crate) kind: CaptionKind,
    /// Caption text.
    pub(crate) text: String,
    /// Language code when known.
    pub(crate) language: Option<String>,
}

/// Whether a caption line is final.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum CaptionKind {
    /// Stable `commit` text.
    Commit,
    /// Dimmed in-progress `partial` text.
    Partial,
}

/// Auto-scroll behavior for the live transcript.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum AutoScroll {
    /// Keep the latest caption in view.
    On,
    /// Leave the scroll position alone.
    Off,
}

/// Whether meeting-end should run `on_meeting_end` actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum AutoRun {
    /// Run configured end-of-meeting actions.
    On,
    /// Wait for a manual Run click.
    Off,
}

/// Live status of one configured action.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum ActionRunStatus {
    /// Not started.
    Idle,
    /// LLM call in flight.
    Running,
    /// Finished successfully.
    Done,
    /// Failed with a message.
    Failed(String),
}

/// One action row in the output panel.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ActionRow {
    /// Action id from `actions.toml`.
    pub(crate) id: String,
    /// Trigger label.
    pub(crate) trigger: String,
    /// Current run status.
    pub(crate) status: ActionRunStatus,
}

/// `ChatGPT` sign-in state.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum ChatGptStatus {
    /// No stored account.
    SignedOut,
    /// Browser OAuth in progress.
    SigningIn,
    /// Tokens are stored locally.
    SignedIn {
        /// Account email or subject.
        label: String,
    },
}

/// `TinyASR` model cache state.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum ModelStatus {
    /// Files are missing.
    Missing,
    /// Download in progress.
    Downloading,
    /// ASR, VAD, and LID files are present.
    Ready,
}

/// Local API server state.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum ServerStatus {
    /// Bind has not completed.
    Starting,
    /// Listening on the advertised URL.
    Listening {
        /// `ws://127.0.0.1:<port>/v1/stream`.
        url: String,
    },
    /// Bind failed.
    Failed(String),
}

/// Language choices shown in the CC panel.
pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("en", "English"),
    ("vi", "Vietnamese"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
];

/// LLM provider ids shown in Settings.
pub(crate) const PROVIDERS: &[(&str, &str)] = &[
    ("chatgpt", "ChatGPT subscription"),
    ("claude", "Claude API key"),
    ("claude_cli", "Claude CLI"),
    ("openai", "OpenAI API key"),
    ("openai_compat", "Ollama / OpenAI-compatible"),
    ("mock", "Mock (tests)"),
];

/// Consent banner copy.
#[must_use]
pub(crate) fn consent_prompt(app: &str) -> String {
    format!("Meeting detected in {app} — Start recording & CC?")
}

/// Format a caption timestamp as `m:ss`.
#[must_use]
pub(crate) fn format_timestamp(seconds: f32) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor()
    } else {
        0.0
    };
    let whole = duration_secs(total);
    format!("{}:{:02}", whole / 60, whole % 60)
}

fn duration_secs(seconds: f32) -> u64 {
    if seconds <= 0.0 {
        0
    } else if seconds >= 86_400.0 {
        86_400
    } else {
        // SAFETY-free conversion: value is finite and within u64 range after clamp.
        format!("{seconds:.0}").parse().unwrap_or(0)
    }
}

/// Validate a custom meeting-app name.
///
/// # Errors
///
/// Returns a message when the name is empty or longer than 64 characters.
pub(crate) fn validate_custom_app(name: &str) -> Result<String, &'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Enter a meeting app name.");
    }
    if trimmed.chars().count() > 64 {
        return Err("Keep custom app names under 64 characters.");
    }
    Ok(trimmed.to_string())
}

/// Validate an output directory path string.
///
/// # Errors
///
/// Returns a message when the path is empty.
pub(crate) fn validate_output_dir(path: &str) -> Result<PathBuf, &'static str> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Choose an output folder.");
    }
    Ok(PathBuf::from(trimmed))
}

/// Join committed caption lines into a transcript.
#[must_use]
pub(crate) fn committed_transcript(lines: &[CaptionLine]) -> String {
    lines
        .iter()
        .filter(|line| line.kind == CaptionKind::Commit)
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Apply one transcript event to the caption list.
pub(crate) fn apply_caption(
    lines: &mut Vec<CaptionLine>,
    partial: &mut Option<CaptionLine>,
    event: &TranscriptEvent,
) {
    match event {
        TranscriptEvent::Partial {
            text,
            words,
            language,
        } => {
            let at = words.first().map(|word| word.start);
            *partial = Some(CaptionLine {
                at,
                kind: CaptionKind::Partial,
                text: text.clone(),
                language: language.as_ref().map(|code| code.as_str().to_string()),
            });
        }
        TranscriptEvent::Commit {
            text,
            words,
            language,
        } => {
            *partial = None;
            if text.trim().is_empty() {
                return;
            }
            lines.push(CaptionLine {
                at: words.first().map(|word| word.start),
                kind: CaptionKind::Commit,
                text: text.clone(),
                language: language.as_ref().map(|code| code.as_str().to_string()),
            });
        }
        _ => {}
    }
}

/// Status after the user accepts a consent prompt.
#[must_use]
pub(crate) fn status_after_start(app: &str) -> DetectorStatus {
    DetectorStatus::RecordingLiveCc {
        app: app.to_string(),
    }
}

/// Status after the user dismisses a consent prompt.
#[must_use]
pub(crate) fn status_after_dismiss() -> DetectorStatus {
    DetectorStatus::Watching
}

/// Status after recording stops.
#[must_use]
pub(crate) fn status_after_stop() -> DetectorStatus {
    DetectorStatus::Watching
}

/// True when `path` is an existing directory.
#[must_use]
pub(crate) fn output_dir_exists(path: &Path) -> bool {
    path.is_dir()
}

#[cfg(test)]
mod tests {
    use super::{
        apply_caption, committed_transcript, consent_prompt, format_timestamp,
        status_after_dismiss, status_after_start, status_after_stop, validate_custom_app,
        CaptionKind, CaptionLine, DetectorStatus,
    };
    use meetcc_core::{CaptionWord, LanguageCode, TranscriptEvent};

    #[test]
    fn consent_and_status_transitions() {
        assert_eq!(
            consent_prompt("Zoom"),
            "Meeting detected in Zoom — Start recording & CC?"
        );
        assert_eq!(
            DetectorStatus::MeetingDetected { app: "Zoom".into() }.label(),
            "Meeting detected: Zoom"
        );
        assert_eq!(
            status_after_start("Zoom"),
            DetectorStatus::RecordingLiveCc { app: "Zoom".into() }
        );
        assert_eq!(status_after_dismiss(), DetectorStatus::Watching);
        assert_eq!(status_after_stop(), DetectorStatus::Watching);
    }

    #[test]
    fn captions_replace_partial_and_commit_final_lines() {
        let mut lines = Vec::new();
        let mut partial = None;
        apply_caption(
            &mut lines,
            &mut partial,
            &TranscriptEvent::Partial {
                text: "hello".into(),
                words: vec![CaptionWord {
                    text: "hello".into(),
                    start: 1.2,
                    end: 1.5,
                    join: false,
                }],
                language: Some(LanguageCode::english()),
            },
        );
        assert_eq!(
            partial.as_ref().map(|line| line.kind),
            Some(CaptionKind::Partial)
        );
        apply_caption(
            &mut lines,
            &mut partial,
            &TranscriptEvent::Commit {
                text: "Hello from MeetCC.".into(),
                words: vec![CaptionWord {
                    text: "Hello".into(),
                    start: 1.2,
                    end: 1.8,
                    join: false,
                }],
                language: Some(LanguageCode::english()),
            },
        );
        assert!(partial.is_none(), "commit clears the partial line");
        assert_eq!(lines.len(), 1);
        assert_eq!(committed_transcript(&lines), "Hello from MeetCC.");
        assert_eq!(format_timestamp(1.2), "0:01");
        assert_eq!(format_timestamp(75.0), "1:15");
    }

    #[test]
    fn custom_app_names_must_be_non_empty() {
        assert!(validate_custom_app("  ").is_err());
        assert_eq!(validate_custom_app(" Jitsi ").expect("name"), "Jitsi");
    }

    #[test]
    fn caption_line_keeps_commit_kind() {
        let line = CaptionLine {
            at: Some(0.0),
            kind: CaptionKind::Commit,
            text: "Hi".into(),
            language: None,
        };
        assert_eq!(line.kind, CaptionKind::Commit);
    }
}
