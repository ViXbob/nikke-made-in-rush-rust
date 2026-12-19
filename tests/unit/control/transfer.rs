//! Rebuild the approach from live observations, then use actual CUDA
//! detections for the HP clips. No recorded actions drive the policy.
use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark, kind};
use anyhow::Result;
use std::{fs, path::Path};

#[path = "transfer/hazards.rs"]
mod hazards;
#[path = "transfer/healing.rs"]
mod healing;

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
