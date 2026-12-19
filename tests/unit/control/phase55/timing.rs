use super::*;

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
