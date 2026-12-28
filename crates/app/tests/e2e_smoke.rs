//! End-to-end smoke: synthetic audio, mock ASR, mock LLM, Markdown notes.

use std::process::Command;

#[test]
fn smoke_test_cli_writes_markdown_notes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = env!("CARGO_BIN_EXE_meetcc");
    let output = Command::new(bin)
        .args([
            "smoke-test",
            "--dir",
            dir.path().to_str().expect("utf8 path"),
        ])
        .output()
        .expect("run smoke-test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "smoke-test failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("smoke-test ok"), "stdout: {stdout}");
    let notes = dir.path().join("notes").join("summary.md");
    let body = std::fs::read_to_string(&notes).expect("summary.md");
    assert!(body.contains("Mock meeting notes"), "notes body: {body}");
}
