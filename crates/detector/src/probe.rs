//! Probe traits and a command runner for mockable OS queries.

use std::process::Command;
use std::sync::Mutex;

use crate::error::DetectorError;
use crate::observation::Observation;

/// Runs helper processes (`pactl`, `pw-dump`, `log`).
pub trait CommandRunner: Send + Sync {
    /// Run `program` with `args` and return stdout.
    ///
    /// # Errors
    ///
    /// Returns [`DetectorError::Command`] when the process cannot be started or exits non-zero.
    fn run(&self, program: &str, args: &[&str]) -> Result<String, DetectorError>;
}

/// Real process runner.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessCommandRunner;

impl CommandRunner for ProcessCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, DetectorError> {
        let output =
            Command::new(program)
                .args(args)
                .output()
                .map_err(|err| DetectorError::Command {
                    program: program.into(),
                    detail: err.to_string(),
                })?;
        if output.status.success() {
            String::from_utf8(output.stdout).map_err(|err| DetectorError::Command {
                program: program.into(),
                detail: err.to_string(),
            })
        } else {
            Err(DetectorError::Command {
                program: program.into(),
                detail: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        }
    }
}

/// OS-specific meeting probe.
pub trait MeetingProbe: Send {
    /// Take one observation.
    ///
    /// # Errors
    ///
    /// Returns [`DetectorError`] when the backend cannot query the OS.
    fn observe(&mut self) -> Result<Observation, DetectorError>;
}

/// Scripted probe for tests.
#[derive(Debug)]
pub struct StaticProbe {
    observations: Mutex<Vec<Observation>>,
}

impl StaticProbe {
    /// Observations are returned in order; the last one repeats.
    #[must_use]
    pub fn new(observations: Vec<Observation>) -> Self {
        Self {
            observations: Mutex::new(observations),
        }
    }
}

impl MeetingProbe for StaticProbe {
    fn observe(&mut self) -> Result<Observation, DetectorError> {
        let mut guard = self
            .observations
            .lock()
            .map_err(|_| DetectorError::Platform("probe mutex poisoned".into()))?;
        if guard.is_empty() {
            Ok(Observation::default())
        } else if guard.len() == 1 {
            Ok(guard[0].clone())
        } else {
            Ok(guard.remove(0))
        }
    }
}
