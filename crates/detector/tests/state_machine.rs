//! Integration tests for the detector state machine and parsers.

use meetcc_core::{AutoStartMode, DetectorConfig, DurationMs, FakeClock, MeetingAppId, Pid};
use meetcc_detector::{
    parse_macos_log_line, parse_pactl_source_outputs, parse_pw_dump, DetectorMachine,
    MacosLogSignal, MeetingEvent, Observation, ProbeHit,
};

fn zoom() -> Observation {
    Observation {
        hit: Some(ProbeHit {
            app_name: "Zoom".into(),
            app_id: MeetingAppId::new("zoom"),
            pid: Some(Pid::new(1)),
        }),
        frontmost: None,
    }
}

#[test]
fn prompt_text_is_emitted_for_consent_first_flow() {
    let clock = FakeClock::new(10);
    let config = DetectorConfig {
        debounce: DurationMs::from_millis(10),
        auto_start: AutoStartMode::Prompt,
        ..DetectorConfig::default()
    };
    let mut machine = DetectorMachine::new(config, clock.clone());
    machine.observe(&zoom());
    clock.advance(10);
    let events = machine.observe(&zoom());
    match &events[..] {
        [MeetingEvent::Prompt { app_name, .. }] => {
            assert_eq!(app_name, "Zoom");
        }
        other => panic!("expected a consent prompt, got {other:?}"),
    }
}

#[test]
fn linux_and_macos_parsers_are_available_on_linux() {
    let pactl = parse_pactl_source_outputs(
        "Source Output #2\n\tapplication.name = \"zoom\"\n\tapplication.process.binary = \"zoom\"\n",
    );
    assert_eq!(pactl.len(), 1, "one pactl block");
    let pw = parse_pw_dump("[]").expect("empty pw-dump array");
    assert!(pw.is_empty(), "no streams");
    let signal = parse_macos_log_line("com.apple.coreaudio: starting input");
    assert!(matches!(signal, Some(MacosLogSignal::InputStarted { .. })));
}
