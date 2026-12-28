//! Platform-independent parsers for macOS unified-log lines.
//!
//! `AppFlowy` issue 8801 showed that polling `OSLogStore` on the main thread
//! spikes CPU. `MeetCC` keeps these regexes here so they are unit-tested on
//! Linux, and the macOS backend runs `log stream` on a background thread.

use regex::Regex;

/// Signal extracted from a `CoreAudio` / `AVFoundation` log line.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MacosLogSignal {
    /// An input device or capture session started.
    InputStarted {
        /// Bundle identifier if the line contained one.
        bundle_id: Option<String>,
    },
    /// Capture stopped.
    InputStopped {
        /// Bundle identifier if the line contained one.
        bundle_id: Option<String>,
    },
}

/// Parse one unified-log line from `com.apple.coreaudio`, `AVFAudio`, `coremedia`, or `avfoundation`.
#[must_use]
pub fn parse_macos_log_line(line: &str) -> Option<MacosLogSignal> {
    let lower = line.to_ascii_lowercase();
    let relevant = lower.contains("com.apple.coreaudio")
        || lower.contains("com.apple.avfaudio")
        || lower.contains("com.apple.coremedia")
        || lower.contains("com.apple.avfoundation")
        || lower.contains("avaudiosession")
        || lower.contains("input");
    if !relevant {
        return None;
    }

    let bundle_id = extract_bundle_id(line);
    let started = lower.contains("starting")
        || lower.contains("start input")
        || lower.contains("input started")
        || lower.contains("acquiring input")
        || lower.contains(" avcapture ")
        || lower.contains("start running")
        || (lower.contains("input") && lower.contains("active"));
    let stopped = lower.contains("stopping")
        || lower.contains("stop input")
        || lower.contains("input stopped")
        || lower.contains("releasing input")
        || lower.contains("stop running");

    if started && !stopped {
        Some(MacosLogSignal::InputStarted { bundle_id })
    } else if stopped {
        Some(MacosLogSignal::InputStopped { bundle_id })
    } else {
        None
    }
}

fn extract_bundle_id(line: &str) -> Option<String> {
    let re = Regex::new(r"\b([A-Za-z0-9-]+\.[A-Za-z0-9.-]+\.[A-Za-z0-9.-]+)\b").ok()?;
    let found = re
        .captures_iter(line)
        .filter_map(|caps| caps.get(1).map(|m| m.as_str().to_string()))
        .find(|id| !id.starts_with("com.apple."));
    found
}

#[cfg(test)]
mod tests {
    use super::{parse_macos_log_line, MacosLogSignal};

    #[test]
    fn parses_coreaudio_input_start_with_bundle() {
        let line = "com.apple.coreaudio: starting input for us.zoom.xos pid 12";
        let signal = parse_macos_log_line(line).expect("start line matches");
        assert_eq!(
            signal,
            MacosLogSignal::InputStarted {
                bundle_id: Some("us.zoom.xos".into())
            }
        );
    }

    #[test]
    fn parses_avfaudio_stop() {
        let line = "com.apple.AVFAudio: AVAudioSession stopping input";
        let signal = parse_macos_log_line(line).expect("stop line matches");
        assert!(matches!(signal, MacosLogSignal::InputStopped { .. }));
    }

    #[test]
    fn ignores_unrelated_lines() {
        assert!(parse_macos_log_line("kernel: usb disk attached").is_none());
    }
}
