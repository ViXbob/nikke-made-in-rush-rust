//! Rebuild the approach from live observations, then use actual CUDA
//! detections for the HP clips. No recorded actions drive the policy.
use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark, kind};
use anyhow::Result;
use std::{fs, path::Path};

#[test]
#[ignore = "requires live-22, live-25 and live-26 rabbit damage clips and CUDA"]
fn jumps_before_grouped_rabbits() -> Result<()> {
    for (session, run, start, len, hit, jump) in [
        (22, 3, 6464, 126, 6499, 6486),
        (25, 4, 6869, 125, 6904, 6892),
        (26, 1, 7801, 121, 7836, 7824),
        (26, 5, 7022, 126, 7057, 7046),
    ] {
        let dir = format!("recordings/live-{session}/run-{run:02}");
        let file = format!("damage-{hit:06}.rush");
        replay_observations(
            Path::new(&dir),
            Some(&file),
            start,
            len,
            start..jump,
            |i, _, d| {
                if i == jump {
                    assert_eq!(d.action, Action::Jump);
                    assert!(d.frame.grounded());
                } else if (jump + 1..=hit).contains(&i) {
                    assert!(!d.action.press(), "second jump at {i}");
                    if i == hit {
                        assert!(!d.action.down());
                    }
                } else if session == 22 {
                    // The recorded collision led to a blink on the next
                    // laser jump. Reacquire only after three measured faces.
                    match i {
                        6571 => assert_eq!(d.action, Action::Jump),
                        6572 => assert_eq!(d.action, Action::Release),
                        6573..=6581 => assert_eq!(d.action, Action::Wait),
                        6582 => {
                            assert_eq!(d.anchor, Some(397));
                            assert_eq!((d.action, d.reason), (Action::Grapple, "blink-grapple"));
                        }
                        6583..=6585 => {
                            assert_eq!((d.action, d.reason), (Action::Hold, "pending-grapple"))
                        }
                        6586 => assert_eq!(d.action, Action::Release),
                        _ => {}
                    }
                }
            },
        )?;
    }
    Ok(())
}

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
#[ignore = "requires all five live-23 frame archives, focus logs and CUDA"]
fn full_runs_preserve_catches_and_recover_missed_windows() -> Result<()> {
    let mut gpu = Detector::new(physics::REFERENCE, None)?;
    let mut pixels = vec![0; physics::REFERENCE.bytes()];
    let mut confirmed = 0;
    let mut rush = 0;
    let mut closing = 0;
    for (index, count) in [6881, 4272, 8633, 10603, 9640].into_iter().enumerate() {
        let run = index + 1;
        let dir = format!("recordings/live-23/run-{run:02}");
        let mut video = Replay::open(&Path::new(&dir).join("frames.rush"))?;
        assert_eq!(video.format.size, physics::REFERENCE);
        let log = fs::read_to_string(Path::new(&dir).join("frames.csv"))?;
        let mut rows = log.lines();
        let header: Vec<_> = rows.next().unwrap().split(',').collect();
        let mut controller = Controller::default();
        let mut shot = None;
        let mut down = false;
        for i in 0..count {
            let values: Vec<_> = rows.next().unwrap().split(',').collect();
            let field = |name| values[header.iter().position(|&h| h == name).unwrap()];
            let sample = video.next(Some(&mut pixels))?.expect("missing frame");
            assert_eq!(field("frame").parse::<usize>()?, i);
            assert_eq!(sample.timestamp_us, field("capture_us").parse::<u64>()?);
            assert_eq!(sample.observed_us, field("observed_us").parse::<u64>()?);
            let scene = gpu.detect(Input::Replay(&pixels), None)?;
            let d = controller.step(
                &scene,
                sample.timestamp_us,
                sample.observed_us,
                field("focused").parse()?,
            );
            assert_eq!(
                d.reason == "stationary",
                i + 1 == count,
                "run {run} frame {i}"
            );
            assert_eq!(
                down,
                matches!(d.action, Action::Hold | Action::Release),
                "run {run} frame {i}"
            );
            down = d.action.down();
            // Compare every original action outside the changed windows.
            // No recorded key or controller state enters the decision.
            let action = match (run, i) {
                (1, 6766..=6767 | 6836..=6838) | (4, 719..=720) => "Hold",
                (1, 6768 | 6839 | 6848) | (2, 4227) | (3, 8620) | (4, 721 | 10590) | (5, 9627) => {
                    "Release"
                }
                (1, 6843) => {
                    assert_eq!((d.anchor, d.reason), (Some(407), "blink-grapple"));
                    "Grapple"
                }
                (1, 6844..=6847)
                | (2, 4207..=4226)
                | (3, 8613..=8619)
                | (4, 10581..=10589)
                | (5, 9619..=9626) => "Hold",
                (3, 8612) | (4, 10580) | (5, 9618) => {
                    assert_eq!(d.reason, "closing-transfer");
                    "Transfer"
                }
                (5, 6505..=6514) => "Wait",
                _ => field("action"),
            };
            assert_eq!(format!("{:?}", d.action), action, "run {run} frame {i}");
            match (run, i) {
                (1, 6836..=6855) => {
                    assert!(d.frame.face.is_some(), "blink frame {i}");
                    assert_eq!(d.frame.feet.is_some(), i < 6839);
                }
                (2, 4207..=4211) => {
                    assert_eq!(d.reason, "pending-grapple");
                    assert!(controller.flight.swing.is_none());
                }
                (2, 4212) => assert_eq!(d.reason, "tracking-hook"),
                (3, 7097) => assert!(d.frame.face.is_none(), "bright coin trail"),
                (4, 10523) => assert_eq!(d.reason, "closing-transfer"),
                (5, 6487) => assert_eq!(scene.gold, 1404),
                _ => {}
            }
            // Count only catches that also had a latch on the recorded
            // key hold. A proposed shot cannot prove a new attachment.
            match field("action") {
                "Grapple" | "Transfer" => shot = Some((d.rush, d.reason)),
                "Release" => shot = None,
                "Hold"
                    if matches!(
                        field("reason"),
                        "attached" | "tracking-hook" | "healing-swing"
                    ) =>
                {
                    assert!(controller.flight.swing.is_some(), "run {run} frame {i}");
                    if let Some((in_rush, reason)) = shot.take() {
                        confirmed += 1;
                        rush += usize::from(in_rush);
                        closing += usize::from(reason == "closing-transfer");
                    }
                }
                _ => {}
            }
        }
        assert!(rows.next().is_none() && video.next(None)?.is_none());
        assert!(!down && controller.flight.held.is_none());
    }
    assert_eq!((confirmed, rush, closing), (310, 34, 12));
    Ok(())
}

// These old runs stayed on the floor during Rush. Preserve every other
// recorded action in the unchanged range and check each new tap exactly.
fn rush_taps(dir: &Path) -> &'static [(usize, usize)] {
    match dir.to_str().unwrap() {
        "recordings/live-16/run-01" => &[(2068, 2075), (5330, 5337)],
        "recordings/live-18/run-01" => &[(6287, 6293)],
        "recordings/live-18/run-02" => &[(4485, 4492), (6512, 6518)],
        "recordings/live-19/run-02" => &[(3991, 3998)],
        "recordings/live-21/run-02" => &[(4266, 4273), (6726, 6732)],
        "recordings/live-21/run-03" => &[(3112, 3118)],
        "recordings/live-22/run-02" => &[(3278, 3285)],
        "recordings/live-22/run-03" => &[(5773, 5780)],
        _ => &[],
    }
}

fn replay_observations(
    dir: &Path,
    file: Option<&str>,
    start: usize,
    expected: usize,
    unchanged: std::ops::Range<usize>,
    mut check: impl FnMut(usize, &Controller, Decision),
) -> Result<()> {
    let mut video = if let Some(file) = file {
        let clip = Replay::open(&dir.join(file))?;
        let gpu = Detector::new(clip.format.size, None)?;
        let pixels = vec![0; clip.format.size.bytes()];
        Some((clip, gpu, pixels))
    } else {
        assert_eq!(expected, 0);
        None
    };
    let mut controller = Controller::default();
    // Restore the rest of the run from its boxes, including the approach.
    let frames = fs::read_to_string(dir.join("frames.csv"))?;
    let segment = start..start + expected;
    let mut marks = vec![Vec::new(); frames.lines().count() - 1];
    for row in fs::read_to_string(dir.join("objects.csv"))?.lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        let frame = fields[0].parse::<usize>()?;
        if segment.contains(&frame) {
            continue;
        }
        let kind = (1..kind::KIND_COUNT as i32)
            .find(|&k| kind::name(k) == fields[3])
            .expect("unknown object class");
        marks[frame].push(Mark {
            kind,
            left: fields[4].parse()?,
            top: fields[5].parse()?,
            right: fields[6].parse()?,
            bottom: fields[7].parse()?,
            quality: fields[8].parse()?,
        });
    }
    let mut lines = frames.lines();
    let header: Vec<_> = lines.next().unwrap().split(',').collect();
    let mut count = 0;
    for (i, line) in lines.enumerate() {
        let values: Vec<_> = line.split(',').collect();
        let field = |name| values[header.iter().position(|&h| h == name).unwrap()];
        let capture = field("capture_us").parse()?;
        let observed = field("observed_us").parse()?;
        assert_eq!(field("frame").parse::<usize>()?, i);
        let scene = if !segment.contains(&i) {
            let mut s = Scene::fixture(&marks[i]);
            s.hp = field("hp_pct").parse().unwrap_or(-1);
            s.fragments = field("fragments").parse().unwrap_or(-1);
            s.rush = field("rush_pct").parse().unwrap_or(-1);
            s.total_score = field("total_score").parse().unwrap_or(-1);
            s.overflow = field("overflow").parse()?;
            s
        } else {
            let (clip, gpu, pixels) = video.as_mut().unwrap();
            let sample = clip.next(Some(pixels))?.expect("missing clip frame");
            assert_eq!(
                (sample.timestamp_us, sample.observed_us),
                (capture, observed)
            );
            count += 1;
            gpu.detect(Input::Replay(pixels), None)?
        };
        let d = controller.step(&scene, capture, observed, field("focused") == "true");
        if let Some(&(start, end)) = rush_taps(dir).iter().find(|&&(a, b)| (a..=b).contains(&i)) {
            assert!(d.rush && field("action") == "Wait");
            let expected = if i == start {
                assert!(d.frame.face.is_some() && d.frame.support.is_some());
                (Action::Jump, "rush-lane")
            } else if i == end {
                (Action::Release, "tap-complete")
            } else {
                (Action::Hold, "jump-tap")
            };
            assert_eq!((d.action, d.reason), expected, "Rush frame {i}");
        } else if unchanged.contains(&i) {
            assert_eq!(format!("{:?}", d.action), field("action"), "frame {i}");
        }
        if i >= start {
            check(i, &controller, d);
        }
    }
    assert_eq!(count, expected);
    if let Some((mut clip, _, _)) = video {
        assert!(clip.next(None)?.is_none());
    }
    assert!(controller.flight.held.is_none());
    Ok(())
}

#[test]
#[ignore = "requires live-22 observations, three ending clips and CUDA"]
fn repeated_coin_grid_and_both_closing_chandelier_windows() -> Result<()> {
    for (run, file, start, len, unchanged) in [
        (1, "ending-003727.rush", 3727, 118, 0..3844),
        (2, "ending-006510.rush", 6510, 121, 6529..6611),
        (3, "ending-006662.rush", 6662, 120, 5480..6745),
    ] {
        let dir = format!("recordings/live-22/run-{run:02}");
        let mut checked = false;
        replay_observations(
            Path::new(&dir),
            Some(file),
            start,
            len,
            unchanged,
            |i, _, d| match (run, i) {
                (1, 3843) => assert_eq!(d.frame.motion.step, Some(37)),
                (1, 3844) => {
                    assert_ne!(d.reason, "stationary");
                    checked = true;
                }
                (2, 6611) => {
                    assert_eq!(d.anchor, Some(633));
                    assert_eq!((d.action, d.reason), (Action::Transfer, "closing-transfer"));
                    checked = true;
                }
                (3, 6744) => assert_eq!(d.action, Action::Wait),
                (3, 6745) => {
                    assert_eq!(d.anchor, Some(406));
                    assert_eq!(d.action, Action::Grapple);
                    checked = true;
                }
                _ if checked => assert!(!d.action.press(), "retry in run {run} at {i}"),
                _ => {}
            },
        )?;
        assert!(checked);
    }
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
#[ignore = "requires live-13 annotations, damage-007001.rush and CUDA"]
fn closing_windows_over_a_laser_and_the_final_gap() -> Result<()> {
    let mut shots = Vec::new();
    replay_observations(
        Path::new("recordings/live-13/run-01"),
        Some("damage-007001.rush"),
        6966,
        124,
        6966..6993,
        |i, _, d| {
            if d.reason == "closing-transfer" {
                assert_eq!(d.action, Action::Transfer);
                assert_eq!(d.plan.unwrap().now(), Action::Transfer);
                shots.push((i, d.anchor.unwrap()));
            }
            if i > 7401 {
                assert!(!d.action.press(), "retry at {i}");
            }
        },
    )?;
    // The clip covers the laser. The final gap is in the remaining boxes.
    assert_eq!(shots, [(6993, 616), (7401, 619)]);
    Ok(())
}

#[test]
#[ignore = "requires live-16 observations"]
fn high_speed_obstacles_before_the_last_gap() -> Result<()> {
    let mut takeoff = None;
    let mut checked = 0;
    replay_observations(
        Path::new("recordings/live-16/run-01"),
        None,
        0,
        0,
        0..6042,
        |i, _, d| {
            if i == 6042 {
                assert_eq!((d.action, d.reason), (Action::Jump, "edge-obstacle"));
                assert_eq!(d.landing, Some((712, false)));
                assert!(d.shield && d.plan.unwrap().risk > 0);
                takeoff = Some(d.frame.t);
            }
            if i == 6049 {
                assert_eq!(d.action, Action::Release);
            }
            // Check only the terrain. The logged player did not take this route.
            if let Some(t) = takeoff
                && (0.453..=0.553).contains(&(d.frame.t - t))
            {
                assert!(
                    d.frame.support.is_some() && !d.frame.obstacle && d.frame.laser_top.is_none()
                );
                checked += 1;
            }
        },
    )?;
    assert_eq!(checked, 6);
    Ok(())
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
#[ignore = "requires live-18 observations"]
fn unbroken_high_speed_descent_over_the_final_gap() -> Result<()> {
    let mut transferred = false;
    replay_observations(
        Path::new("recordings/live-18/run-01"),
        None,
        0,
        0,
        0..7084,
        |i, _, d| {
            if i == 7084 {
                assert_eq!(d.anchor, Some(676));
                assert_eq!((d.action, d.reason), (Action::Transfer, "closing-transfer"));
                assert_eq!(d.plan.unwrap().now(), Action::Transfer);
                transferred = true;
            }
            if i > 7084 {
                assert!(!d.action.press(), "unexpected retry at frame {i}");
            }
        },
    )?;
    assert!(transferred);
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
#[ignore = "requires live-19 run 2, ending-004628.rush and CUDA"]
fn healing_in_flight_and_motion_through_laser_damage() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-19/run-02"),
        Some("ending-004628.rush"),
        4628,
        120,
        0..4690,
        |i, _, d| {
            if (4690..=4710).contains(&i) {
                assert!(
                    d.frame.face.is_some() && d.frame.feet.is_some(),
                    "frame {i}"
                );
            }
            if i >= 4714 {
                assert_ne!(d.reason, "stationary", "frame {i}");
                assert!(d.frame.motion.speed.is_some_and(|v| v > 450.0));
            }
            match i {
                4690 => assert_eq!((d.action, d.reason), (Action::Release, "tap-complete")),
                4698 => {
                    assert!(d.frame.healing_y.is_some());
                    assert_eq!((d.action, d.reason), (Action::Grapple, "chandelier"));
                }
                4699..=4710 => assert_eq!(d.action, Action::Hold),
                4711 => assert_eq!((d.action, d.reason), (Action::Release, "lost-player")),
                4746 => assert_eq!(d.frame.motion.step, Some(13)),
                4747 => assert_eq!((d.action, d.reason), (Action::Wait, "lost-player")),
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
