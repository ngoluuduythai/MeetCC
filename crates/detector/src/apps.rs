//! Known meeting applications and a user-extensible catalog.

use meetcc_core::MeetingAppId;

/// One known conferencing application.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeetingApp {
    /// Human-readable name.
    pub name: String,
    /// Bundle id, executable, or desktop identifier.
    pub id: MeetingAppId,
    /// Case-insensitive substrings matched against process / stream names.
    pub aliases: Vec<String>,
}

impl MeetingApp {
    /// Construct a catalog entry.
    #[must_use]
    pub fn new(name: impl Into<String>, id: impl Into<String>, aliases: &[&str]) -> Self {
        Self {
            name: name.into(),
            id: MeetingAppId::new(id),
            aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
        }
    }

    /// True when `haystack` matches the id or any alias.
    #[must_use]
    pub fn matches(&self, haystack: &str) -> bool {
        let hay = haystack.to_ascii_lowercase();
        if hay.contains(&self.id.as_str().to_ascii_lowercase()) {
            return true;
        }
        self.aliases
            .iter()
            .any(|alias| hay.contains(&alias.to_ascii_lowercase()))
    }
}

/// Built-in meeting apps requested by the product spec.
#[must_use]
pub fn known_meeting_apps() -> Vec<MeetingApp> {
    vec![
        MeetingApp::new("Zoom", "us.zoom.xos", &["zoom", "zoom.us", "zoom meetings"]),
        MeetingApp::new(
            "Microsoft Teams",
            "com.microsoft.teams",
            &["teams", "ms-teams", "microsoft teams"],
        ),
        MeetingApp::new(
            "Google Chrome",
            "com.google.Chrome",
            &["chrome", "google-chrome", "chromium"],
        ),
        MeetingApp::new("Brave", "com.brave.Browser", &["brave", "brave-browser"]),
        MeetingApp::new("Safari", "com.apple.Safari", &["safari"]),
        MeetingApp::new(
            "Microsoft Edge",
            "com.microsoft.edgemac",
            &["msedge", "microsoft-edge", "edge"],
        ),
        MeetingApp::new("Firefox", "org.mozilla.firefox", &["firefox"]),
        MeetingApp::new("Arc", "company.thebrowser.Browser", &["arc"]),
        MeetingApp::new(
            "Webex",
            "Cisco-Systems.Spark",
            &["webex", "ciscocollabhost", "wxmeet"],
        ),
        MeetingApp::new("Slack", "com.tinyspeck.slackmacgap", &["slack"]),
        MeetingApp::new("Discord", "com.hnc.Discord", &["discord"]),
        MeetingApp::new("Skype", "com.skype.skype", &["skype"]),
        MeetingApp::new("FaceTime", "com.apple.FaceTime", &["facetime"]),
    ]
}

/// Mutable catalog of meeting apps.
#[derive(Clone, Debug)]
pub struct AppCatalog {
    apps: Vec<MeetingApp>,
}

impl Default for AppCatalog {
    fn default() -> Self {
        Self {
            apps: known_meeting_apps(),
        }
    }
}

impl AppCatalog {
    /// Empty catalog.
    #[must_use]
    pub fn empty() -> Self {
        Self { apps: Vec::new() }
    }

    /// Catalog with the built-in apps.
    #[must_use]
    pub fn with_defaults() -> Self {
        Self::default()
    }

    /// Add a custom meeting application.
    pub fn add_custom_meeting_app(&mut self, app: MeetingApp) {
        self.apps.push(app);
    }

    /// Find the first app matching `haystack`.
    #[must_use]
    pub fn find_match(&self, haystack: &str) -> Option<&MeetingApp> {
        self.apps.iter().find(|app| app.matches(haystack))
    }

    /// Borrow all apps.
    #[must_use]
    pub fn apps(&self) -> &[MeetingApp] {
        &self.apps
    }
}

const SYSTEM_SETTINGS_NEEDLES: &[&str] = &[
    "system settings",
    "system preferences",
    "systemsettings",
    "gnome-control-center",
    "systemsettings.exe",
    "control panel",
];

/// Frontmost apps that should pause detection (system settings).
#[must_use]
pub fn is_system_settings(name_or_id: &str) -> bool {
    let value = name_or_id.to_ascii_lowercase();
    SYSTEM_SETTINGS_NEEDLES
        .iter()
        .any(|needle| value.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::{known_meeting_apps, AppCatalog, MeetingApp};

    #[test]
    fn defaults_include_zoom_and_browsers() {
        let apps = known_meeting_apps();
        assert!(
            apps.iter().any(|app| app.name == "Zoom"),
            "Zoom is a default app"
        );
        assert!(
            apps.iter().any(|app| app.name == "Firefox"),
            "Firefox is a default app"
        );
    }

    #[test]
    fn custom_app_can_be_added_and_matched() {
        let mut catalog = AppCatalog::with_defaults();
        catalog.add_custom_meeting_app(MeetingApp::new("Jitsi", "jitsi-meet", &["jitsi"]));
        let found = catalog.find_match("Jitsi Meet");
        assert_eq!(found.map(|app| app.name.as_str()), Some("Jitsi"));
    }
}
