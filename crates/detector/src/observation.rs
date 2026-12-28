//! One poll of the operating system.

use meetcc_core::{MeetingAppId, Pid};

/// Frontmost application at poll time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontmostApp {
    /// Display name.
    pub name: String,
    /// Bundle or executable id.
    pub id: MeetingAppId,
}

/// Evidence that a meeting app is capturing audio.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProbeHit {
    /// Catalog name.
    pub app_name: String,
    /// Bundle / executable id.
    pub app_id: MeetingAppId,
    /// Process id when known.
    pub pid: Option<Pid>,
}

/// Combined observation fed to [`crate::DetectorMachine`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Observation {
    /// Active meeting hit, if any.
    pub hit: Option<ProbeHit>,
    /// Frontmost app, if known.
    pub frontmost: Option<FrontmostApp>,
}
