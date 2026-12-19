use super::*;

#[test]
fn a_healing_flash_can_bridge_a_dispatched_shot_but_cannot_confirm_it() {
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let mut recent = [(0., 456, 532), (0.017, 451, 520), (0.033, 447, 507)].map(|(t, y, x)| {
        let mut f = Frame {
            t,
            healing_y: Some(y),
            anchor: Some(x),
            active: true,
            ..Frame::default()
        };
        f.motion.speed = Some(756.);
        f
    });
    let mut flight = Flight {
        airborne: true,
        ..Default::default()
    };
    assert_eq!(flight.pending_shot(&gap, &recent), None);
    flight.held = Some((Action::Grapple, 0.017));
    assert_eq!(
        flight.pending_shot(&gap, &recent),
        Some(Pending::Hold("pending-grapple"))
    );
    assert!(flight.swing.is_none());
    let mut bad = recent;
    bad[1].healing_y = None;
    assert!(!flight.pending_grapple(&gap, &bad, 0.016));
    bad = recent;
    bad[2].anchor = Some(520);
    assert!(!flight.pending_grapple(&gap, &bad, 0.016));
    assert!(!flight.pending_grapple(&gap, &recent, 0.061));
    recent[2].hook = Some((401, 303));
    assert!(flight.pending_grapple(&gap, &recent, 0.039));
    assert!(!flight.pending_grapple(&gap, &recent, 0.061));
    recent[2].hook = Some((449, 288));
    assert!(flight.pending_grapple(&gap, &recent, 0.084));
    assert!(!flight.pending_grapple(&gap, &recent, 0.136));
    recent[2].hook = Some((395, 288));
    assert!(!flight.pending_grapple(&gap, &recent, 0.084));
}

#[test]
fn healing_recovery_requires_a_confirmed_swing_and_a_visible_exit() {
    let scene = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let frame = |i, x: Option<i32>, y| {
        let mut f = Frame {
            t: f64::from(i) / 60.,
            active: true,
            hook: x.map(|x| (x, 288)),
            healing_y: Some(y),
            ..Default::default()
        };
        f.motion.speed = Some(740.);
        f
    };
    let recent = [
        frame(16, Some(231), 485),
        frame(17, Some(224), 477),
        frame(18, None, 468),
    ];
    let confirmed = || {
        let mut flight = Flight {
            held: Some((Action::Grapple, -0.115)),
            ..Flight::default()
        };
        flight.latch(frame(0, Some(430), 530), false);
        flight
    };
    let flight = confirmed();
    assert_eq!(flight.healing_height(&scene, &recent), Some(468));
    let mut dead = scene.clone();
    dead.hp = 0;
    assert_eq!(flight.healing_height(&dead, &recent), None);
    let mut unheld = confirmed();
    unheld.held = None;
    assert_eq!(unheld.healing_height(&scene, &recent), None);
    let mut unconfirmed = confirmed();
    unconfirmed.swing = None;
    assert_eq!(unconfirmed.healing_height(&scene, &recent), None);
    for case in [
        "mid-screen",
        "falling",
        "missing",
        "stale",
        "unmeasured",
        "late",
    ] {
        let mut bad = recent;
        match case {
            "mid-screen" => {
                bad[0].hook = Some((350, 288));
                bad[1].hook = Some((338, 288));
            }
            "falling" => bad[2].healing_y = Some(490),
            "missing" => bad[1].healing_y = None,
            "stale" => bad[0].t -= 0.1,
            "unmeasured" => bad[2].motion.speed = None,
            _ => bad.iter_mut().for_each(|f| f.t += 1.1),
        }
        assert_eq!(confirmed().healing_height(&scene, &bad), None, "{case}");
    }
}

#[test]
fn apex_flash_requires_an_edge_exit_and_a_nearby_marker_with_a_deadline() {
    let gap = Scene::fixture(&[mark(GAP, 209, 750, 591)]);
    let mut flight = Flight {
        held: Some((Action::Grapple, 0.)),
        ..Flight::default()
    };
    let mut latch = Frame {
        t: 0.095,
        hook: Some((389, 288)),
        ..Frame::default()
    };
    latch.motion.speed = Some(881.);
    flight.latch(latch, false);
    let swing = flight.swing.as_mut().unwrap();
    let pose = Frame {
        face: Some((284, 250)),
        feet: Some((274, 283)),
        t: 0.535,
        ..Frame::default()
    };
    let mut flash = Frame {
        t: 0.570,
        healing_y: Some(291),
        ..Frame::default()
    };
    flash.motion.speed = Some(960.);
    let first = [pose, Frame { t: 0.544, ..pose }, flash];
    assert!(!swing.apex_flash(&gap, &first, false));
    swing.hook_at_edge = true;
    assert!(swing.apex_flash(&gap, &first, false));
    let floor = Scene::fixture(&[mark(FLOOR, 209, 750, 591)]);
    assert!(!swing.apex_flash(&floor, &first, false));
    let mut bad = gap.clone();
    bad.hp = 0;
    assert!(!swing.apex_flash(&bad, &first, false));
    bad.hp = 27;
    bad.rush = 80;
    assert!(!swing.apex_flash(&bad, &first, false));
    for case in ["stale", "falling", "hook", "missing", "distant", "speed"] {
        let mut rows = first;
        match case {
            "stale" => rows[0].t -= 0.1,
            "falling" => rows[1].face = Some((284, 265)),
            "hook" => rows[1].hook = Some((315, 288)),
            "missing" => rows[2].healing_y = None,
            "distant" => rows[2].healing_y = Some(380),
            _ => rows[2].motion.speed = None,
        }
        assert!(!swing.apex_flash(&gap, &rows, false), "{case}");
    }
    let second = [
        first[1],
        flash,
        Frame {
            t: 0.584,
            healing_y: Some(288),
            ..flash
        },
    ];
    assert!(!swing.apex_flash(&gap, &second, false));
    // The observation still looks like an apex flash after the bounded
    // grace. Only the unified transition can authorize a hold.
    let mut late = Flight {
        held: flight.held,
        ..Default::default()
    };
    late.latch(latch, false);
    late.swing.as_mut().unwrap().hook_at_edge = true;
    let mut late_rows = first;
    late_rows[2].t = 0.594;
    assert!(
        late.swing
            .as_ref()
            .unwrap()
            .apex_flash(&gap, &late_rows, false)
    );
    let mut out = Controller::default().step(&gap, 0, 0, true);
    out.frame = late_rows[2];
    let release = late
        .reconcile(&gap, &late_rows, out, Default::default())
        .unwrap();
    assert_eq!(
        (release.action, release.reason),
        (Action::Release, "swing-release")
    );
    for recent in [first, second] {
        assert!(flight.pending_shot(&gap, &recent).is_none());
        let mut out = Controller::default().step(&gap, 0, 0, true);
        out.frame = recent[2];
        let d = flight
            .reconcile(&gap, &recent, out, Default::default())
            .unwrap();
        assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
    }
    let third = [
        flash,
        second[2],
        Frame {
            t: 0.591,
            ..second[2]
        },
    ];
    assert_eq!(flight.healing_height(&gap, &third), Some(288));
    let mut out = Controller::default().step(&gap, 0, 0, true);
    out.frame = third[2];
    let d = flight
        .reconcile(&gap, &third, out, Default::default())
        .unwrap();
    assert_eq!((d.action, d.reason), (Action::Release, "swing-release"));
}

#[test]
fn healing_transfer_requires_a_flying_hook_then_three_settled_samples() {
    let gap = Scene::fixture(&[mark(GAP, 209, 750, 591)]);
    let mut flight = Flight {
        held: Some((Action::Transfer, 0.)),
        airborne: true,
        healing_transfer: true,
        ..Flight::default()
    };
    let sample = |t, lamp, y, hook| {
        let mut f = Frame {
            t,
            active: true,
            healing_y: Some(y),
            anchor: Some(lamp),
            hook,
            ..Frame::default()
        };
        f.motion.speed = Some(930.);
        f
    };
    let mut recent = [
        sample(-0.017, 665, 382, None),
        sample(0., 650, 399, None),
        sample(0.015, 650, 399, None),
    ];
    assert!(Flight::flying_transfer(&gap, &recent, 0.015));
    assert!(!Flight::flying_transfer(&gap, &recent, 0.061));
    for f in [
        sample(0.032, 620, 435, Some((401, 317))),
        sample(0.049, 604, 455, Some((439, 293))),
        sample(0.067, 588, 476, Some((476, 270))),
        sample(0.083, 572, 499, Some((515, 250))),
        sample(0.101, 557, 521, Some((522, 288))),
        sample(0.117, 541, 542, Some((506, 288))),
    ] {
        recent.rotate_left(1);
        recent[2] = f;
        assert_eq!(
            flight.pending_shot(&gap, &recent),
            Some(Pending::Hold("pending-transfer"))
        );
        assert!(flight.swing.is_none());
    }
    assert!(!Flight::flying_transfer(&gap, &recent, 0.136));
    let mut stray = recent;
    stray[2].hook = Some((403, 288));
    assert!(!Flight::flying_transfer(&gap, &stray, 0.117));
    recent.rotate_left(1);
    recent[2] = sample(0.134, 526, 561, Some((491, 288)));
    assert_eq!(flight.pending_shot(&gap, &recent), Some(Pending::Caught));
    assert!(flight.swing.is_none());
    flight.latch(recent[2], false);
    assert_eq!(flight.pending_shot(&gap, &recent), None);
    let mut out = Controller::default().step(&gap, 0, 0, true);
    out.frame = recent[2];
    let d = flight
        .reconcile(&gap, &recent, out, Default::default())
        .unwrap();
    assert_eq!((d.action, d.reason), (Action::Hold, "tracking-hook"));
    assert!(flight.swing.is_some());
}

#[test]
fn healing_transfer_needs_a_hazard_descent_and_an_approaching_chandelier() {
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591), mark(ANCHOR, 597, 607, 287)]);
    let floor = Scene::fixture(&[mark(FLOOR, 209, 751, 591)]);
    let recent = [360, 375, 392].map(|y| Frame {
        healing_y: Some(y),
        anchor: Some(615),
        ..Default::default()
    });
    assert!(route::healing_descent(&gap, &recent, Some(602)));
    let beam = Scene::fixture(&[mark(LASER, 209, 751, 570)]);
    assert!(route::healing_descent(&beam, &recent, Some(602)));
    for (left, right) in [(209, 333), (209, 601), (292, 751)] {
        let short = Scene::fixture(&[mark(LASER, left, right, 570)]);
        assert!(!route::healing_descent(&short, &recent, Some(602)));
    }
    let mut stale = recent;
    stale[2].t = 0.081;
    assert!(!route::healing_descent(&beam, &stale, Some(602)));
    assert!(!route::healing_descent(&floor, &recent, Some(602)));
    assert!(!route::healing_descent(&gap, &recent, None));
    assert!(!route::healing_descent(&gap, &recent, Some(615)));
    for y in [None, Some(375), Some(349)] {
        let mut bad = recent;
        bad[2].healing_y = y;
        assert!(!route::healing_descent(&gap, &bad, Some(602)));
    }
    let shot = Flight {
        airborne: true,
        held: Some((Action::Transfer, 0.)),
        ..Default::default()
    };
    let mut first = recent;
    first[2].motion.speed = Some(740.);
    first[2].t = 0.034;
    assert_eq!(shot.pending_height(&gap, &first), Some(392));
    first[2].t = 0.061;
    assert_eq!(shot.pending_height(&gap, &first), None);
}
