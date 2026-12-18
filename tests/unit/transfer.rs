//! Rebuild the approach from live observations, then use actual CUDA
//! detections for the HP clips. No recorded actions drive the policy.
use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark, kind};
use anyhow::Result;
use std::{fs, path::Path};

fn replay_clip(
    dir: &Path,
    file: &str,
    start: usize,
    expected: usize,
    unchanged_until: usize,
    mut check: impl FnMut(usize, &Controller, Decision),
) -> Result<()> {
    let mut clip = Replay::open(&dir.join(file))?;
    let mut gpu = Detector::new(clip.format.size, None)?;
    let mut pixels = vec![0; clip.format.size.bytes()];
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
            let sample = clip.next(Some(&mut pixels))?.expect("missing clip frame");
            assert_eq!(
                (sample.timestamp_us, sample.observed_us),
                (capture, observed)
            );
            count += 1;
            gpu.detect(Input::Replay(&pixels), None)?
        };
        let d = controller.step(&scene, capture, observed, field("focused") == "true");
        if (start..unchanged_until).contains(&i) {
            assert_eq!(format!("{:?}", d.action), field("action"), "frame {i}");
        }
        if segment.contains(&i) {
            check(i, &controller, d);
        }
    }
    assert_eq!(count, expected);
    assert!(clip.next(None)?.is_none());
    assert!(controller.flight.held.is_none());
    Ok(())
}

#[test]
#[ignore = "requires live-10 annotations, damage-006502.rush and CUDA"]
fn healing_during_transfer() -> Result<()> {
    replay_clip(
        Path::new("recordings/live-10/run-01"),
        "damage-006502.rush",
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
    replay_clip(
        Path::new("recordings/live-12/run-01"),
        "healing-005170.rush",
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
    replay_clip(
        Path::new("recordings/live-13/run-01"),
        "healing-004202.rush",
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
