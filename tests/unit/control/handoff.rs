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
fn repeated_hook_grace_requires_the_same_fresh_owned_swing() {
    for case in [
        "repeat",
        "overdue",
        "ambiguous",
        "missing",
        "unowned",
        "deadline",
        "v5",
    ] {
        let (s, mut f, mut d) = clipped("paired");
        d.frame.t = 1.143577;
        d.frame.hook = Some((222, 289));
        d.frame.healing_y = Some(440);
        let e = &mut d.evidence.support;
        e.hook = belief::Visibility::Repeated;
        e.distinct = false;
        e.hook_age = d.frame.t - 1.13;
        let deadline = f.trace().release_by;
        match case {
            "overdue" => {
                d.frame.t = 1.155;
                e.hook_age = 0.025;
            }
            "ambiguous" => d.evidence.ambiguous = true,
            "missing" => d.frame.hook = None,
            "unowned" => f.held = None,
            "deadline" => d.frame.t = deadline.unwrap(),
            "v5" => d.evidence.learned.as_mut().unwrap().schema = 5,
            _ => {}
        }
        let next = reconcile(&mut f, &s, d);
        assert_eq!(
            next.is_some_and(|(a, _)| a == Action::Hold),
            case == "repeat",
            "{case}"
        );
        assert_eq!(f.trace().release_by, deadline);
        if case == "deadline" {
            assert_eq!(next, Some((Action::Release, "swing-release")));
        }
        if case == "repeat" {
            d.frame.t = 1.155;
            d.evidence.support.hook_age = 0.025;
            assert!(reconcile(&mut f, &s, d).is_none());
        }
    }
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

// Live-36 run 3 approached the bottom edge of the fitted speed domain.
// Keep the raw latch unsupported even if the online correction is large.
fn unfitted(case: &str) -> (Scene, Flight, Decision) {
    let s = Scene::fixture(&[mark(FLOOR, 277, 751, 591)]);
    let mut f = Flight {
        held: Some((Action::Grapple, 0.)),
        ..Default::default()
    };
    let mut d = Controller::new(Policy::predictive(true)).step(&s, 0, 0, true);
    d.frame.t = 0.121663;
    d.frame.hook = Some((445, 289));
    d.frame.motion.speed = Some(536.);
    let mut m = trained(d.frame);
    m.schema = if case == "v3" { 3 } else { 4 };
    if case != "raw" {
        m.speed = 646.71;
    }
    d.evidence.learned = Some(m);
    f.evidence = d.evidence;
    f.latch(d.frame, false);
    f.freeze_release(&d);
    assert_eq!(f.trace().fit, None);
    assert_eq!(f.trace().release_by, Some(0.640));
    let before = case == "before exit";
    for (t, head, foot, y) in [(0.521624, 419, 442, 444), (0.536250, 408, 434, 432)] {
        d.frame.t = t;
        d.frame.face = Some((287, head));
        d.frame.feet = Some((287, foot));
        d.frame.healing_y = Some(y);
        d.frame.hook = before.then_some((if head == 419 { 245 } else { 224 }, 289));
        let e = &mut d.evidence.support;
        e.hook = if !before {
            belief::Visibility::Exited
        } else if head == 419 {
            belief::Visibility::Measured
        } else {
            belief::Visibility::Clipped
        };
        e.rising = true;
        e.distinct = !(case == "one sample" && head == 408);
        e.overlap = case != "unrelated";
        let next = f.update(&s, &[d.frame; 3], d, head);
        assert_eq!((next.action, next.landing), (Action::Hold, None));
    }
    d.frame.t = 0.555899;
    d.frame.face = None;
    d.frame.feet = None;
    d.frame.hook = None;
    d.frame.healing_y = Some(406);
    d.evidence.support.hook = belief::Visibility::Exited;
    d.evidence.support.distinct = true;
    (s, f, d)
}

#[test]
fn no_curve_needed_to_preserve_an_observed_rise_through_the_deadline() {
    for case in ["before exit", "after exit", "raw"] {
        let (s, mut f, mut d) = unfitted(case);
        let mut prev = Frame::default();
        for (micros, y, reason) in [
            (555899, 406, "healing-swing"),
            (569880, 406, "healing-grace"),
            (584518, 393, "healing-swing"),
            (605576, 374, "healing-swing"),
            (619975, 357, "healing-swing"),
            (640746, 326, "swing-release"),
        ] {
            d.frame.t = f64::from(micros) * 1e-6;
            d.frame.healing_y = Some(y);
            d.evidence.support.distinct = d.frame.healing_y != prev.healing_y;
            d.evidence.support.overlap = micros <= 605576;
            let next = f
                .reconcile(
                    &s,
                    &[Frame::default(), prev, d.frame],
                    d,
                    Default::default(),
                )
                .unwrap();
            assert_eq!(next.reason, reason, "{case} at {micros}");
            assert_eq!(
                next.action,
                if micros < 640000 {
                    Action::Hold
                } else {
                    Action::Release
                }
            );
            assert_eq!(f.trace().release_by, Some(0.640));
            assert!(f.trace().fit.is_none() && next.landing.is_none());
            prev = d.frame;
        }
        assert!(f.held.is_none());
        assert!(reconcile(&mut f, &s, d).is_none());
    }
}

#[test]
fn unsupported_speed_does_not_justify_a_hold_by_itself() {
    for case in [
        "v3",
        "one sample",
        "unrelated",
        "falling",
        "implausible",
        "feet",
        "missing",
        "uncertain exit",
        "detached",
        "stale",
        "expired repeat",
        "rush",
        "dead",
    ] {
        let (mut s, mut f, mut d) = unfitted(case);
        match case {
            "falling" => d.frame.healing_y = Some(455),
            "implausible" => d.frame.healing_y = Some(290),
            "feet" => d.frame.feet = Some((287, 584)),
            "missing" => d.frame.healing_y = None,
            "uncertain exit" => d.evidence.support.hook = belief::Visibility::Missing,
            "detached" => d.evidence.support.hook = belief::Visibility::Contradiction,
            "stale" => d.frame.t += 0.05,
            "expired repeat" => {
                assert_eq!(reconcile(&mut f, &s, d).unwrap().0, Action::Hold);
                d.evidence.support.distinct = false;
                d.frame.t += 0.030;
            }
            "rush" => {
                s.rush = 90;
                d.rush = true;
            }
            "dead" => s.hp = 0,
            _ => {}
        }
        let sample = f.reconcile(&s, &[d.frame; 3], d, Default::default());
        assert!(sample.is_none_or(|x| x.action == Action::Release), "{case}");
    }
}
