//! Terminal live caption view. A system tray is started when the desktop environment
//! provides one; otherwise captions stay in the terminal.

use anyhow::Context;
use meetcc_asr::MockTranscriber;
use meetcc_audio::{AudioSource, CpalSource};
use meetcc_core::TranscriptEvent;
use tokio::sync::broadcast;

use crate::modes::AsrMode;
use crate::paths::AppPaths;
use crate::pipeline::{build_transcriber, run_source};

/// Capture audio and print live captions.
///
/// # Errors
///
/// Returns an error when capture or recognition fails.
pub(crate) async fn run_live(asr_mode: AsrMode) -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    paths.ensure_dirs()?;
    let cfg = paths.load_config()?;
    println!("MeetCC live captions (Ctrl+C to stop). GPL-3.0-or-later.");
    println!(
        "Tray: open the desktop session tray if available; this terminal is the live CC view."
    );

    let (tx, mut rx) = broadcast::channel(64);
    tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            print_event(&event);
        }
    });

    if asr_mode.forces_mock() || cfg.asr.mock {
        let mut source = crate::pipeline::synthetic_source();
        let mut transcriber = MockTranscriber::new();
        run_source(&mut source, &mut transcriber, None, Some(&tx)).await?;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        return Ok(());
    }

    let mut source = CpalSource::open(cfg.audio.device.as_deref()).context("open microphone")?;
    let preview = peek_preview(&mut source)?;
    println!("Preparing TinyASR model `{}`…", cfg.asr.model);
    let mut transcriber = build_transcriber(&cfg, &paths, asr_mode, &preview)?;
    // Feed the preview first so language detection has audio.
    for event in transcriber.push(&preview)? {
        let _ = tx.send(event);
    }
    run_source(&mut source, transcriber.as_mut(), None, Some(&tx)).await?;
    Ok(())
}

fn peek_preview(source: &mut CpalSource) -> anyhow::Result<Vec<f32>> {
    let frame = source.read_frame()?;
    let mut resampler = meetcc_audio::Resampler::to_tinyasr(frame.sample_rate);
    Ok(resampler.push(&frame))
}

fn print_event(event: &TranscriptEvent) {
    match event {
        TranscriptEvent::Partial { text, .. } => println!("… {text}"),
        TranscriptEvent::Commit { text, .. } => println!("✓ {text}"),
        TranscriptEvent::EndOfUtterance { at, probability } => {
            println!("— eou at {at:.2}s p={probability:.2}");
        }
        TranscriptEvent::Language { language } => println!("lang {language}"),
        _ => {}
    }
}
