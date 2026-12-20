use super::super::PlayOptions;
use super::*;
use clap::{Args, FromArgMatches};

#[test]
fn ten_attempt_batch_only_restarts_verified_depletion_without_a_score_limit() {
    let parse = |args: &[&str]| {
        PlayOptions::augment_args(clap::Command::new("play")).try_get_matches_from(args)
    };
    let args = parse(&[
        "play",
        "--phase56",
        "batch",
        "--send-input",
        "--start",
        "--runs",
        "10",
        "--repeat-after-depletion",
    ])
    .unwrap();
    let opt = PlayOptions::from_arg_matches(&args).unwrap();
    for n in 1..=10 {
        assert_eq!(opt.repeat(n, Some(9999999), true, true), n < 10);
        assert!(!opt.repeat(n, Some(10), true, false));
        assert!(!opt.repeat(n, None, true, true));
        assert!(!opt.repeat(n, Some(10), false, true));
    }
    assert!(
        parse(&[
            "play",
            "--send-input",
            "--start",
            "--runs",
            "10",
            "--repeat-after-depletion",
            "--stop-score",
            "100000"
        ])
        .is_err()
    );
    assert!(
        parse(&[
            "play",
            "--send-input",
            "--start",
            "--repeat-after-depletion"
        ])
        .is_err()
    );
    let regular = PlayOptions::from_arg_matches(
        &parse(&["play", "--send-input", "--restart", "--runs", "3"]).unwrap(),
    )
    .unwrap();
    assert!(!regular.repeat(1, Some(200000), true, true));
    assert!(regular.repeat(1, Some(199999), true, false));
}

#[test]
fn fall_wipe_freeze_or_missing_evidence_cannot_qualify() {
    for case in [
        "ordinary",
        "skipped-one",
        "abrupt",
        "freeze",
        "missing",
        "lost",
        "stale",
        "refill",
        "short",
    ] {
        let mut e = Ending::default();
        for i in 0..=140 {
            let t = i * 16667
                + if case == "stale" && i > 123 {
                    200000
                } else {
                    0
                };
            let hp = match case {
                "missing" if i == 69 => None,
                "abrupt" if i < 10 => Some(50),
                "skipped-one" if i < 10 => Some(2),
                "refill" if i == 99 => Some(10),
                "short" if i < 136 => Some(1),
                _ => Some(i32::from(i < 10)),
            };
            let m = if case == "freeze" {
                4000
            } else {
                4000 + i as i32 / 3
            };
            e.observe(t, hp, m, i < if case == "lost" { 125 } else { 138 });
        }
        assert_eq!(e.depleted(), case == "ordinary", "{case}");
    }
}

#[test]
#[ignore = "requires the live-28 through live-40 original frame logs"]
fn modern_recording_endings() {
    use std::fs;
    let mut eligible = 0;
    for session in 28..=40 {
        let dir = format!("recordings/live-{session}");
        let log = fs::read_to_string(format!("{dir}/runs.csv")).unwrap();
        for r in log.lines().skip(1) {
            let result = r.split(',').collect::<Vec<_>>();
            let run = result[0].parse::<usize>().unwrap();
            let raw = fs::read_to_string(format!("{dir}/run-{run:02}/frames.csv")).unwrap();
            let mut lines = raw.lines();
            let cols = lines.next().unwrap().split(',').collect::<Vec<_>>();
            let [now, hp, rush, m, face, foot] = [
                "observed_us",
                "hp_pct",
                "rush_pct",
                "metres",
                "face_y",
                "feet_y",
            ]
            .map(|s| cols.iter().position(|h| *h == s).unwrap());
            let mut e = Ending::default();
            let mut tail = lines.rev().take(300).collect::<Vec<_>>();
            tail.reverse();
            for line in tail {
                let v: Vec<_> = line.split(',').collect();
                let health = if v[rush].is_empty() {
                    v[hp].parse().ok()
                } else {
                    None
                };
                e.observe(
                    v[now].parse().unwrap(),
                    health,
                    v[m].parse().unwrap_or(-1),
                    !v[face].is_empty() && !v[foot].is_empty(),
                );
            }
            let expected = matches!(
                (session, run),
                (28, 1 | 3)
                    | (29, 1)
                    | (30, 3)
                    | (31, 3..=5)
                    | (32, 3 | 5)
                    | (34, 1)
                    | (35, 1 | 3)
                    | (36, 1..=3)
                    | (38, 1..=5)
                    | (39, 1)
            );
            assert_eq!(e.depleted(), expected, "live-{session} run {run} {r}");
            eligible +=
                usize::from(e.depleted() && !result[4].is_empty() && result[1] == "stationary");
        }
    }
    assert_eq!(eligible, 20);
}
