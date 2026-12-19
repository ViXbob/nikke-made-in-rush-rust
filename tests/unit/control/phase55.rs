//! Full-session Phase 5.5 replays and shared frame alignment checks.
use super::*;
use crate::recording::Replay;
use crate::vision::{Detector, Input, Mark};
use anyhow::Result;
use std::{fs, path::Path};

#[path = "phase55/recovery.rs"]
mod recovery;
#[path = "phase55/timing.rs"]
mod timing;

#[test]
#[ignore = "requires the five local live-27 archives, frames.csv and CUDA"]
fn phase55_live27_regressions() -> Result<()> {
    for (index, expected) in [9903, 6288, 9638, 10030, 7178].into_iter().enumerate() {
        let run = index + 1;
        replay_phase55(27, run, expected, |i, s, d, _| {
            check_live27(run, i, s, d);
        })?;
    }
    Ok(())
}

fn replay_phase55(
    session: usize,
    run: usize,
    expected: usize,
    mut check: impl FnMut(usize, &Scene, &Decision, &str),
) -> Result<()> {
    let mut detector = Detector::new(physics::REFERENCE, None)?;
    let mut pixels = vec![0; physics::REFERENCE.bytes()];
    let dir = format!("recordings/live-{session:02}/run-{run:02}");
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
        check(i, &s, &d, line);
        count += 1;
    }
    assert_eq!(count, expected);
    assert!(!down && replay.next(None)?.is_none());
    Ok(())
}

fn check_live27(run: usize, i: usize, s: &Scene, d: &Decision) {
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
        (5, 7157) => {
            assert!(d.comparison.wait.lost > d.comparison.now.lost && d.comparison.scenarios == 12)
        }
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
}

#[test]
#[ignore = "requires all three live-28 archives, frames.csv and CUDA"]
fn phase55_live28_healing_and_transfers() -> Result<()> {
    for (run, count) in [(1, 10512), (2, 3792), (3, 11965)] {
        let mut deadline = None;
        replay_phase55(28, run, count, |i, _, d, line| {
            // All decisions outside the recovery interval should retain
            // the live actions, including the long shot in the record run.
            if run != 2 || !(3626..=3652).contains(&i) {
                assert_eq!(
                    format!("{:?}", d.action),
                    line.split(',').nth(11).unwrap(),
                    "run {run}, frame {i}"
                );
            }
            match (run, i) {
                (2, 3625) => deadline = d.deadline,
                (2, 3626..=3628) => {
                    if i == 3626 {
                        assert_eq!(d.frame.motion.speed, None);
                        assert!(d.frame.face.is_none() && d.frame.feet.is_none());
                    }
                    assert!(d.anchor.is_none() && d.frame.laser_top.is_some());
                    assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
                    assert_eq!(d.deadline, deadline);
                    assert!(d.frame.t < deadline.unwrap());
                }
                (2, 3629) => {
                    assert_eq!((d.action, d.reason), (Action::Release, "swing-release"));
                    assert!(d.frame.t >= deadline.unwrap());
                }
                (2, 3630..=3646) => assert_eq!((d.action, d.reason), (Action::Wait, "coast")),
                (2, 3647) => assert_eq!(
                    (d.action, d.reason, d.anchor),
                    (Action::Transfer, "healing-transfer", Some(603))
                ),
                (2, 3648..=3651) => assert_eq!(d.action, Action::Hold),
                (2, 3652) => assert_eq!(d.action, Action::Release),
                (3, 10461) => assert_eq!(d.reason, "window-transfer"),
                (3, 10469) => assert!(d.evidence.latch),
                _ => {}
            }
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "requires the five live-29 archives and original focus logs"]
fn phase55_live29_no_lost_shots() -> Result<()> {
    for (index, count) in [12410, 6940, 4239, 6201, 5121].into_iter().enumerate() {
        let run = index + 1;
        replay_phase55(29, run, count, |i, _, d, line| {
            let live = line.split(',').nth(11).unwrap();
            let changed = matches!((run,i),(2,6777..=6797|6893..=6904)|(3,4216..=4225)|(4,6178..=6187)|(5,1455..=1475|1576..=1595|5072..=5106));
            if !changed {
                assert_eq!(format!("{:?}", d.action), live, "run {run} frame {i}");
            }
            match (run, i) {
                (2, 6775) => assert!(
                    d.frame.face.is_some()
                        && d.frame.healing_y.is_some()
                        && d.action == Action::Transfer
                ),
                (2, 6777..=6796) => {
                    assert_eq!(d.action, Action::Hold);
                    if i == 6784 {
                        assert!(!d.evidence.latch);
                    }
                    if i == 6785 {
                        assert!(d.evidence.latch);
                    }
                }
                (2, 6797 | 6896) | (5, 1583 | 5081) => assert_eq!(d.action, Action::Release),
                (2, 6902) => assert_eq!((d.action, d.reason), (Action::Grapple, "blink-grapple")),
                (3, 4216) | (4, 6178) => {
                    assert_eq!((d.action, d.reason), (Action::Transfer, "window-transfer"));
                    assert!(d.comparison.wait.lost > 0.4 && d.evidence.progress == Some(2));
                }
                (3, 4217) | (4, 6179) => assert!(!d.action.press()),
                (5, 1455) => assert_eq!(d.action, Action::Grapple),
                (5, 1465 | 1590) => assert!(!d.action.press()),
                (5, 1576) => {
                    assert!(d.frame.feet.is_none() && d.evidence.blink);
                    assert_eq!((d.action, d.reason), (Action::Jump, "blink-obstacle"));
                }
                (5, 5072..=5080) => assert_eq!(d.action, Action::Hold),
                (5, 5098) => assert_eq!(d.reason, "healing-transfer"),
                _ => {}
            }
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "requires all five live-30 archives, frame timing and CUDA"]
fn phase55_live30_recovery_and_record_run() -> Result<()> {
    for (index, count) in [8166, 7438, 13344, 11780, 9521].into_iter().enumerate() {
        let n = index + 1;
        let mut release_at = None;
        replay_phase55(30, n, count, |i, _, d, line| {
            let live = line.split(',').nth(11).unwrap();
            if !matches!((n,i),(1,8120..=8149)|(2,7283..=7313|7408..=7412)|(4,11759..=11767)|(5,9499..=9509))
            {
                assert_eq!(format!("{:?}", d.action), live, "run {n}, frame {i}");
            }
            match (n, i) {
                (1, 8119) | (2, 7282) => release_at = d.deadline,
                (1, 8120..=8123) | (2, 7283..=7291) => {
                    if matches!((n, i), (1, 8120) | (2, 7283)) {
                        assert!(d.evidence.recent_heal);
                    }
                    assert_eq!(d.action, Action::Hold);
                    assert_eq!(d.deadline, release_at);
                    assert!(d.frame.t < release_at.unwrap());
                }
                (1, 8124) | (2, 7292) => {
                    assert_eq!(d.reason, "swing-release");
                    assert!(d.frame.t >= release_at.unwrap());
                }
                (1, 8145) | (2, 7306) => {
                    assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"))
                }
                (2, 7408) => {
                    assert!(d.action == Action::Jump && d.frame.grounded() && d.evidence.blink)
                }
                (2, 7410) => assert!(!d.action.press()),
                (4, 4445) => assert_eq!(d.action, Action::Hold),
                (4, 4453) => assert!(d.evidence.latch),
                (4, 11759) | (5, 9499) => {
                    assert_eq!((d.action, d.reason), (Action::Transfer, "window-transfer"));
                    assert!(
                        !d.comparison.supported && d.comparison.now.lost < d.comparison.wait.lost
                    );
                }
                (1, 8149) | (2, 7313) | (4, 11767) | (5, 9509) => {
                    assert_eq!(d.action, Action::Release)
                }
                _ => {}
            }
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "requires the five local live-31 archives, frames.csv and CUDA"]
fn phase55_live31_transfers_healing_and_rush() -> Result<()> {
    for (index, count) in [6705, 11918, 12446, 10780, 10781].into_iter().enumerate() {
        let run = index + 1;
        let mut deadline = None;
        replay_phase55(31, run, count, |i, _, d, line| {
            let changed = match (run, i) {
                (1, 6683) | (2, 11894) => {
                    assert_eq!(d.reason, "window-transfer");
                    assert!(d.comparison.now.lost < d.comparison.wait.lost);
                    assert!(d.comparison.wait.lost > 0.25);
                    Some(Action::Transfer)
                }
                (2, 7187) => {
                    assert!(d.evidence.latch);
                    deadline = d.deadline;
                    None
                }
                (2, 7192..=7205) => {
                    assert_eq!(d.reason, "attached");
                    assert_eq!(d.deadline, deadline);
                    Some(Action::Hold)
                }
                (2, 7206) => {
                    assert_eq!(d.reason, "swing-release");
                    assert!(d.frame.t >= deadline.unwrap());
                    Some(Action::Release)
                }
                (2, 7225) => Some(Action::Transfer),
                (2, 7254..=7255 | 7273..=7284) => Some(Action::Wait),
                (4, 6439) => {
                    deadline = d.deadline;
                    None
                }
                (4, 6444) => {
                    assert_eq!(d.reason, "pending-grapple");
                    assert_eq!(d.deadline, deadline);
                    assert_eq!(d.evidence.progress, Some(0));
                    assert!(!d.evidence.latch);
                    Some(Action::Hold)
                }
                (4, 6445..=6461) => {
                    if i == 6445 {
                        assert!(d.evidence.latch);
                    }
                    Some(Action::Hold)
                }
                (1, 6684..=6690) | (2, 7226..=7233 | 11895..=11904) => Some(Action::Hold),
                (1, 6691) | (2, 7234 | 11905) | (4, 6462) => Some(Action::Release),
                _ => None,
            };
            if let Some(expected) = changed {
                assert_eq!(d.action, expected, "run {run}, frame {i}");
            } else {
                assert_eq!(
                    format!("{:?}", d.action),
                    line.split(',').nth(11).unwrap(),
                    "run {run}, frame {i}"
                );
            }
        })?;
    }
    Ok(())
}
