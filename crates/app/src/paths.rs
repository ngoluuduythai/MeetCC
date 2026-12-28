//! XDG-style application directories.

use std::path::PathBuf;

use anyhow::Context;
use directories::ProjectDirs;
use meetcc_core::AppConfig;

/// Resolved `MeetCC` paths.
#[derive(Clone, Debug)]
pub(crate) struct AppPaths {
    /// `config.toml`.
    pub(crate) config_file: PathBuf,
    /// `actions.toml`.
    pub(crate) actions_file: PathBuf,
    /// Model cache.
    pub(crate) models_dir: PathBuf,
    /// WAV recordings.
    pub(crate) recordings_dir: PathBuf,
    /// Markdown notes.
    pub(crate) notes_dir: PathBuf,
    /// OAuth credentials.
    pub(crate) credentials_dir: PathBuf,
}

impl AppPaths {
    /// Discover platform directories.
    ///
    /// # Errors
    ///
    /// Returns an error when the home directory cannot be resolved.
    pub(crate) fn discover() -> anyhow::Result<Self> {
        let dirs = ProjectDirs::from("org", "meetcc", "MeetCC")
            .context("cannot resolve project directories")?;
        let config_dir = dirs.config_dir().to_path_buf();
        let data_dir = dirs.data_dir().to_path_buf();
        Ok(Self {
            config_file: config_dir.join("config.toml"),
            actions_file: config_dir.join("actions.toml"),
            models_dir: data_dir.join("models"),
            recordings_dir: data_dir.join("recordings"),
            notes_dir: data_dir.join("notes"),
            credentials_dir: config_dir.join("credentials"),
        })
    }

    /// Create directories.
    ///
    /// # Errors
    ///
    /// Returns an error when a directory cannot be created.
    pub(crate) fn ensure_dirs(&self) -> anyhow::Result<()> {
        for dir in [
            self.config_file.parent(),
            Some(self.models_dir.as_path()),
            Some(self.recordings_dir.as_path()),
            Some(self.notes_dir.as_path()),
            Some(self.credentials_dir.as_path()),
        ]
        .into_iter()
        .flatten()
        {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// Load config or defaults.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed.
    pub(crate) fn load_config(&self) -> anyhow::Result<AppConfig> {
        if self.config_file.exists() {
            let text = std::fs::read_to_string(&self.config_file)?;
            Ok(AppConfig::from_toml(&text)?)
        } else {
            Ok(AppConfig::default())
        }
    }
}
