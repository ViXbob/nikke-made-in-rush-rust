//! The visible hook and rotating healing marker have independent clocks.
use super::*;

fn reconcile(f: &mut Flight, s: &Scene, d: Decision) -> Option<(Action, &'static str)> {
    f.reconcile(
        s,
        &[Frame::default(), Frame::default(), d.frame],
        d,
        Default::default(),
    )
    .map(|next| (next.action, next.reason))
}

// Begin with a measured pose/marker overlap while the hook was still
// visible. The last visible sample has no remaining full-pose support.
fn clipped(case: &str) -> (Scene, Flight, Decision) {
    let scene = Scene::fixture(&[mark(FLOOR, 209, 751, 591)]);
    let mut f = Flight {
        held: Some((Action::Grapple, 0.9)),
        ..Default::default()
    };
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame.t = 1.;
    d.frame.hook = Some((380, 289));
    d.frame.motion.speed = Some(900.);
    let mut m = trained(d.frame);
    if case == "checkpoint" {
        m.schema = 2;
    }
    d.evidence.learned = Some(m);
    f.latch(d.frame, false);
    f.freeze_release(&d);
    for (t, hook, y, view, err) in [
        (1.10, 252, 451, belief::Visibility::Measured, -62.),
        (1.13, 222, 440, belief::Visibility::Clipped, -70.),
    ] {
        d.frame.t = t;
        d.frame.hook = Some((hook, 289));
        d.frame.healing_y = Some(y);
        let e = &mut d.evidence.support;
        e.observed = true;
        e.hook = view;
        e.distinct = !(hook == 222 && case == "repeat");
        e.overlap = hook == 252 && case != "no overlap";
        e.aligned = true;
        e.rising = true;
        e.height_error = Some(err);
        e.motion_error = Some(-7.);
        assert_eq!(
            reconcile(&mut f, &scene, d),
            Some((Action::Hold, "tracking-hook"))
        );
    }
    d.frame.t = 1.16;
    d.frame.hook = None;
    d.frame.healing_y = Some(435);
    d.evidence.support.hook = belief::Visibility::Exited;
    d.evidence.support.hook_age = 0.03;
    d.evidence.support.feet_age = 0.16;
    d.evidence.support.distinct = true;
    (scene, f, d)
}

#[test]
fn handoff_requires_distinct_pairs_and_an_expected_exit() {
    for case in ["no overlap", "checkpoint", "repeat", "untracked exit"] {
        let (s, mut f, mut d) = clipped(case);
        if case == "untracked exit" {
            d.evidence.support.hook = belief::Visibility::Missing;
        }
        assert_eq!(reconcile(&mut f, &s, d), None, "{case}");
    }
}

#[test]
fn a_full_pose_after_exit_supersedes_the_old_marker_residual() {
    let (s, mut f, mut d) = clipped("paired");
    d.frame.face = Some((285, 413));
    d.frame.feet = Some((285, 445));
    let next = f.update(&s, &[d.frame; 3], d, 413);
    assert_eq!(next.action, Action::Hold);
    let last = d.frame;
    d.frame.face = None;
    d.frame.feet = None;
    d.frame.t += 0.017;
    d.frame.healing_y = Some(425);
    d.evidence.support.overlap = true;
    d.evidence.support.height_error = Some(10.);
    let signal = f
        .reconcile(&s, &[last, last, d.frame], d, Default::default())
        .unwrap();
    assert_eq!(
        (signal.action, signal.reason),
        (Action::Hold, "healing-swing")
    );
}

#[test]
fn a_visible_body_does_not_negate_a_separated_hook_outside_rush() {
    let (s, mut f, mut d) = clipped("paired");
    d.frame.face = Some((285, 413));
    d.frame.feet = Some((285, 445));
    d.evidence.support.hook = belief::Visibility::Contradiction;
    let up = f.update(&s, &[d.frame; 3], d, 413);
    assert_eq!((up.action, up.reason), (Action::Release, "hook-separated"));
    assert!(f.held.is_none() && f.swing.is_none() && f.attempted);
}

#[test]
fn clipped_bias_is_frozen_until_release_and_contradictions_end_the_hold() {
    for (case, expected) in [
        ("height", "marker-height"),
        ("motion", "marker-motion"),
        ("missing", "marker-missing"),
        ("stale", "marker-expired"),
        ("detached", "hook-separated"),
        ("deadline", "swing-release"),
    ] {
        let (s, mut f, mut d) = clipped(case);
        let deadline = f.deadline(&d).unwrap();
        assert_eq!(
            reconcile(&mut f, &s, d),
            Some((Action::Hold, "healing-swing"))
        );
        // An absolute residual larger than the old raw cutoff can still
        // be consistent with the previously measured bias.
        d.frame.t += 0.017;
        d.frame.healing_y = Some(419);
        d.evidence.support.aligned = false;
        d.evidence.support.height_error = Some(-91.);
        assert_eq!(
            reconcile(&mut f, &s, d),
            Some((Action::Hold, "healing-swing"))
        );
        assert_eq!(f.deadline(&d), Some(deadline));
        d.frame.t += 0.017;
        d.frame.healing_y = Some(396);
        match case {
            // Small change from the previous residual, excessive change
            // from the frozen bias. Do not adapt to a new track.
            "height" => d.evidence.support.height_error = Some(-113.),
            "motion" => d.evidence.support.motion_error = Some(73.),
            "missing" => d.frame.healing_y = None,
            "stale" => d.frame.t += 0.05,
            "detached" => d.evidence.support.hook = belief::Visibility::Contradiction,
            "deadline" => d.frame.t = deadline,
            _ => unreachable!(),
        }
        assert_eq!(
            reconcile(&mut f, &s, d),
            Some((Action::Release, expected)),
            "{case}"
        );
        assert!(f.held.is_none());
        assert_eq!(f.swing.is_none(), case == "detached");
        assert!(reconcile(&mut f, &s, d).is_none());
    }
}

#[test]
fn an_expired_marker_can_only_recover_a_wait_after_release() {
    let (s, mut f, mut d) = clipped("paired");
    assert_eq!(
        reconcile(&mut f, &s, d),
        Some((Action::Hold, "healing-swing"))
    );
    let last = d.frame.t;
    let m = d.evidence.learned.unwrap();
    d.evidence.support.distinct = false;
    d.frame.t = last + f64::from(m.repeat_us) * 1e-6;
    assert_eq!(
        reconcile(&mut f, &s, d),
        Some((Action::Hold, "healing-grace"))
    );
    d.frame.t += 0.000001;
    assert_eq!(
        reconcile(&mut f, &s, d),
        Some((Action::Release, "marker-expired"))
    );
    let estimate = || history::Estimate {
        healing: Some(418),
        ..Default::default()
    };
    d.frame.t = last + 0.034;
    d.frame.healing_y = Some(417);
    let c = f
        .coast_hidden(
            &s,
            &[Frame::default(), Frame::default(), d.frame],
            d,
            estimate(),
        )
        .unwrap();
    assert_eq!((c.action, c.reason), (Action::Wait, "coast"));
    assert!(f.held.is_none());
    d.frame.t += 0.05;
    d.frame.healing_y = None;
    assert!(
        f.coast_hidden(
            &s,
            &[Frame::default(), Frame::default(), d.frame],
            d,
            estimate()
        )
        .is_none()
    );
}

#[test]
fn released_blink_checks_remaining_landmarks_and_cannot_press() {
    for case in ["absent", "face", "shoe", "stale", "mismatch", "no blink"] {
        let (s, mut f, mut d) = clipped("paired");
        d.frame.t = f.deadline(&d).unwrap();
        assert_eq!(
            reconcile(&mut f, &s, d),
            Some((Action::Release, "swing-release"))
        );
        let last = Frame {
            t: d.frame.t + 0.05,
            face: Some((285, 277)),
            feet: Some((285, 301)),
            active: true,
            ..Default::default()
        };
        d.evidence.blink = case != "no blink";
        d.frame.t = last.t + 0.017;
        d.frame.healing_y = None;
        match case {
            "face" => d.frame.face = Some((285, 268)),
            "shoe" => d.frame.feet = Some((285, 292)),
            "stale" => d.frame.t += 0.04,
            "mismatch" => d.frame.face = Some((285, 511)),
            _ => {}
        }
        let result = f.coast_hidden(
            &s,
            &[last, last, d.frame],
            d,
            history::Estimate {
                feet: Some(292),
                ..Default::default()
            },
        );
        assert_eq!(
            result.map(|r| r.action),
            matches!(case, "absent" | "face" | "shoe").then_some(Action::Wait),
            "{case}"
        );
        assert!(f.held.is_none());
    }
}
