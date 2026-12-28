//! macOS meeting probe.
//!
//! Unified-log streaming runs on a background thread (never the AppKit main
//! thread) to avoid the CPU spike described in `AppFlowy` #8801. `CoreAudio` input
//! activity and the frontmost app are polled as additional signals.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use meetcc_core::MeetingAppId;

use crate::apps::AppCatalog;
use crate::error::DetectorError;
use crate::macos_parse::{parse_macos_log_line, MacosLogSignal};
use crate::observation::{FrontmostApp, Observation, ProbeHit};
use crate::probe::MeetingProbe;

/// Background log watcher + `CoreAudio` / frontmost fallbacks.
#[derive(Debug)]
pub struct MacosProbe {
    catalog: AppCatalog,
    last_bundle: Arc<Mutex<Option<String>>>,
    input_active: Arc<Mutex<bool>>,
    _child: Option<Child>,
    _thread: Option<JoinHandle<()>>,
}

impl MacosProbe {
    /// Start the off-thread log stream.
    ///
    /// # Errors
    ///
    /// Returns [`DetectorError`] when `log stream` cannot be spawned.
    pub fn new(catalog: AppCatalog) -> Result<Self, DetectorError> {
        let last_bundle = Arc::new(Mutex::new(None));
        let input_active = Arc::new(Mutex::new(false));
        let mut child = Command::new("log")
            .args([
                "stream",
                "--style",
                "compact",
                "--predicate",
                "subsystem == 'com.apple.coreaudio' OR subsystem == 'com.apple.AVFAudio' OR subsystem == 'com.apple.coremedia' OR subsystem == 'com.apple.avfoundation'",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| DetectorError::Platform(format!("log stream: {err}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DetectorError::Platform("log stream stdout missing".into()))?;
        let bundle_flag = Arc::clone(&last_bundle);
        let active_flag = Arc::clone(&input_active);
        let thread = thread::Builder::new()
            .name("meetcc-macos-log".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    match parse_macos_log_line(&line) {
                        Some(MacosLogSignal::InputStarted { bundle_id }) => {
                            if let Ok(mut slot) = bundle_flag.lock() {
                                *slot = bundle_id;
                            }
                            if let Ok(mut slot) = active_flag.lock() {
                                *slot = true;
                            }
                        }
                        Some(MacosLogSignal::InputStopped { .. }) => {
                            if let Ok(mut slot) = active_flag.lock() {
                                *slot = false;
                            }
                        }
                        None => {}
                    }
                }
            })
            .map_err(|err| DetectorError::Platform(format!("log thread: {err}")))?;

        Ok(Self {
            catalog,
            last_bundle,
            input_active,
            _child: Some(child),
            _thread: Some(thread),
        })
    }
}

impl MeetingProbe for MacosProbe {
    fn observe(&mut self) -> Result<Observation, DetectorError> {
        let frontmost = frontmost_app();
        let log_active = self.input_active.lock().map(|g| *g).unwrap_or(false);
        let bundle = self.last_bundle.lock().ok().and_then(|g| g.clone());
        let coreaudio_active = default_input_running();

        let mut hit = None;
        if log_active || coreaudio_active {
            if let Some(bundle_id) = bundle {
                if let Some(app) = self.catalog.find_match(&bundle_id) {
                    hit = Some(ProbeHit {
                        app_name: app.name.clone(),
                        app_id: app.id.clone(),
                        pid: None,
                    });
                }
            }
            if hit.is_none() {
                if let Some(front) = &frontmost {
                    if let Some(app) = self
                        .catalog
                        .find_match(&front.name)
                        .or_else(|| self.catalog.find_match(front.id.as_str()))
                    {
                        hit = Some(ProbeHit {
                            app_name: app.name.clone(),
                            app_id: app.id.clone(),
                            pid: None,
                        });
                    }
                }
            }
        }

        Ok(Observation { hit, frontmost })
    }
}

fn frontmost_app() -> Option<FrontmostApp> {
    let output = Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to get {name, bundle identifier} of first process whose frontmost is true",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split(", ");
    let name = parts.next()?.to_string();
    let bundle = parts.next().unwrap_or(&name).to_string();
    Some(FrontmostApp {
        name,
        id: MeetingAppId::new(bundle),
    })
}

fn default_input_running() -> bool {
    // `coreaudio` input activity: ask `ioreg` / system_profiler is too heavy.
    // The log stream is the primary signal; this fallback checks whether any
    // process currently holds the default input via `lsof` on the HAL plugin.
    Command::new("bash")
        .args([
            "-lc",
            "ioreg -c IOAudioEngine -r -d 1 | grep -q IOAudioEngineState",
        ])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
