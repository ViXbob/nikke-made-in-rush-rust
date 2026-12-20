use super::*;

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
        flight.latch(latch, false);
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
        out.evidence = flight.evidence;
        let original_deadline = flight.deadline(&out);
        let result = flight.reconcile(&s, &f, out, history);
        let expected = match case {
            "dropout" | "measured" => Some((Action::Hold, "healing-swing")),
            "expired" | "Rush" => {
                if case == "Rush" {
                    assert_eq!(original_deadline, Some(0.455));
                }
                assert!(f[2].t >= original_deadline.unwrap() && flight.held.is_none());
                Some((Action::Release, "swing-release"))
            }
            _ => None,
        };
        assert_eq!(result.map(|d| (d.action, d.reason)), expected, "{case}");
    }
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
    assert!(Flight::default().transfer_progress(&beam, &arc, 0.09));
    assert!(!Flight::default().transfer_progress(&beam, &arc, 0.101));
    assert!(!Flight::default().transfer_progress(&Scene::fixture(&[]), &arc, 0.09));
    let mut missing = arc;
    missing[0].hook = None;
    assert!(!Flight::default().transfer_progress(&beam, &missing, 0.09));
    let pair = [
        sample(0.113, 480, Some((429, 289)), 460),
        sample(0.134, 452, Some((400, 288)), 482),
        sample(0.140, 452, Some((400, 288)), 482),
    ];
    assert!(Flight::default().transfer_progress(&beam, &pair, 0.14));
    assert!(!Flight::default().transfer_progress(&beam, &pair, 0.211));
    let mut stray = pair;
    stray[0].hook = Some((452, 289));
    assert!(!Flight::default().transfer_progress(&beam, &stray, 0.140));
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
        flight.latch(f, false);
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
        out.evidence = flight.evidence;
        let original_deadline = flight.deadline(&out).unwrap();
        let result = flight.reconcile(&s, &recent, out, estimate);
        let expected = match case {
            "confirmed" => Some((Action::Hold, "healing-swing")),
            "late" => {
                assert!(recent[2].t >= original_deadline && flight.held.is_none());
                Some((Action::Release, "swing-release"))
            }
            _ => None,
        };
        assert_eq!(result.map(|d| (d.action, d.reason)), expected, "{case}");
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
        flight.pending_shot(&scene, &recent),
        Some(Pending::Hold("pending-grapple"))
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
        assert!(flight.pending_shot(&scene, &bad).is_none(), "{case}");
    }
}
