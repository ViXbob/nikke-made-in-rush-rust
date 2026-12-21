use super::*;

#[test]
fn a_fatal_coast_requires_the_whole_interval_and_consistent_terrain() {
    use route::Coast::*;
    let gap = mark(GAP, 210, 750, 591);
    let floor = mark(FLOOR, 210, 750, 591);
    for (marks, x, expected) in [
        (vec![gap], 430, FatalGap),
        (vec![floor], 430, Safe),
        (vec![gap, floor], 430, Unknown),
        (vec![gap], 695, Unknown),
        (vec![gap, mark(LASER, 280, 500, 550)], 430, Hazardous),
        (vec![mark(GAP, 380, 750, 591)], 430, Unknown),
        (vec![], 430, Unknown),
    ] {
        assert_eq!(route::coast(&Scene::fixture(&marks), x, 70), expected);
    }
}

fn candidate() -> (Scene, Decision, [Frame; 3]) {
    let mut s = Scene::fixture(&[mark(GAP, 210, 750, 591), mark(ANCHOR, 643, 653, 287)]);
    s.hp = 32;
    s.rush = -1;
    let mut d = Controller::new(Policy::predictive(true)).step(&s, 0, 0, true);
    let sample = |t, x, y, u| Frame {
        t,
        active: true,
        face: Some((272, y)),
        feet: Some((278, u)),
        anchor: Some(x),
        ..Frame::default()
    };
    let f = [
        sample(1., 691, 367, 400),
        sample(1.019, 677, 383, 429),
        sample(1.037, 648, 410, 456),
    ];
    d.anchor = Some(648);
    d.frame = f[2];
    d.evidence.target = Some(23);
    d.evidence.target_samples = 4;
    d.evidence.age = 0.;
    d.evidence.modes = [0., 0., 0., 1.];
    d.evidence.progress = Some(2);
    d.evidence.cadence = [0.2, 0.6, 0.2, 0.];
    d.landing = Some((419, false));
    (s, d, f)
}

#[test]
fn rescue_requires_current_pose_stable_lamp_and_supported_coast() {
    let (scene, d, samples) = candidate();
    let fit = physics::trajectory(823., Some(430)).unwrap();
    let elapsed = fit.0.seconds - 132. / 823.;
    let consider = |s: &Scene, f: &[Frame; 3], d| {
        planner::window::rescue(s, f, d, 823., elapsed, Some(fit), false)
    };
    let g = consider(&scene, &samples, d);
    assert!(g.fire && g.now.possible > 0. && g.wait.possible == 0.);
    assert!(!planner::window::rescue(&scene, &samples, d, 823., elapsed, None, false).fire);
    for case in [
        "unknown",
        "ambiguous",
        "repeat",
        "stale",
        "unsupported",
        "new target",
        "disabled",
        "no pose",
        "wrong direction",
        "missing lamp",
        "second lamp",
        "old hook",
    ] {
        let mut s = scene.clone();
        let mut f = samples;
        let mut changed = d;
        match case {
            "unknown" => changed.landing = None,
            "ambiguous" => changed.evidence.ambiguous = true,
            "repeat" => changed.evidence.progress = Some(0),
            "stale" => changed.evidence.age = 0.1,
            "unsupported" => changed.landing = Some((740, false)),
            "new target" => changed.evidence.target_samples = 1,
            "disabled" => changed.evidence.policy.rescue = false,
            "no pose" => f[1].feet = None,
            "wrong direction" => f[1].face = Some((272, 421)),
            "missing lamp" => s = Scene::fixture(&[mark(GAP, 210, 750, 591)]),
            "second lamp" => s.add_prediction(mark(ANCHOR, 559, 570, 287)),
            _ => s.add_prediction(mark(HOOK, 245, 271, 289)),
        }
        assert!(!consider(&s, &f, changed).fire, "{case}");
    }
}
