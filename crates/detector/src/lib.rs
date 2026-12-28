//! Meeting detection: known apps, a platform-independent state machine, and OS probes.
//!
//! Parsers for Linux (`pactl` / `pw-dump`), macOS unified-log lines, and Windows
//! process image names live in platform-independent modules so they can be
//! unit-tested on Linux. Native backends are compiled only on their target OS.

mod apps;
mod error;
mod linux_parse;
mod machine;
mod macos_parse;
mod observation;
mod probe;
mod windows_parse;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

pub use apps::{is_system_settings, known_meeting_apps, AppCatalog, MeetingApp};
pub use error::DetectorError;
pub use linux_parse::{
    hits_from_streams, parse_pactl_source_outputs, parse_pw_dump, CaptureStream,
};
pub use machine::{DetectorMachine, MeetingEvent, MeetingSnapshot};
pub use macos_parse::{parse_macos_log_line, MacosLogSignal};
pub use observation::{FrontmostApp, Observation, ProbeHit};
pub use probe::{CommandRunner, MeetingProbe, ProcessCommandRunner, StaticProbe};
pub use windows_parse::{hit_from_process, image_name_matches};

#[cfg(target_os = "linux")]
pub use linux::LinuxProbe;
#[cfg(target_os = "macos")]
pub use macos::MacosProbe;
#[cfg(target_os = "windows")]
pub use windows::WindowsProbe;

/// Build the probe for the current operating system.
///
/// # Errors
///
/// Returns [`DetectorError`] when the platform backend cannot be constructed.
pub fn platform_probe(catalog: AppCatalog) -> Result<Box<dyn MeetingProbe>, DetectorError> {
    #[cfg(target_os = "linux")]
    {
        Ok(Box::new(LinuxProbe::new(catalog, ProcessCommandRunner)))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(MacosProbe::new(catalog)?))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(WindowsProbe::new(catalog)))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = catalog;
        Err(DetectorError::UnsupportedPlatform)
    }
}
