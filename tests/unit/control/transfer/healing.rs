use super::*;

#[test]
#[ignore = "requires live-25 and live-26 laser healing clips and CUDA"]
fn recovers_after_release_above_a_laser() -> Result<()> {
    for (session, run, clip, start, len, first, shot, hit) in [
        (25, 5, "healing-004960.rush", 4924, 144, 4965, 4970, 4978),
        (26, 2, "healing-003754.rush", 3718, 148, 3757, 3767, 3775),
    ] {
        let dir = format!("recordings/live-{session}/run-{run:02}");
        replay_observations(
            Path::new(&dir),
            Some(clip),
            start,
            len,
            start..first,
            |i, c, d| {
                if (first..shot).contains(&i) {
                    assert!(c.flight.swing.is_some() && d.frame.laser_top.is_some());
                    assert_eq!((d.action, d.reason), (Action::Wait, "coast"));
                }
                if i == shot {
                    assert_eq!(d.action, Action::Transfer);
                    assert!(d.frame.healing_y.is_some() && d.frame.laser_top.is_some());
                }
                if (shot + 1..=hit).contains(&i) {
                    assert!(!d.action.press() && c.flight.swing.is_none());
                    if i == hit {
                        assert!(!d.action.down());
                    }
                }
            },
        )?;
    }
    // A shield can disappear for one frame in the same glow. Keep this
    // successful landing rather than issuing a speculative transfer.
    replay_observations(
        Path::new("recordings/live-26/run-05"),
        Some("healing-004366.rush"),
        4331,
        125,
        4331..4456,
        |i, _, d| {
            if i == 4449 {
                assert!(d.frame.grounded());
            }
        },
    )
}

#[test]
#[ignore = "requires live-26 healing clips and CUDA"]
fn repeated_frames_during_healing_preserve_the_release_and_next_shot() -> Result<()> {
    for (run, clip, start, len, first, release, shot, end) in [
        (2, "healing-007733.rush", 7698, 82, 7736, 7739, 7743, 7756),
        (3, "healing-007723.rush", 7688, 79, 7727, 7729, 7744, 7748),
        (4, "healing-005042.rush", 5007, 104, 5052, 5074, 5088, 5098),
    ] {
        let dir = format!("recordings/live-26/run-{run:02}");
        replay_observations(
            Path::new(&dir),
            Some(clip),
            start,
            len,
            start..first,
            |i, c, d| {
                if (first..release).contains(&i) {
                    assert_eq!(d.action, Action::Hold, "{run} frame {i}");
                    if run != 2 {
                        assert!(c.flight.swing.is_some());
                    }
                } else if i == release {
                    assert_eq!(d.action, Action::Release);
                    assert_eq!(
                        d.reason,
                        if run == 2 {
                            "tap-complete"
                        } else {
                            "swing-release"
                        }
                    );
                } else if (release + 1..shot).contains(&i) {
                    assert_eq!(d.action, Action::Wait);
                } else if i == shot {
                    assert!(d.anchor.is_some());
                    assert_eq!(
                        d.action,
                        if run == 2 {
                            Action::Grapple
                        } else {
                            Action::Transfer
                        }
                    );
                } else if (shot + 1..end).contains(&i) {
                    // A proposed shot cannot establish an attachment in footage
                    // where Space was never pressed.
                    assert!(c.flight.swing.is_none());
                    assert_eq!(d.action, Action::Hold);
                } else if i == end {
                    assert_eq!(d.action, Action::Release);
                }
            },
        )?;
    }
    Ok(())
}

#[test]
#[ignore = "requires live-25 run 3, healing-004160.rush and CUDA"]
fn rising_healing_crosses_after_an_earlier_hook_exit() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-25/run-03"),
        Some("healing-004160.rush"),
        4124,
        92,
        0..4167,
        |i, controller, d| match i {
            4157 => assert_eq!(d.frame.hook, Some((228, 288))),
            4167..=4174 => {
                assert_eq!(d.action, Action::Hold);
                assert!(controller.flight.swing.as_ref().unwrap().following_heal);
            }
            4175 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
            4176..=4192 => assert_eq!((d.action, d.reason), (Action::Wait, "coast")),
            4193 => {
                assert_eq!(d.anchor, Some(609));
                assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"));
            }
            4194..=4197 => assert_eq!(d.action, Action::Hold),
            4198 => assert_eq!(d.action, Action::Release),
            4199.. => assert!(!d.action.down() && controller.flight.swing.is_none()),
            _ => {}
        },
    )
}

#[test]
#[ignore = "requires live-24 full archive, focus log and CUDA"]
fn healing_at_the_apex_after_the_hook_has_left() -> Result<()> {
    let mut catches = 0;
    let mut shot = false;
    replay_observations(
        Path::new("recordings/live-24/run-01"),
        Some("frames.rush"),
        0,
        12012,
        0..11974,
        |i, controller, d| {
            if matches!(d.action, Action::Grapple | Action::Transfer) {
                shot = true;
            }
            if shot && controller.flight.swing.is_some() {
                catches += 1;
                shot = false;
            }
            match i {
                11946 => assert_eq!(d.reason, "attached"),
                11974..=11975 => {
                    assert!(d.frame.hook.is_none() && d.frame.face.is_none());
                    assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
                }
                11976 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
                11977..=11989 => {
                    assert!(controller.flight.swing.is_some());
                    assert_eq!((d.action, d.reason), (Action::Wait, "coast"));
                }
                11990 => {
                    assert_eq!((d.anchor, d.frame.healing_y), (Some(650), Some(399)));
                    assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"));
                }
                // There was no such shot in the recording. Hold through input
                // latency, then release without counting a new attachment.
                11991..=11993 => assert_eq!(d.action, Action::Hold),
                11994 => assert_eq!(d.action, Action::Release),
                11995.. => assert_eq!(d.action, Action::Wait),
                _ => {}
            }
            assert_eq!(d.reason == "stationary", i == 12011);
        },
    )?;
    assert_eq!(catches, 114);
    Ok(())
}

#[test]
#[ignore = "requires live-10 annotations, damage-006502.rush and CUDA"]
fn healing_during_transfer() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-10/run-01"),
        Some("damage-006502.rush"),
        6466,
        41,
        6466..6476,
        |i, controller, d| match i {
            6469 => assert_eq!(d.action, Action::Transfer),
            6476 => {
                // The glow starts before the crosses cover her face.
                assert_eq!(d.frame.face, Some((305, 472)));
                assert_eq!(d.frame.feet, Some((289, 504)));
                assert!(controller.flight.swing.is_none());
                assert_eq!((d.action, d.reason), (Action::Hold, "await-hook"));
            }
            6477 => {
                assert!(d.frame.feet.is_none() && controller.flight.swing.is_none());
                assert_eq!((d.action, d.reason), (Action::Hold, "settling-hook"));
            }
            6478..=6497 => {
                assert!(controller.flight.swing.is_some());
                assert_eq!((d.action, d.reason), (Action::Hold, "tracking-hook"));
            }
            6498 => {
                assert!(d.frame.hook.is_none());
                assert_eq!((d.action, d.reason), (Action::Release, "lost-player"));
            }
            6499.. => assert_eq!(d.action, Action::Wait),
            _ => {}
        },
    )
}

#[test]
#[ignore = "requires live-12 annotations, healing-005170.rush and CUDA"]
fn healing_during_swing() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-12/run-01"),
        Some("healing-005170.rush"),
        5135,
        105,
        5135..5184,
        |i, controller, d| {
            if (5174..=5221).contains(&i) {
                assert!(
                    d.frame.healing_y.is_some(),
                    "missing healing crosses at {i}"
                );
            }
            match i {
                5159 => assert_eq!(d.action, Action::Grapple),
                5166 => assert_eq!(d.reason, "attached"),
                5173..=5178 | 5182..=5183 => assert_eq!(d.reason, "tracking-hook"),
                5179..=5181 => {
                    assert!(d.frame.hook.is_some() && d.frame.feet.is_some());
                    assert_eq!((d.action, d.reason), (Action::Hold, "attached"));
                }
                5189..=5190 => {
                    // Two visible poses between occlusions must preserve
                    // the same swing and release deadline.
                    assert!(d.frame.hook.is_none());
                    assert!(d.frame.face.is_some() && d.frame.feet.is_some());
                    assert!(controller.flight.swing.as_ref().unwrap().following_heal);
                    assert_eq!((d.action, d.reason), (Action::Hold, "attached"));
                }
                5184..=5188 | 5191..=5200 => {
                    assert!(d.frame.hook.is_none() && d.frame.feet.is_none());
                    assert_eq!(
                        (d.action, d.reason),
                        (Action::Hold, "healing-swing"),
                        "frame {i}"
                    );
                }
                5201 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
                5202..=5218 => {
                    assert!(controller.flight.swing.is_some());
                    assert_eq!(d.action, Action::Wait);
                }
                5219 => {
                    assert!(d.frame.face.is_none() && d.frame.feet.is_none());
                    assert_eq!(d.anchor, Some(602));
                    assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"));
                }
                // The recorded player never fired this shot. No latch can be
                // confirmed from the remaining frames, and no retry is safe.
                5220.. => assert!(!d.action.press() && controller.flight.swing.is_none()),
                _ => {}
            }
        },
    )
}

#[test]
#[ignore = "requires live-13 annotations, healing-004202.rush and CUDA"]
fn healing_during_a_successful_landing() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-13/run-01"),
        Some("healing-004202.rush"),
        4167,
        126,
        4167..4293,
        |i, controller, d| match i {
            4192 => assert_eq!(d.action, Action::Grapple),
            4205..=4211 => {
                assert!(d.frame.hook.is_some() && d.frame.feet.is_some());
                assert_eq!((d.action, d.reason), (Action::Hold, "attached"));
            }
            4212..=4229 => {
                assert!(d.frame.hook.is_none() && d.frame.healing_y.is_some());
                assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
            }
            4230 => {
                assert_eq!((d.action, d.reason), (Action::Release, "swing-release"));
                assert!(d.landing.is_some_and(|(_, clear)| clear));
            }
            4231..=4254 => assert_eq!(d.action, Action::Wait),
            4255..=4257 => assert!(d.frame.grounded()),
            4258 => assert!(controller.flight.swing.is_none() && d.state == State::Running),
            4279 => assert_eq!(d.action, Action::Jump),
            _ => {}
        },
    )
}

#[test]
#[ignore = "requires live-17 and live-18 observations"]
fn first_grapples_survive_a_heal_and_a_low_catch() -> Result<()> {
    // The recorded pose keeps falling after the old release. A moving
    // hook can support a hold up to its exit, never a second press.
    for (dir, unchanged, press, missing, exit) in [
        ("recordings/live-17/run-01", 2615, 2610, 2615, 2633),
        ("recordings/live-18/run-02", 6970, 6996, 7003, 7026),
    ] {
        let mut checked = 0;
        replay_observations(Path::new(dir), None, 0, 0, 0..unchanged, |i, c, d| {
            // The flat crest calls for a later tap. In the old footage
            // Ade already left the ground before that tap becomes due.
            if (6970..=6971).contains(&i) {
                assert_eq!(d.action, Action::Wait);
            }
            if i == press {
                assert_eq!(d.action, Action::Grapple);
            }
            if i == missing {
                assert!(c.flight.swing.is_none());
                assert_eq!((d.action, d.reason), (Action::Hold, "settling-hook"));
            } else if (missing + 1..exit).contains(&i) {
                assert!(c.flight.swing.is_some());
                assert_eq!(
                    (d.action, d.reason),
                    (Action::Hold, "tracking-hook"),
                    "frame {i}"
                );
                checked += 1;
            } else if i == exit {
                assert!(d.frame.hook.is_none());
                assert_eq!((d.action, d.reason), (Action::Release, "lost-player"));
            } else if i > exit {
                assert_eq!(d.action, Action::Wait);
            }
        })?;
        assert_eq!(checked, exit - missing - 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires live-19 run 1, ending-001935.rush and CUDA"]
fn healing_on_the_approach_to_a_gap() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-19/run-01"),
        Some("ending-001935.rush"),
        1935,
        120,
        0..2016,
        |i, _, d| {
            if (2003..=2028).contains(&i) {
                assert!(
                    d.frame.healing_y.is_some() && d.frame.grounded(),
                    "frame {i}"
                );
            }
            match i {
                2016 => {
                    assert_eq!(d.frame.support, Some((209, 424)));
                    assert_eq!((d.action, d.reason), (Action::Jump, "gap-route"));
                }
                2022 => assert_eq!((d.action, d.reason), (Action::Release, "tap-complete")),
                // The original footage never took this jump. Do not retry
                // while the player runs off the lip in the recording.
                2017.. => assert!(!d.action.press(), "duplicate press at {i}"),
                _ => {}
            }
        },
    )
}

#[test]
#[ignore = "requires all three live-21 runs, their final healing clips and CUDA"]
fn healing_while_turning_after_release() -> Result<()> {
    for (run, clip, start, size, press, anchor, release) in [
        (1, "healing-004377.rush", 4341, 139, 4382, 607, 4392),
        (2, "healing-008505.rush", 8469, 61, 8509, 593, 8514),
        (3, "healing-004256.rush", 4220, 139, 4261, 600, 4266),
    ] {
        let dir = format!("recordings/live-21/run-{run:02}");
        replay_observations(
            Path::new(&dir),
            Some(clip),
            start,
            size,
            0..press,
            |i, _, d| {
                if (press - 3..=press).contains(&i) {
                    assert!(
                        d.frame.face.is_some() && d.frame.feet.is_some(),
                        "frame {i}"
                    );
                    assert!(!d.frame.grounded());
                }
                if i == press {
                    assert!(d.frame.healing_y.is_some());
                    assert_eq!(d.anchor, Some(anchor));
                    assert_eq!((d.action, d.reason), (Action::Transfer, "next-chandelier"));
                } else if (press + 1..release).contains(&i) {
                    assert_eq!(d.action, Action::Hold, "frame {i}");
                } else if i == release {
                    // The original input never fired the new shot.
                    assert!(d.frame.hook.is_none());
                    assert_eq!((d.action, d.reason), (Action::Release, "lost-player"));
                } else if i > release {
                    assert!(!d.action.press(), "unexpected retry at {i}");
                }
            },
        )?;
    }
    Ok(())
}
