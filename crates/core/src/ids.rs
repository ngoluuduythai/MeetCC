//! Newtypes for identifiers and physical quantities.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

/// Opaque recording / caption session identifier.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct SessionId(Uuid);

impl SessionId {
    /// Allocate a random session id.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// Wrap an existing UUID.
    #[must_use]
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    /// Borrow the inner UUID.
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Audio sample rate in hertz.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct SampleRateHz(u32);

impl SampleRateHz {
    /// `TinyASR`'s required rate.
    pub const HZ_16_000: Self = Self(16_000);

    /// Construct a sample rate.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ZeroSampleRate`] when `hz` is zero.
    pub const fn new(hz: u32) -> Result<Self, CoreError> {
        if hz == 0 {
            Err(CoreError::ZeroSampleRate)
        } else {
            Ok(Self(hz))
        }
    }

    /// Raw hertz value.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SampleRateHz {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Hz", self.0)
    }
}

/// Duration stored as whole milliseconds.
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
pub struct DurationMs(u64);

impl DurationMs {
    /// Construct from milliseconds.
    #[must_use]
    pub const fn from_millis(ms: u64) -> Self {
        Self(ms)
    }

    /// Milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    /// Convert to [`Duration`].
    #[must_use]
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.0)
    }
}

impl fmt::Display for DurationMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ms", self.0)
    }
}

/// Operating-system process identifier.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct Pid(u32);

impl Pid {
    /// Wrap a raw pid.
    #[must_use]
    pub const fn new(pid: u32) -> Self {
        Self(pid)
    }

    /// Raw pid.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Pid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Stable identifier for a meeting application (bundle id, executable name, or desktop id).
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct MeetingAppId(String);

impl MeetingAppId {
    /// Construct from a bundle id or executable name.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the identifier string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MeetingAppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// BCP-47-like language code (`en`, `vi`, `en-ru-uk` model family members).
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct LanguageCode(String);

impl LanguageCode {
    /// Construct a language code.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::EmptyLanguage`] when `code` is empty or whitespace.
    pub fn new(code: impl Into<String>) -> Result<Self, CoreError> {
        let code = code.into();
        if code.trim().is_empty() {
            Err(CoreError::EmptyLanguage)
        } else {
            Ok(Self(code))
        }
    }

    /// Borrow the code.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// English (`en`).
    #[must_use]
    pub fn english() -> Self {
        Self("en".into())
    }

    /// Undetermined (`und`).
    #[must_use]
    pub fn undetermined() -> Self {
        Self("und".into())
    }
}

impl fmt::Display for LanguageCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{LanguageCode, SampleRateHz, SessionId};

    #[test]
    fn sample_rate_rejects_zero() {
        assert!(SampleRateHz::new(0).is_err(), "zero hertz is invalid");
        assert_eq!(
            SampleRateHz::new(16_000).expect("16 kHz is valid").get(),
            16_000
        );
    }

    #[test]
    fn session_id_round_trips_display() {
        let id = SessionId::new();
        assert_eq!(id.to_string().len(), 36, "UUID hyphenated form is 36 chars");
    }

    #[test]
    fn language_code_rejects_blank() {
        assert!(
            LanguageCode::new("  ").is_err(),
            "blank language is invalid"
        );
        assert_eq!(LanguageCode::new("en").expect("en is valid").as_str(), "en");
    }
}
