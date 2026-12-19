//! Full public-CLI coverage of the inspected supplemental recordings.
//! The fixed 44-run inventory stays intact.
use anyhow::Result;
use std::{fs, path::PathBuf, process::Command};

fn run(session: usize, n: usize, count: usize) -> Result<()> {
    run_profile(session, n, count, None)
}

fn run_profile(session: usize, n: usize, count: usize, checkpoint: Option<&str>) -> Result<()> {
    let dir = format!("recordings/live-{session}/run-{n:02}");
    let out = PathBuf::from(format!(
        "recordings/test56-{}-{session}-{n}",
        std::process::id()
    ));
    fs::create_dir(&out)?;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rush"));
    cmd.args([
        "replay",
        &format!("{dir}/frames.rush"),
        "--phase56",
        "online",
        "--focus-log",
        &format!("{dir}/frames.csv"),
    ]);
    if let Some(model) = checkpoint {
        let snapshot: serde_json::Value = serde_json::from_slice(&fs::read(model)?)?;
        assert_eq!(snapshot["schema"], 2);
        cmd.args(["--model", model]);
    }
    if std::env::var("RUSH_REPLAY_MODE").as_deref() != Ok("fresh") {
        cmd.args([
            "--scene-cache",
            &format!("recordings/.cache/live-scenes/live-{session}-run-{n:02}.zst"),
        ]);
    }
    let decisions = out.join("decisions.csv");
    let learning = out.join("learning.csv");
    let diagnostics = out.join("diagnostics.csv");
    let result = cmd
        .arg("--decisions")
        .arg(&decisions)
        .arg("--learning-log")
        .arg(&learning)
        .arg("--diagnostics")
        .arg(&diagnostics)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let summary = String::from_utf8(result.stdout)?;
    assert!(summary.contains("held at end: false"));
    let rows = fs::read_to_string(&decisions)?;
    let raw = fs::read_to_string(format!("{dir}/frames.csv"))?;
    let proposal = fs::read_to_string(&learning)?;
    let signals = fs::read_to_string(&diagnostics)?;
    for csv in [&rows, &raw, &proposal, &signals] {
        assert_eq!(csv.lines().count(), count + 1);
    }
    let fields = proposal.lines().next().unwrap().split(',').count();
    let mut key = None;
    let mut confirmed = false;
    let mut catches = 0;
    let mut swing_deadline = None;
    for (i, (((d, f), g), diag)) in rows
        .lines()
        .skip(1)
        .zip(raw.lines().skip(1))
        .zip(proposal.lines().skip(1))
        .zip(signals.lines().skip(1))
        .enumerate()
    {
        let split = |s: &str| s.split(',').count();
        assert_eq!(split(g), fields);
        let r: Vec<_> = d.split(',').collect();
        let src: Vec<_> = f.split(',').collect();
        let details: Vec<_> = g.split(',').collect();
        let diag: Vec<_> = diag.split(',').collect();
        assert_eq!(details[..3], src[..3]);
        assert_eq!(details[3..5], r[3..5]);
        assert_eq!(diag[..3], src[..3]);
        assert_eq!(r[1], src[2]);
        if matches!(src[11], "Jump" | "Grapple" | "Transfer")
            && !matches!((session, n, i), (33, 1, 8553) | (34, 1, 3984 | 4107))
        {
            assert_eq!(r[3], src[11], "displaced press {n} {i}");
        }
        match r[3] {
            "Jump" | "Grapple" | "Transfer" => {
                assert!(key.replace(r[3]).is_none());
                confirmed = false;
            }
            "Hold" => assert!(key.is_some()),
            "Release" => assert!(key.take().is_some()),
            "Wait" => assert!(key.is_none()),
            a => panic!("unknown action {a}"),
        }
        if key.is_some_and(|k| k != "Jump") && !confirmed && diag[27] == "true" {
            confirmed = true;
            catches += 1;
        }
        if session == 33 {
            match (n, i) {
                (1, 6648) | (2, 1116 | 1203) => assert_eq!(&r[3..5], ["Hold", "jump-tap"]),
                (1, 7764) | (2, 1097) => assert_eq!(&r[3..5], ["Hold", "tracking-hook"]),
                (1, 7781) | (2, 1622 | 8884) | (3, 6284) => assert_eq!(r[3], "Release"),
                (1, 8493) => assert_eq!(&r[3..5], ["Transfer", "last-resort-transfer"]),
                (1, 8500) => assert_eq!(diag[27], "true"),
                (1, 8553) => {
                    assert_eq!(r[3], "Wait");
                    assert_eq!(details[19], "prefer-wait");
                }
                (2, 1093 | 1095 | 1100) => {
                    assert_eq!(r[3], "Hold");
                    assert_eq!(diag[27], "false");
                }
                (2, 1607 | 8876) => assert_eq!(&r[3..5], ["Hold", "healing-swing"]),
                (2, 9503) => {
                    assert_eq!(r[3], "Transfer");
                    // The high-speed latch was outside v2's full swing
                    // domain. Schema 3 carries a supported full curve.
                    if checkpoint.is_some() {
                        assert_eq!(details[24], "true");
                    } else {
                        assert_eq!(details[24], "false");
                        assert!(!r[8].is_empty(), "missing full-curve landing");
                        assert_eq!(details[19], "prefer-transfer");
                    }
                }
                (2, 9504) => assert_eq!(r[3], "Hold"),
                (3, 10849) => assert_eq!(&r[3..5], ["Hold", "settling-hook"]),
                (3, 10850..=10855) => assert_eq!(r[3], "Hold"),
                _ => (),
            }
        } else if session == 34 {
            match (n, i) {
                (1, 3983) => assert_eq!(r[3], "Transfer"),
                (1, 3984 | 4107) => assert_eq!(r[3], "Hold"),
                (1, 4106) => assert_eq!(r[3], "Jump"),
                (1, 7060) => {
                    assert_eq!(&r[3..5], ["Hold", "pending-transfer"]);
                    assert_eq!(diag[35], "true");
                    assert_eq!(diag[27], "false");
                }
                (1, 7063) => assert_eq!(diag[27], "true"),
                (1, 7040) | (2, 3602 | 5350 | 7582) => {
                    assert_eq!(&r[3..5], ["Release", "swing-release"])
                }
                (2, 7587..=7588) => assert_eq!(&r[3..5], ["Wait", "coast"]),
                (2, 7599) => assert_eq!(&r[3..5], ["Transfer", "healing-transfer"]),
                (3, 10578 | 10580) => {
                    assert_eq!(details[24], "true");
                    assert_ne!(details[19], "ineligible");
                }
                (3, 10582) => {
                    assert_eq!(r[3], "Transfer");
                    assert_eq!(details[24], "true");
                }
                (3, 10583) => assert_eq!(r[3], "Hold"),
                (1, 7711 | 8111) | (3, 5280 | 7115 | 10168) => assert_eq!(r[3], "Transfer"),
                (1, 7720 | 8121) | (3, 5288 | 7123 | 10177) => assert_eq!(diag[27], "true"),
                _ => {}
            }
        } else if session == 35 && n == 2 {
            match i {
                10969 => assert_eq!(r[3], "Grapple"),
                10976 => {
                    assert_eq!(diag[27], "true");
                    swing_deadline = Some(details[5].parse::<u64>()?);
                }
                10984..=11001 => {
                    assert_eq!(r[3], "Hold", "unexpected release at {i}");
                    assert_eq!(Some(details[5].parse::<u64>()?), swing_deadline);
                    assert!(src[2].parse::<u64>()? < swing_deadline.unwrap());
                    if i == 10986 {
                        assert_eq!(r[4], "healing-swing");
                    }
                }
                11002 => {
                    assert!(src[2].parse::<u64>()? >= swing_deadline.unwrap());
                    assert_eq!(&r[3..5], ["Release", "swing-release"]);
                }
                // These are unrelated jump taps after a blink. A recent
                // heal cannot grant them any swing recovery privileges.
                11097 | 11143 => assert_eq!(r[3], "Jump"),
                11098 | 11147 => assert_eq!(&r[3..5], ["Release", "lost-player"]),
                _ => {}
            }
        }
        assert_eq!(r[4] == "stationary", i + 1 == count);
    }
    assert!(key.is_none());
    let baseline = match session {
        33 => [63, 82, 98],
        34 => [73, 55, 99],
        35 => [95, 103, 84],
        _ => unreachable!(),
    };
    assert!(catches >= baseline[n - 1]);
    for path in [decisions, learning, diagnostics] {
        fs::remove_file(path)?;
    }
    fs::remove_dir(out)?;
    Ok(())
}

#[test]
#[ignore = "live-33 run 1 full archive and focus log"]
fn rescue_and_contested_transfer() -> Result<()> {
    run(33, 1, 8575)
}
#[test]
#[ignore = "live-33 run 2 full archive, focus log and live-35 run 1 starting snapshot"]
fn healing_repeats_and_high_speed_descent() -> Result<()> {
    // The first live-35 snapshot is the unmodified schema 2 profile.
    run_profile(33, 2, 9523, Some("recordings/live-35/run-01/snapshot.json"))?;
    run(33, 2, 9523)
}
#[test]
#[ignore = "live-33 run 3 full archive and focus log"]
fn coherent_side_contact() -> Result<()> {
    run(33, 3, 10912)
}

#[test]
#[ignore = "requires live-34 run 1"]
fn projectile_after_repeated_image() -> Result<()> {
    run(34, 1, 9181)
}
#[test]
#[ignore = "requires live-34 run 2"]
fn released_flight_during_healing() -> Result<()> {
    run(34, 2, 7624)
}
#[test]
#[ignore = "requires live-34 run 3"]
fn fast_landing_and_short_descent() -> Result<()> {
    run(34, 3, 10601)
}

#[test]
#[ignore = "requires live-35 run 1"]
fn first_batch_attempt_preserves_catches() -> Result<()> {
    run(35, 1, 10787)
}

#[test]
#[ignore = "requires live-35 run 2"]
fn clipped_hook_passes_support_to_healing_markers() -> Result<()> {
    run(35, 2, 11285)
}

#[test]
#[ignore = "requires live-35 run 3"]
fn final_batch_attempt_preserves_catches() -> Result<()> {
    run(35, 3, 9925)
}

#[test]
fn models_are_opt_in_and_automatic_replay_requires_focus() {
    for args in [
        &[
            "replay",
            "missing.rush",
            "--phase56",
            "online",
            "--phase55",
            "--decisions",
            "none",
        ][..],
        &["replay", "missing.rush", "--phase56", "other"],
        &["play", "--model", "missing.json"],
        &["play", "--phase55", "--phase56", "shadow"],
        &[
            "replay-batch",
            "--manifest",
            "missing.json",
            "--journal",
            "missing",
            "--run",
            "3",
        ],
    ] {
        let r = Command::new(env!("CARGO_BIN_EXE_rush"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(2), "{args:?}");
    }
    let r = Command::new(env!("CARGO_BIN_EXE_rush"))
        .args([
            "replay",
            "missing.rush",
            "--phase56",
            "batch",
            "--decisions",
            "unused",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&r.stderr).contains("--focus-log"));
}
