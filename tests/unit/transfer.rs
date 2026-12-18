//! Rebuild the approach from live observations, then use actual CUDA
//! detections for the HP clips. No recorded actions drive the policy.
use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark, kind};
use anyhow::Result;
use std::{fs, path::Path};

fn replay_observations(
    dir: &Path,
    file: Option<&str>,
    start: usize,
    expected: usize,
    unchanged_until: usize,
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
        if (start..unchanged_until).contains(&i) {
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
#[ignore = "requires live-10 annotations, damage-006502.rush and CUDA"]
fn healing_during_transfer() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-10/run-01"),
        Some("damage-006502.rush"),
        6466,
        41,
        6476,
        |i, controller, d| match i {
            6469 => assert_eq!(d.action, Action::Transfer),
            6476..=6477 => {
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
        5184,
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
                5173..=5183 => assert_eq!(d.reason, "tracking-hook"),
                5184..=5200 => {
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
        4293,
        |i, controller, d| match i {
            4192 => assert_eq!(d.action, Action::Grapple),
            4205..=4211 => assert_eq!(d.reason, "tracking-hook"),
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
        6993,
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
        6042,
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
