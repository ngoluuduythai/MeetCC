//! Deterministic transcriber for CI, unit tests, and `meetcc smoke-test`.

use meetcc_core::{CaptionWord, LanguageCode, TranscriptEvent};

use crate::error::AsrError;
use crate::transcriber::{Transcriber, TranscriberKind};

/// Emits a partial, then a commit + eou after enough audio, independent of the waveform.
#[derive(Debug)]
pub struct MockTranscriber {
    samples_seen: usize,
    emitted_partial: bool,
    emitted_commit: bool,
    language: LanguageCode,
}

impl Default for MockTranscriber {
    fn default() -> Self {
        Self::new()
    }
}

impl MockTranscriber {
    /// Create a mock that reports English.
    #[must_use]
    pub fn new() -> Self {
        Self {
            samples_seen: 0,
            emitted_partial: false,
            emitted_commit: false,
            language: LanguageCode::english(),
        }
    }
}

impl Transcriber for MockTranscriber {
    fn push(&mut self, samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError> {
        self.samples_seen = self.samples_seen.saturating_add(samples.len());
        let mut events = Vec::new();
        if !self.emitted_partial && self.samples_seen >= 1_600 {
            self.emitted_partial = true;
            events.push(TranscriptEvent::Partial {
                text: "hello from meetcc".into(),
                words: vec![
                    word("hello", 0.0, 0.3),
                    word("from", 0.3, 0.5),
                    word("meetcc", 0.5, 0.9),
                ],
                language: Some(self.language.clone()),
            });
        }
        if !self.emitted_commit && self.samples_seen >= 8_000 {
            self.emitted_commit = true;
            events.push(TranscriptEvent::Commit {
                text: "Hello from MeetCC mock ASR.".into(),
                words: vec![
                    word("Hello", 0.0, 0.3),
                    word("from", 0.3, 0.5),
                    word("MeetCC", 0.5, 0.8),
                    word("mock", 0.8, 1.0),
                    word("ASR.", 1.0, 1.2),
                ],
                language: Some(self.language.clone()),
            });
            events.push(TranscriptEvent::EndOfUtterance {
                at: 1.2,
                probability: 0.97,
            });
        }
        Ok(events)
    }

    fn finish(&mut self) -> Result<Vec<TranscriptEvent>, AsrError> {
        if self.emitted_commit {
            return Ok(Vec::new());
        }
        self.emitted_commit = true;
        Ok(vec![
            TranscriptEvent::Commit {
                text: "Hello from MeetCC mock ASR.".into(),
                words: vec![word("Hello", 0.0, 0.4)],
                language: Some(self.language.clone()),
            },
            TranscriptEvent::EndOfUtterance {
                at: 0.4,
                probability: 0.9,
            },
        ])
    }

    fn second_pass(&mut self, _samples: &[f32]) -> Result<Vec<TranscriptEvent>, AsrError> {
        Ok(vec![TranscriptEvent::Commit {
            text: "Hello from MeetCC mock ASR. (second pass)".into(),
            words: vec![word("Hello", 0.0, 0.4)],
            language: Some(self.language.clone()),
        }])
    }

    fn kind(&self) -> TranscriberKind {
        TranscriberKind::Mock
    }
}

fn word(text: &str, start: f32, end: f32) -> CaptionWord {
    CaptionWord {
        text: text.into(),
        start,
        end,
        join: false,
    }
}

#[cfg(test)]
mod tests {
    use super::MockTranscriber;
    use crate::transcriber::Transcriber;
    use meetcc_core::TranscriptEvent;

    #[test]
    fn mock_emits_partial_commit_and_eou() {
        let mut asr = MockTranscriber::new();
        let first = asr.push(&vec![0.0; 2_000]).expect("push");
        assert!(
            first
                .iter()
                .any(|e| matches!(e, TranscriptEvent::Partial { .. })),
            "partial after 100 ms: {first:?}"
        );
        let second = asr.push(&vec![0.0; 8_000]).expect("push");
        assert!(second
            .iter()
            .any(|e| matches!(e, TranscriptEvent::Commit { .. })));
        assert!(second
            .iter()
            .any(|e| matches!(e, TranscriptEvent::EndOfUtterance { .. })));
    }
}
