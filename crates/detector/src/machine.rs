//! Platform-independent meeting detection state machine.

use meetcc_core::{AutoStartMode, Clock, DetectorConfig, DurationMs, MeetingAppId, Pid};

use crate::apps::is_system_settings;
use crate::observation::{Observation, ProbeHit};

/// Events emitted by the state machine.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MeetingEvent {
    /// Consent prompt: a meeting was detected and recording has not started.
    Prompt {
        /// Application display name.
        app_name: String,
        /// Bundle or executable id.
        app_id: MeetingAppId,
        /// Process id when known.
        pid: Option<Pid>,
        /// Detection timestamp (clock milliseconds).
        detected_at_ms: u64,
    },
    /// A meeting started (auto-start, or after the user accepted a prompt).
    Started {
        /// Application display name.
        app_name: String,
        /// Bundle or executable id.
        app_id: MeetingAppId,
        /// Process id when known.
        pid: Option<Pid>,
        /// Detection timestamp (clock milliseconds).
        detected_at_ms: u64,
    },
    /// A meeting ended after grace and consecutive misses.
    Ended {
        /// Application display name.
        app_name: String,
        /// Bundle or executable id.
        app_id: MeetingAppId,
        /// Process id when known.
        pid: Option<Pid>,
        /// End timestamp (clock milliseconds).
        detected_at_ms: u64,
    },
}

/// Snapshot of the currently tracked meeting, if any.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeetingSnapshot {
    /// Application display name.
    pub app_name: String,
    /// Bundle or executable id.
    pub app_id: MeetingAppId,
    /// Process id when known.
    pub pid: Option<Pid>,
    /// When the meeting was confirmed.
    pub started_at_ms: u64,
}

#[derive(Clone, Debug)]
enum Phase {
    Idle,
    Debouncing {
        hit: ProbeHit,
        since_ms: u64,
    },

    Prompting {
        hit: ProbeHit,
        since_ms: u64,
    },
    Active {
        hit: ProbeHit,
        since_ms: u64,
    },
    Ending {
        hit: ProbeHit,
        since_ms: u64,
        first_miss_ms: u64,
        misses: u32,
        recording: RecordingFlag,
    },
}

/// Whether captions/recording had started for the meeting now in grace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RecordingFlag {
    PromptOnly,
    Started,
}

/// Debounced meeting detector with consent-first defaults.
#[derive(Debug)]
pub struct DetectorMachine<C: Clock> {
    config: DetectorConfig,
    clock: C,
    phase: Phase,
    paused: bool,
}

impl<C: Clock> DetectorMachine<C> {
    /// Create a machine.
    #[must_use]
    pub fn new(config: DetectorConfig, clock: C) -> Self {
        Self {
            config,
            clock,
            phase: Phase::Idle,
            paused: false,
        }
    }

    /// Feed one observation and collect resulting events.
    pub fn observe(&mut self, observation: &Observation) -> Vec<MeetingEvent> {
        let now = self.clock.now_ms();
        if observation
            .frontmost
            .as_ref()
            .is_some_and(|app| is_system_settings(&app.name) || is_system_settings(app.id.as_str()))
        {
            self.paused = true;
            return Vec::new();
        }
        self.paused = false;

        match observation.hit.clone() {
            Some(hit) => self.on_hit(hit, now),
            None => self.on_miss(now),
        }
    }

    /// Accept a pending consent prompt and emit [`MeetingEvent::Started`].
    pub fn accept_prompt(&mut self) -> Option<MeetingEvent> {
        match &self.phase {
            Phase::Prompting { hit, since_ms } => {
                let event = started_event(hit, *since_ms);
                self.phase = Phase::Active {
                    hit: hit.clone(),
                    since_ms: *since_ms,
                };
                Some(event)
            }
            _ => None,
        }
    }

    /// Decline a pending prompt and return to idle.
    pub fn decline_prompt(&mut self) {
        if matches!(
            self.phase,
            Phase::Prompting { .. }
                | Phase::Ending {
                    recording: RecordingFlag::PromptOnly,
                    ..
                }
        ) {
            self.phase = Phase::Idle;
        }
    }

    /// Currently confirmed meeting, if recording should be running.
    #[must_use]
    pub fn active_meeting(&self) -> Option<MeetingSnapshot> {
        match &self.phase {
            Phase::Active { hit, since_ms }
            | Phase::Ending {
                hit,
                since_ms,
                recording: RecordingFlag::Started,
                ..
            } => Some(MeetingSnapshot {
                app_name: hit.app_name.clone(),
                app_id: hit.app_id.clone(),
                pid: hit.pid,
                started_at_ms: *since_ms,
            }),
            _ => None,
        }
    }

    /// Whether the machine is paused because System Settings is frontmost.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    fn on_hit(&mut self, hit: ProbeHit, now: u64) -> Vec<MeetingEvent> {
        match &self.phase {
            Phase::Idle => {
                self.phase = Phase::Debouncing { hit, since_ms: now };
                Vec::new()
            }
            Phase::Debouncing {
                hit: pending,
                since_ms,
            } => {
                let hit = if hit.app_id == pending.app_id {
                    hit
                } else {
                    pending.clone()
                };
                if elapsed_ms(now, *since_ms) >= self.config.debounce {
                    self.confirm(hit, now)
                } else {
                    self.phase = Phase::Debouncing {
                        hit,
                        since_ms: *since_ms,
                    };
                    Vec::new()
                }
            }
            Phase::Prompting { since_ms, .. }
            | Phase::Ending {
                since_ms,
                recording: RecordingFlag::PromptOnly,
                ..
            } => {
                self.phase = Phase::Prompting {
                    hit,
                    since_ms: *since_ms,
                };
                Vec::new()
            }
            Phase::Active { since_ms, .. }
            | Phase::Ending {
                since_ms,
                recording: RecordingFlag::Started,
                ..
            } => {
                let since_ms = *since_ms;
                self.phase = Phase::Active { hit, since_ms };
                Vec::new()
            }
        }
    }

    fn confirm(&mut self, hit: ProbeHit, now: u64) -> Vec<MeetingEvent> {
        if self.config.auto_start == AutoStartMode::Automatic {
            let event = started_event(&hit, now);
            self.phase = Phase::Active { hit, since_ms: now };
            vec![event]
        } else {
            let event = MeetingEvent::Prompt {
                app_name: hit.app_name.clone(),
                app_id: hit.app_id.clone(),
                pid: hit.pid,
                detected_at_ms: now,
            };
            self.phase = Phase::Prompting { hit, since_ms: now };
            vec![event]
        }
    }

    fn on_miss(&mut self, now: u64) -> Vec<MeetingEvent> {
        match &self.phase {
            Phase::Idle => Vec::new(),
            Phase::Debouncing { .. } => {
                self.phase = Phase::Idle;
                Vec::new()
            }
            Phase::Prompting { hit, since_ms } => {
                self.phase = Phase::Ending {
                    hit: hit.clone(),
                    since_ms: *since_ms,
                    first_miss_ms: now,
                    misses: 1,
                    recording: RecordingFlag::PromptOnly,
                };
                Vec::new()
            }
            Phase::Active { hit, since_ms } => {
                self.phase = Phase::Ending {
                    hit: hit.clone(),
                    since_ms: *since_ms,
                    first_miss_ms: now,
                    misses: 1,
                    recording: RecordingFlag::Started,
                };
                Vec::new()
            }
            Phase::Ending {
                hit,
                since_ms,
                first_miss_ms,
                misses,
                recording,
            } => {
                let misses = misses.saturating_add(1);
                let grace_done = elapsed_ms(now, *first_miss_ms) >= self.config.grace;
                let misses_done = misses >= self.config.consecutive_miss_threshold;
                if grace_done && misses_done {
                    let ended =
                        matches!(recording, RecordingFlag::Started).then(|| MeetingEvent::Ended {
                            app_name: hit.app_name.clone(),
                            app_id: hit.app_id.clone(),
                            pid: hit.pid,
                            detected_at_ms: now,
                        });
                    self.phase = Phase::Idle;
                    ended.into_iter().collect()
                } else {
                    self.phase = Phase::Ending {
                        hit: hit.clone(),
                        since_ms: *since_ms,
                        first_miss_ms: *first_miss_ms,
                        misses,
                        recording: *recording,
                    };
                    Vec::new()
                }
            }
        }
    }
}

fn started_event(hit: &ProbeHit, detected_at_ms: u64) -> MeetingEvent {
    MeetingEvent::Started {
        app_name: hit.app_name.clone(),
        app_id: hit.app_id.clone(),
        pid: hit.pid,
        detected_at_ms,
    }
}

fn elapsed_ms(now: u64, then: u64) -> DurationMs {
    DurationMs::from_millis(now.saturating_sub(then))
}

#[cfg(test)]
mod tests {
    use meetcc_core::{AutoStartMode, DetectorConfig, DurationMs, FakeClock, MeetingAppId, Pid};

    use super::{DetectorMachine, MeetingEvent};
    use crate::observation::{FrontmostApp, Observation, ProbeHit};

    fn zoom_hit() -> ProbeHit {
        ProbeHit {
            app_name: "Zoom".into(),
            app_id: MeetingAppId::new("us.zoom.xos"),
            pid: Some(Pid::new(42)),
        }
    }

    fn hit_obs() -> Observation {
        Observation {
            hit: Some(zoom_hit()),
            frontmost: None,
        }
    }

    fn miss_obs() -> Observation {
        Observation {
            hit: None,
            frontmost: None,
        }
    }

    fn config(auto_start: AutoStartMode) -> DetectorConfig {
        DetectorConfig {
            poll_interval: DurationMs::from_millis(100),
            debounce: DurationMs::from_millis(500),
            grace: DurationMs::from_millis(1_000),
            consecutive_miss_threshold: 3,
            auto_start,
        }
    }

    #[test]
    fn debounce_then_prompt_by_default() {
        let clock = FakeClock::new(0);
        let mut machine = DetectorMachine::new(config(AutoStartMode::Prompt), clock.clone());
        assert!(
            machine.observe(&hit_obs()).is_empty(),
            "first hit starts debounce"
        );
        clock.advance(400);
        assert!(
            machine.observe(&hit_obs()).is_empty(),
            "debounce has not elapsed"
        );
        clock.advance(200);
        let events = machine.observe(&hit_obs());
        assert!(
            matches!(events.as_slice(), [MeetingEvent::Prompt { app_name, .. }] if app_name == "Zoom"),
            "consent prompt is the default: {events:?}"
        );
        assert!(
            machine.active_meeting().is_none(),
            "prompt does not start recording"
        );
        let started = machine.accept_prompt();
        assert!(matches!(started, Some(MeetingEvent::Started { .. })));
        assert!(
            machine.active_meeting().is_some(),
            "accepting starts the meeting"
        );
    }

    #[test]
    fn auto_start_emits_started() {
        let clock = FakeClock::new(0);
        let mut machine = DetectorMachine::new(config(AutoStartMode::Automatic), clock.clone());
        machine.observe(&hit_obs());
        clock.advance(500);
        let events = machine.observe(&hit_obs());
        assert!(matches!(events.as_slice(), [MeetingEvent::Started { .. }]));
    }

    #[test]
    fn ending_requires_grace_and_consecutive_misses() {
        let clock = FakeClock::new(0);
        let mut machine = DetectorMachine::new(config(AutoStartMode::Automatic), clock.clone());
        machine.observe(&hit_obs());
        clock.advance(500);
        machine.observe(&hit_obs());
        clock.advance(100);
        assert!(
            machine.observe(&miss_obs()).is_empty(),
            "first miss enters grace"
        );
        clock.advance(100);
        assert!(
            machine.observe(&miss_obs()).is_empty(),
            "second miss is not enough"
        );
        clock.advance(100);
        assert!(
            machine.observe(&miss_obs()).is_empty(),
            "three misses before grace still holds the meeting"
        );
        clock.advance(1_000);
        let events = machine.observe(&miss_obs());
        assert!(
            matches!(events.as_slice(), [MeetingEvent::Ended { app_name, .. }] if app_name == "Zoom"),
            "ended after grace and misses: {events:?}"
        );
    }

    #[test]
    fn rehit_during_grace_keeps_meeting_active() {
        let clock = FakeClock::new(0);
        let mut machine = DetectorMachine::new(config(AutoStartMode::Automatic), clock.clone());
        machine.observe(&hit_obs());
        clock.advance(500);
        machine.observe(&hit_obs());
        machine.observe(&miss_obs());
        let events = machine.observe(&hit_obs());
        assert!(events.is_empty(), "re-entry does not emit a second Started");
        assert!(machine.active_meeting().is_some(), "meeting stays active");
    }

    #[test]
    fn system_settings_frontmost_pauses_transitions() {
        let clock = FakeClock::new(0);
        let mut machine = DetectorMachine::new(config(AutoStartMode::Automatic), clock.clone());
        machine.observe(&hit_obs());
        clock.advance(500);
        machine.observe(&hit_obs());
        let paused = Observation {
            hit: None,
            frontmost: Some(FrontmostApp {
                name: "System Settings".into(),
                id: MeetingAppId::new("com.apple.systempreferences"),
            }),
        };
        clock.advance(5_000);
        assert!(machine.observe(&paused).is_empty(), "pause emits nothing");
        assert!(machine.is_paused(), "machine reports paused");
        assert!(
            machine.active_meeting().is_some(),
            "active meeting is not ended while settings is frontmost"
        );
    }
}
