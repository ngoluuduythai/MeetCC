//! Pure parsers for `PipeWire` (`pw-dump`) and `PulseAudio` (`pactl`) listings.

use meetcc_core::Pid;
use serde_json::Value;

use crate::apps::AppCatalog;
use crate::error::DetectorError;
use crate::observation::ProbeHit;

/// One `PulseAudio`/`PipeWire` recording stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureStream {
    /// Application name property.
    pub application_name: String,
    /// Process binary name.
    pub binary: String,
    /// Process id when present.
    pub pid: Option<Pid>,
}

/// Parse `pactl list source-outputs` text into capture streams.
#[must_use]
pub fn parse_pactl_source_outputs(text: &str) -> Vec<CaptureStream> {
    let mut streams = Vec::new();
    let mut current = CaptureStream {
        application_name: String::new(),
        binary: String::new(),
        pid: None,
    };
    let mut in_block = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with("Source Output #") {
            if in_block {
                streams.push(current.clone());
            }
            in_block = true;
            current = CaptureStream {
                application_name: String::new(),
                binary: String::new(),
                pid: None,
            };
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(value) = property(line, "application.name") {
            current.application_name = value;
        } else if let Some(value) = property(line, "application.process.binary") {
            current.binary = value;
        } else if let Some(value) = property(line, "application.process.id") {
            current.pid = value.parse::<u32>().ok().map(Pid::new);
        }
    }
    if in_block {
        streams.push(current);
    }
    streams
}

/// Parse `pw-dump` JSON and return capture streams (`Stream/Input/Audio`).
///
/// # Errors
///
/// Returns [`DetectorError::Parse`] when `json` is not valid JSON.
pub fn parse_pw_dump(json: &str) -> Result<Vec<CaptureStream>, DetectorError> {
    let value: Value =
        serde_json::from_str(json).map_err(|err| DetectorError::Parse(err.to_string()))?;
    let Some(nodes) = value.as_array() else {
        return Err(DetectorError::Parse("pw-dump root must be an array".into()));
    };
    let mut streams = Vec::new();
    for node in nodes {
        let props = node
            .pointer("/info/props")
            .or_else(|| node.get("props"))
            .cloned()
            .unwrap_or(Value::Null);
        let media_class = props
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or("");
        if media_class != "Stream/Input/Audio" {
            continue;
        }
        let application_name = string_prop(&props, "application.name");
        let binary = string_prop(&props, "application.process.binary");
        let pid = props
            .get("application.process.id")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .and_then(|n| u32::try_from(n).ok())
            .map(Pid::new);
        streams.push(CaptureStream {
            application_name,
            binary,
            pid,
        });
    }
    Ok(streams)
}

/// Map capture streams onto the meeting-app catalog.
#[must_use]
pub fn hits_from_streams(catalog: &AppCatalog, streams: &[CaptureStream]) -> Vec<ProbeHit> {
    let mut hits = Vec::new();
    for stream in streams {
        let hay = format!("{} {}", stream.application_name, stream.binary);
        if let Some(app) = catalog.find_match(&hay) {
            hits.push(ProbeHit {
                app_name: app.name.clone(),
                app_id: app.id.clone(),
                pid: stream.pid,
            });
        }
    }
    hits
}

fn property(line: &str, key: &str) -> Option<String> {
    let prefix = format!("{key} = \"");
    let start = line.find(&prefix)?;
    let rest = &line[start + prefix.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn string_prop(props: &Value, key: &str) -> String {
    props
        .get(key)
        .and_then(|v| {
            v.as_str()
                .map(ToOwned::to_owned)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{hits_from_streams, parse_pactl_source_outputs, parse_pw_dump};
    use crate::apps::AppCatalog;

    const PACTL: &str = r#"
Source Output #12
	Driver: protocol-native.c
	Owner Module: 8
	Properties:
		application.name = "ZOOM VoiceEngine"
		application.process.id = "4242"
		application.process.binary = "zoom"
Source Output #13
	Driver: protocol-native.c
	Properties:
		application.name = "spotify"
		application.process.binary = "spotify"
"#;

    const PW: &str = r#"
[
  {
    "id": 40,
    "info": {
      "props": {
        "media.class": "Stream/Input/Audio",
        "application.name": "Firefox",
        "application.process.binary": "firefox",
        "application.process.id": 99
      }
    }
  },
  {
    "id": 41,
    "info": {
      "props": {
        "media.class": "Stream/Output/Audio",
        "application.name": "Firefox",
        "application.process.binary": "firefox"
      }
    }
  }
]
"#;

    #[test]
    fn pactl_extracts_zoom_capture() {
        let streams = parse_pactl_source_outputs(PACTL);
        assert_eq!(streams.len(), 2, "two source-output blocks");
        assert_eq!(streams[0].binary, "zoom");
        assert_eq!(streams[0].pid.map(meetcc_core::Pid::get), Some(4242));
        let hits = hits_from_streams(&AppCatalog::with_defaults(), &streams);
        assert_eq!(hits.len(), 1, "spotify is not a meeting app");
        assert_eq!(hits[0].app_name, "Zoom");
    }

    #[test]
    fn pw_dump_keeps_only_input_streams() {
        let streams = parse_pw_dump(PW).expect("fixture JSON parses");
        assert_eq!(streams.len(), 1, "playback streams are ignored");
        let hits = hits_from_streams(&AppCatalog::with_defaults(), &streams);
        assert_eq!(hits[0].app_name, "Firefox");
    }
}
