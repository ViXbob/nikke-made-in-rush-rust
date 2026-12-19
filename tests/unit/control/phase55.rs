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
fn laser_handoff_requires_current_healing_and_a_bounded_hold() {
    let beam = Mark {
        kind: LASER,
        left: 209,
        right: 751,
        top: 553,
        bottom: 587,
        ..Default::default()
    };
    let marker = |t, dy: i32| {
        let mut f = Frame {
            t,
            active: true,
            face: Some((276, 323 - dy)),
            feet: Some((274, 365 - dy)),
            healing_y: Some(345 - dy),
            laser_top: Some(553),
            ..Default::default()
        };
        f.motion.speed = Some(756.);
        f
    };
    let mut last = marker(0.570, 24);
    last.face = None;
    last.feet = None;
    last.motion.speed = None;
    for case in [
        "dropout",
        "measured",
        "stale",
        "two misses",
        "bad speed",
        "early",
        "expired",
        "shield",
        "short laser",
        "no beam",
        "no exit",
        "no marker",
        "repeat",
        "falling",
        "not held",
        "Rush",
        "zero HP",
        "unconfirmed",
        "classic",
    ] {
        let mut f = [marker(0.530, 0), marker(0.547, 12), last];
        let mut s = Scene::fixture(&[beam]);
        let mut history = history::Estimate {
            feet: Some(330),
            healing: Some(320),
            recently_shielded: false,
        };
        let mut flight = Flight {
            held: Some((Action::Grapple, 0.)),
            ..Default::default()
        };
        flight.evidence.policy = Policy::predictive(true);
        let mut latch = marker(0.100, 0);
        latch.hook = Some((389, 288));
        flight.latch(latch);
        flight.swing.as_mut().unwrap().hook_at_edge = true;
        match case {
            "measured" => f[2].motion.speed = Some(756.),
            "stale" => f[0].t -= 0.08,
            "two misses" => f[1].motion.speed = None,
            "bad speed" => f[2].motion.speed = Some(1400.),
            "early" => f.iter_mut().for_each(|p| p.t -= 0.15),
            "expired" => f.iter_mut().for_each(|p| p.t += 0.06),
            "shield" => history.recently_shielded = true,
            "short laser" => s = Scene::fixture(&[Mark { right: 430, ..beam }]),
            "no beam" => f[1].laser_top = None,
            "no exit" => flight.swing.as_mut().unwrap().hook_at_edge = false,
            "no marker" => f[2].healing_y = None,
            "repeat" => f[2].healing_y = f[1].healing_y,
            "falling" => f[2].healing_y = Some(360),
            "not held" => flight.held = None,
            "Rush" => s.rush = 50,
            "zero HP" => s.hp = 0,
            "unconfirmed" => flight.swing = None,
            "classic" => flight.evidence.policy = Policy::default(),
            _ => {}
        }
        let mut out = Controller::default().step(&s, 0, 0, true);
        out.frame = f[2];
        let result = flight.bridge(&s, &f, out, history);
        assert_eq!(
            result.map(|d| (d.action, d.reason)),
            matches!(case, "dropout" | "measured").then_some((Action::Hold, "healing-swing")),
            "{case}"
        );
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
fn upper_projectile_may_hide_briefly_but_cannot_confirm_or_renew_itself() {
    let beam = Scene::fixture(&[Mark {
        kind: LASER,
        left: 209,
        right: 751,
        ..Default::default()
    }]);
    let sample = |t, x, h, y| {
        let mut f = Frame {
            t,
            active: true,
            anchor: Some(x),
            hook: h,
            healing_y: Some(y),
            ..Default::default()
        };
        f.motion.speed = Some(800.);
        f
    };
    let arc = [
        sample(0.06, 524, Some((439, 222)), 408),
        sample(0.075, 509, None, 424),
        sample(0.09, 495, None, 441),
    ];
    assert!(Flight::transfer_progress(&beam, &arc, 0.09));
    assert!(!Flight::transfer_progress(&beam, &arc, 0.101));
    assert!(!Flight::transfer_progress(&Scene::fixture(&[]), &arc, 0.09));
    let mut missing = arc;
    missing[0].hook = None;
    assert!(!Flight::transfer_progress(&beam, &missing, 0.09));
    let pair = [
        sample(0.113, 480, Some((429, 289)), 460),
        sample(0.134, 452, Some((400, 288)), 482),
        sample(0.140, 452, Some((400, 288)), 482),
    ];
    assert!(Flight::transfer_progress(&beam, &pair, 0.14));
    assert!(!Flight::transfer_progress(&beam, &pair, 0.211));
    let mut stray = pair;
    stray[0].hook = Some((452, 289));
    assert!(!Flight::transfer_progress(&beam, &stray, 0.140));
}

#[test]
fn a_late_approach_is_actionable_only_with_measured_multi_tick_progress() {
    let scene = Scene::fixture(&[
        Mark {
            kind: GAP,
            left: 209,
            right: 750,
            ..Default::default()
        },
        Mark {
            kind: ANCHOR,
            left: 596,
            right: 676,
            ..Default::default()
        },
    ]);
    let sample = |t, y, x| Frame {
        t,
        active: true,
        face: Some((284, y)),
        feet: Some((280, y + 40)),
        anchor: Some(x),
        ..Default::default()
    };
    let poses = [
        sample(0.0, 328, 674),
        sample(0.011, 347, 661),
        sample(0.036, 382, 636),
    ];
    let mut d = Controller::default().step(&scene, 0, 0, true);
    d.anchor = Some(636);
    d.frame = poses[2];
    d.evidence = belief::Estimate {
        cadence: [0.18, 0.65, 0.17, 0.],
        target: Some(1),
        modes: [0., 0., 0., 1.],
        progress: Some(2),
        sigma: 1.4,
        spread: 5.6,
        hp: Some(65),
        ..Default::default()
    };
    let decide = |q| planner::window::evaluate(&scene, &poses, q, 636, 707.).advance;
    assert!(decide(d));
    for ticks in [None, Some(1), Some(0)] {
        d.evidence.progress = ticks;
        assert!(!decide(d));
    }
    d.evidence.progress = Some(2);
    d.evidence.cadence = [0., 1., 0., 0.];
    assert!(!decide(d));
}

#[test]
fn blinking_runner_needs_a_recent_plan_and_the_same_measured_table() {
    let road = |x, quality| {
        Scene::fixture(&[
            Mark {
                kind: FLOOR,
                left: 209,
                right: 751,
                ..Default::default()
            },
            Mark {
                kind: OBSTACLE,
                top: 553,
                bottom: 596,
                left: x - 22,
                right: x + 23,
                quality,
            },
        ])
    };
    let scene = road(490, 99);
    let mut start = Controller::default().step(&scene, 0, 0, true);
    start.evidence.policy = Policy::predictive(true);
    start.evidence.blink = true;
    start.evidence.modes = [1., 0., 0., 0.];
    start.frame.t = 1.;
    start.frame.face = Some((284, 542));
    start.frame.feet = Some((282, 592));
    start.frame.motion.speed = Some(600.);
    start.state = State::Running;
    start.plan = Some(planner::Plan {
        next: Action::Jump,
        delay_ms: 33,
        expanded: 1,
        depth: 1,
        utility: 0,
        risk: 0,
    });
    for case in [
        "valid",
        "expired",
        "no plan",
        "unsupported",
        "no blink",
        "predicted",
        "shift",
        "unmeasured",
        "untrusted",
    ] {
        let mut approach = blink::RunUp::default();
        let mut initial = start;
        if case == "no plan" {
            initial.plan = None;
        }
        approach.observe(&scene, initial);
        let mut next = start;
        next.frame.face = None;
        next.frame.feet = None;
        next.frame.motion.step = Some(20);
        next.frame.t += 0.033;
        let mut table = road(470, 99);
        match case {
            "expired" => next.frame.t = 1.25,
            "unsupported" => next.frame.support = None,
            "no blink" => next.evidence.blink = false,
            "predicted" => table = road(470, 0),
            "shift" => table = road(446, 96),
            "unmeasured" => next.frame.motion.step = None,
            "untrusted" => next.evidence.modes[0] = 0.5,
            _ => {}
        }
        let mut flight = Flight::default();
        let action = approach.recover(&table, next, &mut flight);
        if case == "valid" {
            assert_eq!(action.unwrap().action, Action::Jump);
        } else {
            assert!(action.is_none(), "{case}");
        }
    }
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
fn first_cross_on_a_rising_swing_requires_a_recent_gain_and_a_long_gap() {
    let gap = Mark {
        kind: GAP,
        left: 209,
        right: 750,
        ..Default::default()
    };
    let scene = Scene::fixture(&[gap]);
    let mut f = Frame {
        active: true,
        t: 0.1,
        hook: Some((389, 288)),
        ..Frame::default()
    };
    f.motion.speed = Some(756.);
    for case in [
        "confirmed",
        "no gain",
        "short",
        "old",
        "falling",
        "shield",
        "too far",
        "late",
    ] {
        let mut flight = Flight {
            held: Some((Action::Transfer, 0.)),
            ..Default::default()
        };
        flight.evidence.policy = Policy::predictive(true);
        flight.evidence.recent_heal = case != "no gain";
        flight.latch(f);
        flight.swing.as_mut().unwrap().hook_at_edge = true;
        let s = if case == "short" {
            Scene::fixture(&[Mark { right: 600, ..gap }])
        } else {
            scene.clone()
        };
        let mut recent = [
            Frame {
                t: 0.52,
                hook: None,
                face: Some((285, 324)),
                feet: Some((285, 349)),
                ..f
            },
            Frame {
                t: 0.54,
                hook: None,
                face: Some((285, 313)),
                feet: Some((285, 355)),
                ..f
            },
            Frame {
                t: 0.56,
                hook: None,
                healing_y: Some(322),
                ..f
            },
        ];
        match case {
            "old" => recent[0].t -= 0.08,
            "late" => recent.iter_mut().for_each(|p| p.t += 0.08),
            "falling" => recent[1].face = Some((285, 340)),
            "too far" => recent[2].healing_y = Some(270),
            _ => {}
        }
        let estimate = history::Estimate {
            feet: Some(351),
            healing: None,
            recently_shielded: case == "shield",
        };
        let mut out = Controller::default().step(&s, 0, 0, true);
        out.frame = recent[2];
        let result = flight.bridge(&s, &recent, out, estimate);
        assert_eq!(
            result.map(|p| p.action),
            (case == "confirmed").then_some(Action::Hold),
            "{case}"
        );
    }
}

#[test]
fn one_healing_repeat_can_bridge_a_grapple_without_confirming_it() {
    let sample = |t, x, lamp, y| {
        let mut f = Frame {
            active: true,
            t,
            hook: Some((x, 289)),
            anchor: Some(lamp),
            healing_y: Some(y),
            ..Default::default()
        };
        f.motion.speed = Some(750.);
        f
    };
    let recent = [
        sample(0.050, 417, 471, 445),
        sample(0.067, 405, 458, 447),
        sample(0.082, 405, 458, 447),
    ];
    let scene = Scene::fixture(&[]);
    let mut flight = Flight {
        airborne: true,
        held: Some((Action::Grapple, 0.)),
        ..Default::default()
    };
    assert!(!flight.pending_grapple(&scene, &recent, 0.082));
    flight.evidence.policy = Policy::predictive(true);
    assert_eq!(
        flight.occluded_hold(&scene, &recent),
        Some("pending-grapple")
    );
    assert!(flight.swing.is_none());
    assert!(!flight.pending_grapple(&scene, &recent, 0.136));
    assert!(!flight.pending_grapple(&scene, &recent, 0.020));
    for case in ["repeat", "stray", "no marker", "no hook", "moving marker"] {
        let mut bad = recent;
        match case {
            "repeat" => bad[0] = bad[1],
            "stray" => bad[0].hook = Some((447, 288)),
            "no marker" => bad[0].healing_y = None,
            "no hook" => bad[2].hook = None,
            "moving marker" => bad[2].healing_y = Some(451),
            _ => unreachable!(),
        }
        assert!(flight.occluded_hold(&scene, &bad).is_none(), "{case}");
    }
}

#[test]
fn repeated_descent_requires_matching_scroll_and_a_closing_window() {
    let scene = Scene::fixture(&[Mark {
        kind: GAP,
        left: 209,
        right: 750,
        ..Default::default()
    }]);
    for (speed, data, progress, cadence) in [
        (
            782.,
            [(0., 703, 343), (0.032, 689, 362), (0.047, 674, 378)],
            1,
            [0.27, 0.53, 0.2, 0.],
        ),
        (
            944.,
            [(0., 695, 292), (0.023, 663, 331), (0.056, 630, 369)],
            2,
            [0.61, 0.39, 0., 0.],
        ),
    ] {
        let frames = data.map(|(t, x, y)| Frame {
            t,
            active: true,
            face: Some((287, y)),
            feet: Some((287, y + 40)),
            anchor: Some(x),
            ..Default::default()
        });
        let x = data[2].1;
        let mut d = Controller::default().step(&scene, 0, 0, true);
        d.anchor = Some(x);
        d.frame = frames[2];
        d.evidence = belief::Estimate {
            target: Some(1),
            modes: [0., 0., 0., 1.],
            progress: Some(progress),
            last_repeat: Some(0.015),
            sigma: 2.,
            spread: 5.5,
            cadence,
            ..Default::default()
        };
        let evaluate = |d| planner::window::evaluate(&scene, &frames, d, x, speed);
        let selected = evaluate(d);
        assert!(selected.advance && selected.now.lost < selected.wait.lost);
        let mut safe = d;
        safe.evidence.cadence = [0., 1., 0., 0.];
        assert!(!evaluate(safe).advance);
        for repeat in [None, Some(-0.01), Some(d.frame.t)] {
            d.evidence.last_repeat = repeat;
            assert!(!evaluate(d).advance);
        }
    }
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
