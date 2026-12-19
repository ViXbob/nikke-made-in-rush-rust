//! Test the public replay path with recorded focus and no live input.
use anyhow::Result;
use std::fs;
use std::process::Command;

const RUN: &str = "recordings/live-32/run-02";

#[test]
#[ignore = "requires live-32 run 2, focus logs and CUDA"]
fn decision_replays() -> Result<()> {
    let root = format!("recordings/test-decisions-{}", std::process::id());
    fs::create_dir(&root)?;
    let decisions = format!("{root}/decisions.csv");
    let diagnostics = format!("{root}/diagnostics.csv");
    let log = fs::read_to_string(format!("{RUN}/frames.csv"))?;
    // Redact action and input columns to make accidental feedback detectable.
    let focus = format!("{root}/focus.csv");
    let mut redacted = String::new();
    for line in log.lines() {
        redacted.push_str(&line.splitn(6, ',').take(5).collect::<Vec<_>>().join(","));
        redacted.push_str(",unused\n");
    }
    fs::write(&focus, &redacted)?;
    let fresh = std::env::var("RUSH_REPLAY_MODE").as_deref() == Ok("fresh");
    let replay = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rush"));
        command.arg("replay");
        if !fresh {
            command.args([
                "--scene-cache",
                "recordings/.cache/live-scenes/live-32-run-02.zst",
            ]);
        }
        command
            .args([
                &format!("{RUN}/frames.rush"),
                "--phase55",
                "--focus-log",
                &focus,
                "--decisions",
                &decisions,
                "--diagnostics",
                &diagnostics,
            ])
            .output()
    };
    let result = replay()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let summary = String::from_utf8(result.stdout)?;
    let cached = summary.contains("Replaying cached CUDA scenes");
    assert!(summary.contains("Replayed 6587 frames"), "{summary}");
    assert_eq!(summary.contains("Batched replay"), !cached, "{summary}");
    assert!(!summary.contains("Replay CUDA p99"), "{summary}");
    if fresh {
        assert!(!cached, "fresh replay unexpectedly used the cache");
    }
    assert!(
        summary.contains("Controller p99:") && summary.contains("held at end: false"),
        "{summary}"
    );
    let trace = fs::read_to_string(&decisions)?;
    let diag = fs::read_to_string(&diagnostics)?;
    assert_eq!(trace.lines().count(), 6588);
    assert_eq!(diag.lines().count(), 6588);
    assert_eq!(log.lines().count(), 6588);
    let mut counts = [0; 3];
    let mut sequences = 0;
    let mut delayed = 0;
    let mut clear_jumps = 0;
    let mut held = None;
    for (i, ((actual, live), detail)) in trace
        .lines()
        .skip(1)
        .zip(log.lines().skip(1))
        .zip(diag.lines().skip(1))
        .enumerate()
    {
        let row: Vec<_> = actual.split(',').collect();
        let source: Vec<_> = live.split(',').collect();
        let timing: Vec<_> = detail.split(',').collect();
        assert_eq!(row.len(), 19);
        assert_eq!(row[0].parse::<usize>()?, i);
        assert_eq!(row[1], source[2]);
        // On the two-tick gap advance the old trace coasted to a fall.
        // One bounded attempt is legal. The recording contains no catch.
        let action = match i {
            // These duplicates age the hold without adding a fresh cross.
            5735 | 5737 | 5740 | 5742 | 5748 => &["Grappling", "Hold", "healing-grace", "true"][..],
            6566 => &["Grappling", "Transfer", "last-resort-transfer", "true"][..],
            6567..=6573 => &["Grappling", "Hold", "await-hook", "true"],
            6574 => &["Suspended", "Release", "lost-player", "false"],
            _ => &source[10..14],
        };
        assert_eq!(&row[2..6], action, "action at {i}");
        if i == 6566 {
            assert_eq!(&row[13..], &["Transfer", "0", "10", "2", "123", "24"]);
            assert_eq!(timing[9], "Wait");
        } else {
            assert_eq!(row[13..], source[44..50], "plan at {i}");
        }
        assert_eq!(timing[..3], source[..3]);
        assert_eq!(timing[7..9], row[3..5]);
        if i == 3190 {
            assert_eq!(
                (row[3], row[4], timing[9]),
                ("Wait", "rush-approach", "Jump")
            );
        }
        let now = row[1].parse::<u64>()?;
        if !row[13].is_empty() {
            let delay: u16 = row[14].parse()?;
            assert!(row[15].parse::<usize>()? > 0);
            sequences += usize::from(row[16].parse::<usize>()? >= 3);
            delayed += usize::from(row[13] == "Jump" && delay > 0);
            let expected = if delay == 0 {
                row[13]
            } else if row[13] == "Release" {
                "Hold"
            } else {
                "Wait"
            };
            assert_eq!(row[3], expected, "plan diverged at {i}");
        } else {
            assert!(row[14..].iter().all(|s| s.is_empty()));
        }
        match row[3] {
            "Jump" | "Grapple" | "Transfer" => {
                assert!(held.replace(now).is_none());
                let kind = match row[3] {
                    "Jump" => 0,
                    "Grapple" => 1,
                    _ => 2,
                };
                counts[kind] += 1;
                if kind == 0 {
                    clear_jumps += usize::from(row[9] == "true");
                    if matches!(row[4], "gold-arc" | "obstacle") {
                        assert_eq!(row[9], "true")
                    }
                } else {
                    assert!(!row[7].is_empty())
                }
            }
            "Release" => assert!(now - held.take().expect("release without press") <= 920_000),
            "Hold" => assert!(held.is_some()),
            "Wait" => assert!(held.is_none()),
            _ => panic!("unexpected action at {i}"),
        }
        assert_eq!(row[5] == "true", held.is_some());
    }
    assert!(held.is_none() && sequences > 0 && delayed > 0);
    assert_eq!(counts, [51, 33, 14]);
    assert_eq!(clear_jumps, 17);
    fs::remove_file(&decisions)?;
    fs::remove_file(&diagnostics)?;

    // A mismatched log must fail even when frame numbers and focus look valid.
    let header = redacted.lines().next().unwrap();
    fs::write(&focus, format!("{header}\n0,1,2,3,true,unused\n"))?;
    let mismatch = replay()?;
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("clocks differ"));
    for file in [focus, decisions, diagnostics] {
        fs::remove_file(file)?;
    }
    fs::remove_dir(root)?;
    Ok(())
}
