//! Live caption events emitted by a transcriber.

use serde::{Deserialize, Serialize};

use crate::ids::LanguageCode;

/// One recognized word with timestamps in seconds from session start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionWord {
    /// Word text, including punctuation when the model emitted it.
    pub text: String,
    /// Start time in seconds.
    pub start: f32,
    /// End time in seconds.
    pub end: f32,
    /// When true, render without a leading space (CJK / Khmer units).
    pub join: bool,
}

/// Streaming caption event. JSON uses `type` = `partial` | `commit` | `eou` | `language`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum TranscriptEvent {
    /// In-progress hypothesis; replace the previous partial.
    Partial {
        /// Combined open + tail text.
        text: String,
        /// Words that are not yet final.
        words: Vec<CaptionWord>,
        /// Language of this hypothesis, if known.
        language: Option<LanguageCode>,
    },
    /// Final words that will not change.
    Commit {
        /// Concatenated committed text.
        text: String,
        /// Committed words.
        words: Vec<CaptionWord>,
        /// Language of this commit, if known.
        language: Option<LanguageCode>,
    },
    /// End of utterance / turn.
    #[serde(rename = "eou")]
    EndOfUtterance {
        /// Time in seconds from session start.
        at: f32,
        /// Probability that the speaker finished.
        probability: f32,
    },
    /// Language switch or detection result.
    Language {
        /// Detected or selected language.
        language: LanguageCode,
    },
}

impl TranscriptEvent {
    /// JSON `type` field used on the `WebSocket` stream.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Partial { .. } => "partial",
            Self::Commit { .. } => "commit",
            Self::EndOfUtterance { .. } => "eou",
            Self::Language { .. } => "language",
        }
    }

    /// Concatenate words, honoring the `join` flag.
    #[must_use]
    pub fn join_words(words: &[CaptionWord]) -> String {
        let mut out = String::new();
        for word in words {
            if !out.is_empty() && !word.join {
                out.push(' ');
            }
            out.push_str(&word.text);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptionWord, TranscriptEvent};

    #[test]
    fn join_words_inserts_spaces_except_when_join_is_set() {
        let words = vec![
            CaptionWord {
                text: "Hello".into(),
                start: 0.0,
                end: 0.2,
                join: false,
            },
            CaptionWord {
                text: ",".into(),
                start: 0.2,
                end: 0.2,
                join: true,
            },
            CaptionWord {
                text: "world".into(),
                start: 0.3,
                end: 0.6,
                join: false,
            },
        ];
        assert_eq!(TranscriptEvent::join_words(&words), "Hello, world");
    }

    #[test]
    fn events_serialize_with_tinyasr_type_names() {
        let event = TranscriptEvent::EndOfUtterance {
            at: 1.5,
            probability: 0.9,
        };
        let json = serde_json::to_value(&event).expect("event serializes");
        assert_eq!(json["type"], "eou");
    }
}
