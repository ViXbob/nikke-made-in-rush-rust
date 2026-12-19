//! Full, offline action traces. No live command or OS key dispatch.
use std::fs;
use std::process::Command;

use anyhow::Result;

#[test]
#[ignore = "requires both local manual runs and CUDA"]
fn decision_replays() -> Result<()> {
    for (name, expected, minimum) in [
        ("real-01", 5912, [30, 25, 9]),
        ("real-02", 8439, [40, 32, 18]),
    ] {
        let input = format!("recordings/{name}.rush");
        let path = format!("target/{name}-decisions-{}.csv", std::process::id());
        let result = Command::new(env!("CARGO_BIN_EXE_rush"))
            .args(["replay", &input, "--decisions", &path])
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let trace = fs::read_to_string(&path)?;
        fs::remove_file(&path)?;
        let summary = String::from_utf8(result.stdout)?;
        assert!(summary.contains("Controller p99:"), "{summary}");
        assert!(summary.contains("held at end: false"), "{summary}");
        let transfer = summary
            .lines()
            .find(|s| s.starts_with("Transfer:"))
            .unwrap();
        let median_ms: f64 = transfer.split_whitespace().rev().nth(1).unwrap().parse()?;
        let matched: usize = transfer
            .split(", ")
            .nth(2)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()?;
        assert!(
            median_ms <= 20.0 && matched >= if name == "real-01" { 11 } else { 22 },
            "{transfer}"
        );
        assert!(
            summary.contains("Releases within 100 ms on matched presses"),
            "{summary}"
        );
        assert!(
            !summary.contains("No clear platform at predicted contact"),
            "{summary}"
        );
        let mut pressed = None;
        let mut counts = [0; 3];
        let mut clear_jumps = 0;
        let mut results = false;
        let mut interruptions = 0;
        let mut sequences = 0;
        let mut delayed = 0;
        assert!(
            trace
                .lines()
                .next()
                .unwrap()
                .ends_with("plan_next,plan_delay_ms,plan_nodes,plan_depth,plan_utility,plan_risk")
        );
        assert_eq!(trace.lines().count(), expected + 1);
        for (i, line) in trace.lines().skip(1).enumerate() {
            let row: Vec<_> = line.split(',').collect();
            assert_eq!(row.len(), 19);
            assert_eq!(row[0].parse::<usize>()?, i);
            let now = row[1].parse::<u64>()?;
            let (state, action) = (row[2], row[3]);
            match (name, i) {
                // Three Rush entrances and the second takeoff in real-01.
                // A moving gold row appears before the first chandelier.
                ("real-01", 2199 | 2345) | ("real-02", 3774 | 6619) => {
                    assert_eq!((action, row[4], row[10]), ("Jump", "rush-lane", "true"));
                }
                ("real-01", 2220 | 2361) | ("real-02", 3793 | 6640) => {
                    assert_eq!(action, "Grapple");
                }
                ("real-01", 2269 | 2409) | ("real-02", 3844 | 6692) => {
                    assert_eq!(action, "Transfer");
                }
                // Ade is still visible inside the fading chocolate glow.
                ("real-01", 1468) => assert_eq!((action, row[4]), ("Jump", "gold-arc")),
                // The second healing pickup begins while Ade turns toward the next lamp.
                ("real-02", 7512) => assert_eq!((action, row[4]), ("Transfer", "next-chandelier")),
                ("real-02", 7513..=7545) => assert_eq!(action, "Hold", "released at {i}"),
                ("real-02", 7546) => assert_eq!((action, row[4]), ("Release", "swing-release")),
                // Both players held through a low latch even though
                // the feet detector lost the pose at floor height.
                ("real-01", 3721) | ("real-02", 5790) => {
                    assert_eq!((action, row[4]), ("Hold", "settling-hook"));
                }
                ("real-01", 3722..=3761) | ("real-02", 5791..=5831) => {
                    assert_eq!(action, "Hold", "{name} released at {i}");
                }
                ("real-01", 3762) | ("real-02", 5832) => {
                    assert_eq!((action, row[4]), ("Release", "swing-release"));
                }
                _ => {}
            }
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
                assert_eq!(action, expected, "plan diverged at {i}");
            } else {
                assert!(row[14..].iter().all(|v| v.is_empty()));
            }
            let down = row[5] == "true";
            results |= state == "GameOver";
            if results || state == "Suspended" {
                assert!(!down, "{name} frame {i} held during {state}");
                interruptions += usize::from(action == "Release");
            }
            match action {
                "Jump" | "Grapple" | "Transfer" => {
                    assert!(pressed.replace(now).is_none(), "second press at {i}");
                    assert!(!row[6].is_empty(), "no speed evidence at frame {i}");
                    if action == "Jump" {
                        counts[0] += 1;
                        clear_jumps += usize::from(row[9] == "true");
                        if matches!(row[4], "gold-arc" | "obstacle") {
                            assert_eq!(row[9], "true");
                        }
                    } else {
                        assert!(!row[7].is_empty(), "missing chandelier at {i}");
                        counts[if action == "Transfer" { 2 } else { 1 }] += 1;
                    }
                }
                "Release" => {
                    let start = pressed.take().expect("release without press");
                    assert!(now - start <= 920_000, "unbounded hold at frame {i}");
                }
                "Wait" => assert!(!down),
                "Hold" => assert!(down),
                _ => panic!("unknown action {action}"),
            }
            assert_eq!(down, pressed.is_some());
        }
        assert!(results && interruptions > 0 && pressed.is_none(), "{name}");
        assert!(
            sequences > 0 && delayed > 0,
            "missing predictive routes on {name}"
        );
        assert!(
            clear_jumps >= 9
                && summary.contains(&format!(
                    "Clear jump proposals: {clear_jumps}/{clear_jumps} "
                )),
            "{summary}"
        );
        for (actual, lower) in counts.into_iter().zip(minimum) {
            assert!(actual >= lower, "{name} missing route decisions {counts:?}");
        }
    }
    Ok(())
}
