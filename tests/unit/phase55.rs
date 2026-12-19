use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark};
use anyhow::Result;
use std::{fs, path::Path};

#[test]
fn disputed_window_requires_real_geometry_and_respects_missed_progress() {
    let mut scene = Scene::fixture(&[
        Mark {
            kind: GAP,
            left: 209,
            right: 750,
            ..Default::default()
        },
        Mark {
            kind: ANCHOR,
            left: 644,
            right: 726,
            ..Default::default()
        },
    ]);
    let sample = |dt: f64, y, x| {
        let mut f = Frame {
            t: 1. + dt,
            active: true,
            face: Some((287, y)),
            feet: Some((287, y + 42)),
            anchor: Some(x),
            ..Default::default()
        };
        f.motion.speed = Some(836.);
        f
    };
    let poses = [
        sample(0., 369, 713),
        sample(0.020, 385, 699),
        sample(0.042249, 399, 685),
    ];
    let mut d = Controller::default().step(&scene, 0, 0, true);
    d.anchor = Some(685);
    d.frame = poses[2];
    d.evidence = belief::Estimate {
        cadence: [0.10, 0.72, 0.18, 0.],
        target: Some(1),
        modes: [0., 0., 0., 1.],
        progress: Some(1),
        sigma: 1.,
        spread: 5.,
        hp: Some(50),
        ..Default::default()
    };
    let evaluate = |scene: &Scene, d| planner::window::evaluate(scene, &poses, d, 685, 836.);
    let comparison = evaluate(&scene, d);
    assert!(comparison.wait.lost > comparison.now.lost);
    assert!(comparison.advance && comparison.scenarios == 12);
    assert!(comparison.wait.fatal <= 1.);
    let mut unsafe_pose = d;
    unsafe_pose.evidence.progress = Some(0);
    assert!(!evaluate(&scene, unsafe_pose).advance);
    unsafe_pose = d;
    unsafe_pose.evidence.target = None;
    assert!(!evaluate(&scene, unsafe_pose).advance);
    d.evidence.ambiguous = true;
    assert!(!evaluate(&scene, d).advance);
    d.evidence.ambiguous = false;
    scene = Scene::fixture(&[]);
    assert!(!evaluate(&scene, d).advance);
}

#[test]
fn safety_resets_evidence_and_balances_the_key() {
    let scene = Scene::fixture(&[Mark {
        kind: FLOOR,
        left: 209,
        right: 751,
        ..Default::default()
    }]);
    for reason in ["focus", "stale", "unknown-screen", "lost-terrain"] {
        let mut c = Controller::new(Policy::predictive(true));
        let mut view = scene.clone();
        c.step(&view, 0, 0, true);
        c.flight.held = Some((Action::Transfer, 0.));
        if reason == "unknown-screen" {
            view.overflow = 1;
        }
        if reason == "lost-terrain" {
            view = Scene::fixture(&[]);
        }
        let d = c.step(
            &view,
            16000,
            if reason == "stale" { 200000 } else { 16000 },
            reason != "focus",
        );
        assert_eq!((d.action, d.reason), (Action::Release, reason));
        assert!(c.flight.held.is_none());
        assert!(!c.step(&scene, 217000, 217000, true).action.down());
    }
}

#[test]
#[ignore = "requires the five local live-27 archives, frames.csv and CUDA"]
fn phase55_live27_regressions() -> Result<()> {
    let mut detector = Detector::new(physics::REFERENCE, None)?;
    let mut pixels = vec![0; physics::REFERENCE.bytes()];
    for (index, expected) in [9903, 6288, 9638, 10030, 7178].into_iter().enumerate() {
        let run = index + 1;
        let dir = format!("recordings/live-27/run-{run:02}");
        let path = Path::new(&dir);
        let csv = fs::read_to_string(path.join("frames.csv"))?;
        let mut replay = Replay::open(&path.join("frames.rush"))?;
        let mut c = Controller::new(Policy::predictive(true));
        let mut down = false;
        let mut count = 0;
        for (i, line) in csv.lines().skip(1).enumerate() {
            let f: Vec<_> = line.split(',').take(5).collect();
            let m = replay.next(Some(&mut pixels))?.unwrap();
            assert_eq!(
                (i, m.timestamp_us, m.observed_us),
                (f[0].parse()?, f[1].parse()?, f[2].parse()?)
            );
            let s = detector.detect(Input::Replay(&pixels), None)?;
            let d = c.step(&s, m.timestamp_us, m.observed_us, f[4].parse()?);
            assert_eq!(down, matches!(d.action, Action::Hold | Action::Release));
            down = d.action.down();
            assert_eq!(d.reason == "stationary", i + 1 == expected);
            match (run, i) {
                (1, 2207 | 2831 | 4963) | (3, 8145) | (4, 8869) | (5, 1955) => {
                    assert!(d.frame.grounded())
                }
                (1, 4934..=4936) | (2, 6136..=6143) => assert_eq!(d.action, Action::Hold),
                (1, 4937) | (3, 9599) => {
                    assert_eq!((d.action, d.reason), (Action::Release, "swing-release"))
                }
                (1, 9316 | 9722) | (4, 9912) => assert_eq!(d.action, Action::Transfer),
                (1, 9882) => assert!(d.comparison.scenarios > 0 && !d.comparison.supported),
                (2, 6135) => assert_eq!(d.reason, "healing-transfer"),
                (2, 6256) => assert!(!d.action.down()),
                (3, 9583) => assert!(d.evidence.exit),
                (3, 9600) => assert_eq!(d.reason, "coast"),
                (3, 9618) => assert!(d.comparison.wait.lost > d.comparison.now.lost),
                (4, 8837) => assert_eq!((s.hp, d.action, d.reason), (14, Action::Jump, "obstacle")),
                (4, 8854) => assert!(d.frame.feet.unwrap().1 < 510),
                (4, 8925) => assert_eq!(s.hp, 13),
                (4, 10029) => assert_eq!(s.hp, 0),
                (5, 7157) => assert!(
                    d.comparison.wait.lost > d.comparison.now.lost && d.comparison.scenarios == 12
                ),
                (5, 7159) => assert!(!d.action.press()),
                _ => {}
            }
            if run == 2 && matches!(i, 6139 | 6140) {
                assert!(d.evidence.projectile);
                assert!(
                    d.frame
                        .hook
                        .unwrap()
                        .1
                        .abs_diff(if i == 6139 { 233 } else { 208 })
                        <= 2
                );
            }
            if run == 2 && i == 6143 {
                assert!(d.evidence.latch);
            }
            count += 1;
        }
        assert_eq!(count, expected);
        assert!(!down && replay.next(None)?.is_none());
    }
    Ok(())
}
