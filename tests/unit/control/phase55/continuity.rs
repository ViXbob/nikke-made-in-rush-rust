use super::*;

fn decision(s: &Scene, t: f64) -> Decision {
    let mut d = Controller::new(Policy::predictive(true)).step(s, 0, 0, true);
    d.frame.t = t;
    d
}

fn latched(s: &Scene) -> Flight {
    let mut f = Flight {
        held: Some((Action::Transfer, 0.9)),
        ..Default::default()
    };
    let mut frame = Frame {
        t: 1.,
        hook: Some((420, 288)),
        ..Frame::default()
    };
    frame.motion.speed = Some(740.);
    f.latch(frame, false);
    let mut d = decision(s, 1.);
    d.frame.healing_y = Some(522);
    f.freeze_release(&d);
    f
}

fn hook_sample(t: f64, x: i32) -> Frame {
    Frame {
        active: true,
        t,
        hook: Some((x, 288)),
        anchor: Some(x + 32),
        ..Frame::default()
    }
}

#[test]
fn measured_hook_motion_survives_pose_loss_until_the_scheduled_release() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    let mut flight = latched(&s);
    let deadline = flight.deadline(&decision(&s, 1.)).unwrap();
    let mut recent = [
        hook_sample(1.306, 291),
        hook_sample(1.323, 280),
        hook_sample(1.339, 269),
    ];
    // No lamp-relative track yet. Only the observed positions are
    // available, including past the former age cutoff.
    for (ms, x) in [(349, 258), (350, 258), (354, 247), (370, 236)] {
        recent.rotate_left(1);
        recent[2] = hook_sample(1. + ms as f64 / 1000., x);
        let mut d = decision(&s, recent[2].t);
        d.frame = recent[2];
        assert_eq!(d.evidence.support.hook, belief::Visibility::Missing);
        assert_eq!(flight.pending_shot(&s, &recent), None);
        let next = flight
            .reconcile(&s, &recent, d, Default::default())
            .unwrap();
        assert_eq!((next.action, next.reason), (Action::Hold, "tracking-hook"));
        assert_eq!(flight.deadline(&d), Some(deadline));
        assert_eq!(flight.trace().latched, Some(1.));
    }
    let recent = [
        hook_sample(deadline - 0.034, 244),
        hook_sample(deadline - 0.017, 232),
        hook_sample(deadline, 222),
    ];
    let mut d = decision(&s, deadline);
    d.frame = recent[2];
    let up = flight
        .reconcile(&s, &recent, d, Default::default())
        .unwrap();
    assert_eq!((up.action, up.reason), (Action::Release, "swing-release"));
    assert!(flight.held.is_none());
    assert!(
        flight
            .reconcile(&s, &recent, d, Default::default())
            .is_none()
    );
}

#[test]
fn raw_hook_evidence_rejects_stale_repeats_and_contradictory_motion() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    for case in [
        "one tick",
        "over tick",
        "flat",
        "stale",
        "off row",
        "lamp mismatch",
        "detached",
        "wrong shot",
    ] {
        let mut flight = latched(&s);
        let mut recent = [
            hook_sample(1.380, 290),
            hook_sample(1.400, 277),
            hook_sample(1.416667, 277),
        ];
        let mut d = decision(&s, 1.416667);
        match case {
            "over tick" => recent[2].t += 0.000001,
            "flat" => recent[0] = hook_sample(1.380, 277),
            "stale" => recent[0].t -= 0.1,
            "off row" => recent[2].hook = Some((277, 280)),
            "lamp mismatch" => recent[2].anchor = Some(292),
            "wrong shot" => flight.held = Some((Action::Transfer, 1.2)),
            "detached" => d.evidence.support.hook = belief::Visibility::Contradiction,
            _ => {}
        }
        d.frame = recent[2];
        let result = flight
            .reconcile(&s, &recent, d, Default::default())
            .map(|d| (d.action, d.reason));
        let expected = match case {
            "one tick" => Some((Action::Hold, "tracking-hook")),
            "detached" => Some((Action::Release, "hook-separated")),
            _ => None,
        };
        assert_eq!(result, expected, "{case}");
    }
}

#[test]
fn due_release_without_a_pose_retains_flight_but_detachment_retires_it() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    for detached in [false, true] {
        let mut flight = latched(&s);
        let deadline = flight.deadline(&decision(&s, 1.)).unwrap();
        let mut d = decision(&s, deadline);
        if detached {
            d.evidence.support.hook = belief::Visibility::Contradiction;
        }
        let ended = flight
            .reconcile(&s, &[d.frame; 3], d, Default::default())
            .unwrap();
        assert_eq!(ended.action, Action::Release);
        assert_eq!(
            ended.reason,
            if detached {
                "hook-separated"
            } else {
                "swing-release"
            }
        );
        assert_eq!(flight.swing.is_none(), detached);
        assert!(flight.held.is_none());
        assert_eq!(flight.released, Some(deadline));
        assert!(
            flight
                .reconcile(&s, &[d.frame; 3], d, Default::default())
                .is_none()
        );
    }
}

#[test]
fn visible_confirmed_hook_does_not_expire_at_350_ms_or_retime_a_release() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    let mut flight = latched(&s);
    let deadline = flight.deadline(&decision(&s, 1.)).unwrap();
    for ms in [349, 350, 354] {
        let mut d = decision(&s, 1. + ms as f64 / 1000.);
        d.evidence.support.hook = belief::Visibility::Clipped;
        d.evidence.support.feet_age = 0.4;
        let held = flight
            .reconcile(&s, &[d.frame; 3], d, Default::default())
            .unwrap();
        assert_eq!((held.action, held.reason), (Action::Hold, "tracking-hook"));
        assert_eq!(flight.deadline(&d), Some(deadline));
    }
    let mut d = decision(&s, deadline);
    d.evidence.support.hook = belief::Visibility::Measured;
    let next = flight
        .reconcile(&s, &[d.frame; 3], d, Default::default())
        .unwrap();
    assert_eq!(next.action, Action::Release);
    assert!(flight.held.is_none() && flight.swing.is_some());
    assert!(
        flight
            .reconcile(&s, &[d.frame; 3], d, Default::default())
            .is_none()
    );
}

#[test]
fn coherent_exit_can_bridge_one_tick_but_no_measurement_can_start_another_hold() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    for bad in ["expired", "separated", "wrong hook"] {
        let mut flight = latched(&s);
        let mut d = decision(&s, 1.37);
        d.frame.healing_y = Some(471);
        let support = &mut d.evidence.support;
        support.hook = belief::Visibility::Exited;
        support.rising = true;
        support.aligned = true;
        support.distinct = true;
        assert_eq!(
            flight
                .reconcile(&s, &[d.frame; 3], d, Default::default())
                .unwrap()
                .action,
            Action::Hold
        );
        d.frame.t += 0.010;
        d.evidence.support.distinct = false;
        assert_eq!(
            flight
                .reconcile(&s, &[d.frame; 3], d, Default::default())
                .unwrap()
                .reason,
            "healing-grace"
        );
        d.frame.t += 0.010;
        match bad {
            "expired" => d.frame.healing_y = None,
            "wrong hook" => d.evidence.support.hook = belief::Visibility::Contradiction,
            _ => {
                d.evidence.support.distinct = true;
                d.evidence.support.aligned = false;
                d.frame.healing_y = Some(562);
            }
        }
        assert_eq!(
            flight
                .reconcile(&s, &[d.frame; 3], d, Default::default())
                .unwrap()
                .action,
            Action::Release
        );
        assert!(flight.held.is_none());
        assert!(
            flight
                .reconcile(&s, &[d.frame; 3], d, Default::default())
                .is_none()
        );
    }
}

#[test]
fn hidden_confirmed_swings_obey_scene_safety_before_recovery() {
    for case in ["focus", "stale", "lost-terrain", "unknown-screen", "result"] {
        let mut s = Scene::fixture(&[mark(GAP, 210, 750, 591), person(HEALING, 460)]);
        let mut c = Controller::new(Policy::predictive(true));
        c.flight = latched(&s);
        match case {
            "lost-terrain" => s = Scene::fixture(&[person(HEALING, 460)]),
            "unknown-screen" => s.overflow = 1,
            "result" => s.total_score = 234,
            _ => (),
        }
        let now = 1_354_000;
        let d = c.step(
            &s,
            if case == "stale" { now - 100_001 } else { now },
            now,
            case != "focus",
        );
        assert_eq!((d.action, d.reason), (Action::Release, case));
        assert!(c.flight.swing.is_none() && c.flight.held.is_none());
    }
}
