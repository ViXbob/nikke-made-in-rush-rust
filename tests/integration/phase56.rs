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
    let header: Vec<_> = proposal.lines().next().unwrap().split(',').collect();
    assert_eq!(
        &header[42..],
        [
            "hook_view",
            "hook_age_ms",
            "hook_x",
            "hook_y",
            "hook_candidates",
            "grapple_floor_ticks",
            "grapple_hit",
            "grapple_timely",
            "grapple_late",
            "grapple_miss",
            "grapple_contact_ticks",
            "grapple_wait_expired",
            "collect_gold",
            "collect_silver",
            "collect_coin_points",
            "collect_prop_value",
            "collect_reward",
            "collect_next",
            "collect_fire",
            "collect_heal_value",
            "collect_shield_value",
            "collect_magnet_value",
            "collect_fragment_value",
            "collect_magnet_coins",
            "collect_hp_value",
            "collect_shield_effect",
            "collect_extra_rush",
            "collect_wait_one",
            "collect_wait_probability",
            "collect_earliest_ms",
            "collect_hold_ticks",
            "collect_wait_expected",
            "rush_face"
        ]
    );
    let fields = header.len();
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
        if (session, n, i) == (33, 2, 1114) && checkpoint.is_none() {
            // The original jump followed the v7 proposed key-up by only
            // 59.284 ms. Enforce the first eligible press explicitly.
            assert_eq!((src[11], r[3]), ("Jump", "Wait"));
        } else if matches!(src[11], "Jump" | "Grapple" | "Transfer")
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
                (2, 1110) if checkpoint.is_none() => assert_eq!(r[3], "Release"),
                (2, 1115) if checkpoint.is_none() => assert_eq!(&r[3..5], ["Jump", "laser"]),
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
        } else if session == 36 {
            match (n, i) {
                (1, 3829) | (3, 6459) => assert_eq!(&r[3..5], ["Release", "rush-transition"]),
                (1, 4262..=4265 | 8143..=8145) | (2, 9779..=9781) | (3, 6900..=6903) => {
                    assert_eq!(diag[29], "", "unsettled HP at {n}/{i}");
                    assert_eq!(diag[30], "false");
                }
                (1, 4266 | 8146) | (2, 9782) | (3, 6904) => assert_eq!(diag[29], src[35]),
                (1, 7624..=7628) => assert_eq!(&r[3..5], ["Hold", "jump-tap"]),
                (1, 7629) => assert_eq!(&r[3..5], ["Release", "tap-complete"]),
                (1, 11232) | (2, 11173) | (3, 11619) => {
                    assert_eq!(&r[3..5], ["Release", "empty-gauge"])
                }
                (2, 5129) => assert_eq!(&r[3..5], ["Transfer", "intercept-transfer"]),
                (2, 5138) => assert_eq!(diag[27], "true"),
                (2, 5178) => assert_eq!(&r[3..5], ["Release", "swing-release"]),
                (3, 3313) => {
                    assert_eq!(diag[27], "true");
                    swing_deadline = Some(details[5].parse::<u64>()?);
                }
                (3, 3339..=3343) => {
                    let reason = if i == 3340 {
                        "healing-grace"
                    } else {
                        "healing-swing"
                    };
                    assert_eq!(&r[3..5], ["Hold", reason]);
                    assert_eq!(Some(details[5].parse::<u64>()?), swing_deadline);
                    assert!(src[2].parse::<u64>()? < swing_deadline.unwrap());
                    assert!(r[8].is_empty(), "unfitted flight supplied a landing");
                }
                (3, 3344) => {
                    assert_eq!(&r[3..5], ["Release", "swing-release"]);
                    assert!(src[2].parse::<u64>()? >= swing_deadline.unwrap());
                }
                _ => {}
            }
        } else if session == 37 {
            // The original images have no projectile after 7105. Protect
            // the exact history through 7104, then check a single legal
            // attempt and safe cleanup without asserting a new catch.
            if i < 7105 {
                assert_eq!(r[3], src[11], "first divergence before final gap at {i}");
            }
            match i {
                5627 | 6370 | 6711 | 6759 => assert_eq!(r[3], "Transfer"),
                // During Rush the partial centers at 6716, 6718 and
                // 6719 track their lamp. The intervening repeat and
                // following duplicate do not supply contact samples.
                6716..=6718 => assert_eq!(diag[27], "false"),
                6719 => {
                    assert_eq!(diag[27], "true");
                    assert_eq!(&r[3..5], ["Hold", "attached"]);
                    swing_deadline = Some(details[5].parse::<u64>()?);
                }
                6720..=6721 => {
                    assert_eq!(r[3], "Hold");
                    assert_eq!(Some(details[5].parse::<u64>()?), swing_deadline);
                    if i == 6720 {
                        assert_eq!(diag[27], "false");
                    }
                }
                5637 | 6764 | 7049 => assert_eq!(diag[27], "true"),
                5662..=5675 => assert_eq!(r[3], "Hold"),
                5676 | 6787 | 7085 => assert_eq!(&r[3..5], ["Release", "swing-release"]),
                6376 => assert_eq!(&r[3..5], ["Release", "rush-transition"]),
                7103 | 7104 => assert_eq!(r[3], "Wait"),
                7105 => {
                    assert_eq!(&r[3..5], ["Transfer", "marginal-transfer"]);
                    assert_eq!(details[19], "marginal-transfer");
                    assert_eq!(details[20], "true");
                    assert!(details[21].parse::<f64>()? > 0.5 && details[22].parse::<f64>()? < 0.5);
                    assert_eq!(diag[12], "2");
                    assert_eq!(r[7], "638");
                    swing_deadline = Some(details[5].parse::<u64>()?);
                }
                7106 => {
                    assert_eq!(diag[12], "0");
                    assert_eq!(&r[3..5], ["Hold", "await-hook"]);
                    assert_eq!(Some(details[5].parse::<u64>()?), swing_deadline);
                }
                7107.. => assert!(!matches!(r[3], "Transfer" | "Jump" | "Grapple")),
                _ => {}
            }
            if i >= 7105 {
                assert_eq!(diag[27], "false", "phantom contact at {i}");
            }
        } else if session == 40 {
            if i < 4076 {
                assert_eq!(r[3], src[11], "changed prefix at {i}");
            }
            match i {
                4059 => assert_eq!(&r[3..5], ["Release", "swing-release"]),
                4060..=4075 => {
                    assert_eq!(&r[3..5], ["Wait", "coast"]);
                    assert_eq!(diag[27], "false");
                }
                4076 => {
                    assert_eq!(&r[3..5], ["Transfer", "healing-transfer"]);
                    assert_eq!(diag[46], "released-marker");
                    assert_eq!(r[7], "603");
                }
                4080 => assert_eq!(r[3], "Release"),
                4181..=4189 => assert_eq!(&r[3..5], ["Wait", "track-gap"]),
                4190 => assert_eq!(&r[3..5], ["Jump", "gap-route"]),
                4191..=4193 => assert_eq!(r[3], "Hold"),
                4194 => assert_eq!(&r[3..5], ["Release", "blink-takeoff"]),
                4195.. => assert_eq!(r[3], "Wait"),
                _ => {}
            }
            if i > 4076 {
                assert_eq!(diag[27], "false", "unexpected latch at {i}");
            }
        } else if session == 39 {
            match (n, i) {
                (1, 5989) => assert_eq!(r[3], "Transfer"),
                (1, 5990..=5995) | (2, 5802..=5807) => {
                    assert_eq!(r[3], "Hold", "lost measured projectile at {i}");
                    assert_eq!(diag[27], "false");
                    if matches!(i, 5990 | 5804 | 5805) {
                        assert_eq!(diag[35], "true");
                        assert_eq!(diag[46], "approaching");
                    }
                }
                (1, 5996) | (2, 5808) => assert_eq!((r[3], diag[27]), ("Hold", "true")),
                (1, 5998) => assert_eq!(r[10], "true"),
                (2, 2324) => assert_eq!(diag[27], "true"),
                (2, 2358) => {
                    assert_eq!(&r[3..5], ["Release", "planned-release"]);
                    assert_eq!(diag[46], "marker-clear-floor");
                    assert_eq!(diag[49], "111009");
                }
                (2, 2390) => assert_eq!(src[27], "true"),
                (2, 5801) => assert_eq!(r[3], "Grapple"),
                (2, 5809..) => assert!(!matches!(r[3], "Jump" | "Grapple" | "Transfer")),
                _ => {}
            }
        } else if session == 38 {
            match (n, i) {
                (1, 7229) | (2, 9492 | 10866 | 11273) | (4, 10025) => {
                    assert_eq!(&r[3..5], ["Release", "swing-release"])
                }
                (1, 7249) => assert_eq!(r[3], "Transfer"),
                (2, 9464 | 10823 | 11232) | (4, 9980) => {
                    assert_eq!(&r[3..5], ["Transfer", "last-resort-transfer"])
                }
                (1, 7257) | (2, 9473 | 10833 | 11241) | (4, 9989) => assert_eq!(diag[27], "true"),
                (2, 10835) => assert_eq!(r[3], "Hold"),
                (2, 12046) => assert_eq!(&r[3..5], ["Release", "stationary"]),
                (3, 8193) => assert_eq!(&r[3..5], ["Release", "rush-transition"]),
                (4, 10815) => assert_eq!(&r[3..5], ["Release", "empty-gauge"]),
                (6, 2866) | (6, 2977) => assert_eq!(r[3], "Grapple"),
                (6, 2872) => {
                    assert_eq!(diag[27], "true");
                    swing_deadline = Some(details[5].parse::<u64>()?);
                }
                (6, 2873..=2906) => {
                    assert_eq!(r[3], "Hold", "unexpected key-up at {i}");
                    assert_eq!(Some(details[5].parse::<u64>()?), swing_deadline);
                    assert!(src[2].parse::<u64>()? < swing_deadline.unwrap());
                    if i == 2889 {
                        assert_eq!(details[42], "Repeated");
                        assert_eq!(details[43], "13.577");
                        assert_eq!(diag[27], "false");
                    }
                }
                (6, 2907) => {
                    assert!(src[2].parse::<u64>()? >= swing_deadline.unwrap());
                    assert_eq!(&r[3..5], ["Release", "swing-release"]);
                }
                (6, 2978..=2982) => {
                    assert_eq!(r[3], "Hold", "pending shot lost at {i}");
                    assert_eq!(diag[27], "false", "premature latch at {i}");
                    if i <= 2979 {
                        assert_eq!(&details[44..47], ["363", "350", "1"]);
                        assert_eq!(r[4], "pending-grapple");
                    }
                }
                (6, 2983) => {
                    assert_eq!(diag[27], "true");
                    assert_eq!(r[3], "Hold");
                }
                (6, 2984..) => assert!(!matches!(r[3], "Grapple" | "Transfer" | "Jump")),
                _ => {}
            }
        }
        assert_eq!(r[4] == "stationary", i + 1 == count);
    }
    assert!(key.is_none());
    let baseline: &[usize] = match session {
        33 => &[63, 82, 98],
        34 => &[73, 55, 99],
        35 => &[95, 103, 84],
        36 => &[104, 101, 112],
        37 => &[54],
        38 => &[94, 115, 116, 99, 96, 17],
        39 => &[127, 40],
        40 => &[27],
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
#[ignore = "live-40 training attempt, full recording and focus log"]
fn released_flight_then_grounded_damage_blink() -> Result<()> {
    run(40, 1, 4221)
}

#[test]
#[ignore = "supplementary live-39 transfer through healing and Rush"]
fn visible_transfer_needs_no_third_marker() -> Result<()> {
    run(39, 1, 12760)
}
#[test]
#[ignore = "supplementary live-39 landing and rising hook"]
fn confirmed_exit_and_measured_ascent() -> Result<()> {
    run(39, 2, 5868)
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
#[ignore = "requires live-36 run 1"]
fn rush_wipes_and_healing_jump() -> Result<()> {
    run(36, 1, 11235)
}

#[test]
#[ignore = "requires live-36 run 2"]
fn fatal_gap_intercept_and_ending() -> Result<()> {
    run(36, 2, 11175)
}

#[test]
#[ignore = "requires live-36 run 3"]
fn unfitted_healing_swing_and_rush_entry() -> Result<()> {
    run(36, 3, 11621)
}

#[test]
#[ignore = "requires live-37 run 1"]
fn closing_gap_without_a_core_intercept() -> Result<()> {
    run(37, 1, 7125)
}

#[test]
#[ignore = "requires live-38 run 1"]
fn heal_and_following_transfer() -> Result<()> {
    run(38, 1, 10783)
}
#[test]
#[ignore = "requires live-38 run 2"]
fn three_gap_rescues_and_long_repeat() -> Result<()> {
    run(38, 2, 12047)
}
#[test]
#[ignore = "requires live-38 run 3"]
fn interrupted_transfer_at_rush_entry() -> Result<()> {
    run(38, 3, 11977)
}
#[test]
#[ignore = "requires live-38 run 4"]
fn late_gap_and_terminal_transfer() -> Result<()> {
    run(38, 4, 10820)
}
#[test]
#[ignore = "requires live-38 run 5"]
fn uninterrupted_drain_to_empty() -> Result<()> {
    run(38, 5, 10373)
}
#[test]
#[ignore = "requires live-38 run 6"]
fn repeat_during_confirmed_and_pending_grapples() -> Result<()> {
    run(38, 6, 3042)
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
        &[
            "replay",
            "missing.rush",
            "--phase6",
            "online",
            "--phase57",
            "online",
        ],
        &[
            "replay",
            "missing.rush",
            "--phase55",
            "--decisions",
            "unused",
            "--phase6",
            "online",
        ],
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
