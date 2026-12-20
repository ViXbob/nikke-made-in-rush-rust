//! Exercise the shipped command parser without activating game capture.
use std::process::Command;

#[test]
fn offline_forecasts_use_the_requested_motion() {
    for (args, expected) in [
        (
            &["--speed", "740"][..],
            "From ground press, estimated landing in 503 ms",
        ),
        (
            &["--speed", "740", "--hook-x", "430"][..],
            "From confirmed attachment, estimated landing in 1034 ms",
        ),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_rush"))
            .arg("predict")
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(stdout.starts_with(expected), "{stdout}");
        let mut rows = stdout
            .lines()
            .skip_while(|s| *s != "elapsed_ms,travel_px,feet_y");
        assert!(rows.next().is_some());
        assert_eq!(rows.count(), 17);
    }
}

#[test]
fn rejects_step_and_preview_before_opening_a_replay() {
    let result = Command::new(env!("CARGO_BIN_EXE_rush"))
        .args(["replay", "missing.rush", "--step", "--preview"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(
        error.contains("--step") && error.contains("--preview"),
        "{error}"
    );
}

#[test]
fn input_is_exclusive_to_play_and_decisions_require_a_sequence() {
    for args in [
        &["replay", "missing.rush", "--send-input"][..],
        &["capture", "--send-input"],
        &["play", "--restart"],
        &["play", "--start"],
        &["play", "--send-input", "--start", "--restart"],
        &["play", "--start", "--runs", "2"],
        &["play", "--send-input", "--start", "--runs", "11"],
        &["play", "--send-input", "--no-data", "--no-frames"],
        &["play", "--no-data"],
        &["play", "--send-input", "--no-data", "--damage-clips"],
        &["play", "--send-input", "--no-data", "--healing-clips"],
        &["play", "--send-input", "--data", "unused", "--no-data"],
        &["play", "--send-input", "--runs", "3"],
        &["play", "--send-input", "--restart", "--runs", "11"],
        &["play", "--send-input", "--restart", "--runs", "0"],
        &[
            "play",
            "--send-input",
            "--restart",
            "--stop-score",
            "400000",
        ],
        &[
            "play",
            "--send-input",
            "--restart",
            "--runs",
            "2",
            "--stop-score",
            "0",
        ],
        &["replay", "missing.rush", "--batch-size", "0"],
        &["replay", "missing.rush", "--batch-size", "33"],
        &["replay", "missing.rush", "--batch-size", "4", "--step"],
        &[
            "replay",
            "missing.rush",
            "--batch-size",
            "4",
            "--frame",
            "0",
        ],
        &["replay", "missing.rush", "--batch-size", "4", "--realtime"],
        &["replay", "missing.rush", "--batch-size", "4", "--preview"],
        &["replay", "missing.rush", "--restart"],
        &["replay", "missing.rush", "--phase55"],
        &["replay", "missing.rush", "--focus-log", "unused.csv"],
        &["replay", "missing.rush", "--diagnostics", "unused.csv"],
        &["replay", "missing.rush", "--scene-cache", "unused.zst"],
        &[
            "replay",
            "missing.rush",
            "--scene-cache",
            "unused.zst",
            "--decisions",
            "unused.csv",
            "--focus-log",
            "focus.csv",
            "--batch-size",
            "16",
        ],
        &[
            "replay",
            "missing.rush",
            "--scene-cache",
            "unused.zst",
            "--decisions",
            "unused.csv",
        ],
        &[
            "replay",
            "missing.rush",
            "--scene-cache",
            "unused.zst",
            "--decisions",
            "unused.csv",
            "--focus-log",
            "focus.csv",
            "--verify-scene",
        ],
        &[
            "replay",
            "missing.rush",
            "--scene-cache",
            "unused.zst",
            "--decisions",
            "unused.csv",
            "--focus-log",
            "focus.csv",
            "--preview",
        ],
        &[
            "replay",
            "missing.rush",
            "--decisions",
            "unused.csv",
            "--frame",
            "0",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_rush"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
}
