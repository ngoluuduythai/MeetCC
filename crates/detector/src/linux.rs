//! Linux `PipeWire` / `PulseAudio` capture-stream detector.

use crate::apps::AppCatalog;
use crate::error::DetectorError;
use crate::linux_parse::{hits_from_streams, parse_pactl_source_outputs, parse_pw_dump};
use crate::observation::Observation;
use crate::probe::{CommandRunner, MeetingProbe};

/// Polls `pw-dump`, falling back to `pactl list source-outputs`.
#[derive(Debug)]
pub struct LinuxProbe<R: CommandRunner> {
    catalog: AppCatalog,
    runner: R,
}

impl<R: CommandRunner> LinuxProbe<R> {
    /// Create a probe.
    #[must_use]
    pub fn new(catalog: AppCatalog, runner: R) -> Self {
        Self { catalog, runner }
    }
}

impl<R: CommandRunner> MeetingProbe for LinuxProbe<R> {
    fn observe(&mut self) -> Result<Observation, DetectorError> {
        let streams = if let Ok(json) = self.runner.run("pw-dump", &[]) {
            parse_pw_dump(&json).unwrap_or_default()
        } else {
            let text = self.runner.run("pactl", &["list", "source-outputs"])?;
            parse_pactl_source_outputs(&text)
        };
        let hit = hits_from_streams(&self.catalog, &streams)
            .into_iter()
            .next();
        Ok(Observation {
            hit,
            frontmost: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::LinuxProbe;
    use crate::apps::AppCatalog;
    use crate::error::DetectorError;
    use crate::probe::{CommandRunner, MeetingProbe};

    struct FakeRunner {
        pw: Result<String, DetectorError>,
        pactl: Result<String, DetectorError>,
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<String, DetectorError> {
            match program {
                "pw-dump" => match &self.pw {
                    Ok(text) => Ok(text.clone()),
                    Err(_) => Err(DetectorError::Command {
                        program: "pw-dump".into(),
                        detail: "missing".into(),
                    }),
                },
                "pactl" => match &self.pactl {
                    Ok(text) => Ok(text.clone()),
                    Err(_) => Err(DetectorError::Command {
                        program: "pactl".into(),
                        detail: "missing".into(),
                    }),
                },
                other => Err(DetectorError::Command {
                    program: other.into(),
                    detail: "unexpected".into(),
                }),
            }
        }
    }

    #[test]
    fn falls_back_to_pactl_when_pw_dump_is_missing() {
        let pactl = r#"
Source Output #1
	Properties:
		application.name = "Microsoft Teams"
		application.process.binary = "teams"
		application.process.id = "11"
"#;
        let mut probe = LinuxProbe::new(
            AppCatalog::with_defaults(),
            FakeRunner {
                pw: Err(DetectorError::Command {
                    program: "pw-dump".into(),
                    detail: "missing".into(),
                }),
                pactl: Ok(pactl.into()),
            },
        );
        let obs = probe.observe().expect("pactl fallback works");
        assert_eq!(obs.hit.expect("teams hit").app_name, "Microsoft Teams");
    }
}
