use super::*;
use crate::vision::Mark;

fn pose(i: i32, x: i32) -> Frame {
    let mut frame = Frame {
        active: true,
        t: 1. + f64::from(i) / 60.,
        face: Some((285, 390)),
        feet: Some((285, 426)),
        hook: Some((x, 288)),
        anchor: Some(x + 50),
        ..Default::default()
    };
    frame.motion.speed = Some(900.);
    frame.motion.step = Some(15);
    frame
}

#[test]
fn independent_lamp_motion_resolves_a_competitor_but_never_invents_contact() {
    let mut model = crate::model::ModelSnapshot::builtin().unwrap();
    model.physics.motion = Some(crate::model::measured::Motion {
        swing: None,
        catches: [None, None],
    });
    let profile =
        super::super::learning::Online::new(std::sync::Arc::new(model), crate::model::Mode::Frozen)
            .observe(pose(0, 377), &Estimate::default(), false);
    let mut flight = Flight {
        held: Some((Action::Transfer, 1.)),
        ..Default::default()
    };
    flight.evidence.learned = Some(profile);
    let lamp = |x| Mark {
        kind: ANCHOR,
        left: x - 5,
        right: x + 6,
        top: 282,
        bottom: 293,
        quality: 95,
    };
    let hook = |x, y| Mark {
        kind: HOOK,
        left: x - 17,
        right: x + 18,
        top: y - 16,
        bottom: y + 17,
        quality: 95,
    };
    for (competitor, missing_hook, accept) in [
        (229, true, true),
        (229, false, true),
        (537, true, false),
        (508, true, false),
    ] {
        let mut b = Belief::default();
        let mut first = pose(1, 415);
        first.anchor = Some(553);
        b.observe_hook(
            &Scene::fixture(&[lamp(553), hook(415, 274)]),
            &mut first,
            &flight,
            true,
        );
        let mut hidden = pose(2, 453);
        hidden.anchor = None;
        let occluded = if missing_hook {
            Scene::fixture(&[])
        } else {
            Scene::fixture(&[hook(453, 246)])
        };
        let (latch, _, _) = b.observe_hook(&occluded, &mut hidden, &flight, true);
        assert!(!latch);
        assert_eq!(hidden.hook.is_none(), missing_hook);
        let mut seen = pose(3, 491);
        seen.anchor = Some(competitor);
        let (latch, _, outbound) = b.observe_hook(
            &Scene::fixture(&[lamp(competitor), lamp(523), hook(491, 218)]),
            &mut seen,
            &flight,
            true,
        );
        assert!(!latch);
        assert_eq!(outbound, accept);
        assert_eq!(seen.hook.is_some(), accept);
        assert_eq!(b.hooks[1].hook.is_none(), missing_hook);
    }
    // Identical coordinates and a coherent path still cannot turn a
    // planning-only mark into a measured contact.
    for prediction in [HOOK, ANCHOR] {
        let mut b = Belief::default();
        for (i, x) in [450, 435, 420].into_iter().enumerate() {
            let mut f = pose(i as i32 + 1, x);
            let (real, projected) = if prediction == HOOK {
                (lamp(x + 50), hook(x, 288))
            } else {
                (hook(x, 288), lamp(x + 50))
            };
            let mut scene = Scene::fixture(&[real]);
            scene.add_prediction(projected);
            let (latch, _, projectile) = b.observe_hook(&scene, &mut f, &flight, true);
            assert!(!latch && !projectile);
            assert_eq!(f.hook.is_none(), prediction == HOOK);
            assert_eq!(f.anchor.is_none(), prediction == ANCHOR);
        }
    }
    // Three contacts on the row may look settled even though both
    // visible lamps are outside the measured outgoing trajectory.
    for (last, extra, schema, valid) in [
        (470, true, 6, true),
        (644, true, 6, false),
        (470, false, 6, true),
        (644, false, 6, false),
        (485, false, 6, false),
        (458, false, 6, false),
        (644, false, 5, true),
    ] {
        let mut b = Belief::default();
        flight.evidence.learned.as_mut().unwrap().schema = schema;
        for (i, x) in [450, 435, 420].into_iter().enumerate() {
            let mut f = pose(i as i32 + 1, x);
            let u = if i == 2 { last } else { x + 50 };
            f.anchor = Some(u);
            let mut marks = vec![lamp(u), hook(x, 288)];
            if extra {
                marks.push(lamp(707));
            }
            let (latch, _, _) = b.observe_hook(&Scene::fixture(&marks), &mut f, &flight, true);
            assert_eq!(latch, i == 2 && valid, "{last} {extra} v{schema}");
        }
    }
}

#[test]
fn settling_after_a_dropout_uses_the_measured_lamp_behind_firing_range() {
    // Live-38/5 9367–9372. The last jointly measured outbound sample
    // cannot predict the snap, but three distinct contacts move with
    // the same lamp. The middle image repeats.
    let model = std::sync::Arc::new(crate::model::ModelSnapshot::builtin().unwrap());
    let mut online = crate::control::learning::Online::new(model, crate::model::Mode::Frozen);
    let outbound = Frame {
        t: 1.036114,
        anchor: Some(404),
        hook: Some((363, 350)),
        ..pose(0, 363)
    };
    let mut flight = Flight {
        held: Some((Action::Grapple, 1.)),
        shot: Some((1., Some(7))),
        ..Default::default()
    };
    flight.evidence.learned = Some(online.observe(outbound, &flight.evidence, false));
    let mark = |kind, x, y| Mark {
        kind,
        left: x - 6,
        right: x + 6,
        top: y - 6,
        bottom: y + 6,
        quality: 95,
    };
    for case in [
        "paired",
        "wrong entry",
        "wrong exit",
        "predicted",
        "competing",
    ] {
        let mut b = Belief {
            outbound: Some(outbound),
            ..Default::default()
        };
        for (us, x, mut lamp, speed) in [
            (65777, 413, 371, 816.),
            (86187, 380, 339, 799.),
            (99960, 380, 339, 769.),
            (120017, 347, 306, 827.),
        ] {
            if case == "wrong entry" && x == 413 {
                lamp = 360;
            }
            if case == "wrong exit" && x == 347 {
                lamp = 320;
            }
            let hook = mark(HOOK, x, 289);
            let light = mark(ANCHOR, lamp, 287);
            let mut scene = Scene::fixture(&[hook, light]);
            if x == 413 && case == "predicted" {
                scene = Scene::fixture(&[hook]);
                scene.add_prediction(light);
            }
            if x == 413 && case == "competing" {
                scene = Scene::fixture(&[hook, light, mark(ANCHOR, 299, 287)]);
            }
            let mut f = Frame {
                t: 1. + f64::from(us) * 1e-6,
                anchor: Some(lamp),
                hook: Some(hook.center()),
                ..pose(0, x)
            };
            f.motion.speed = Some(speed);
            f.motion.step = None;
            let (latch, _, projectile) = b.observe_hook(&scene, &mut f, &flight, true);
            assert_eq!(latch, case == "paired" && x == 347, "{case} {x}");
            assert!(!projectile);
            assert!(next_anchor(&scene).is_none());
        }
    }
}

#[test]
fn entry_can_snap_once_but_visible_contact_motion_must_agree() {
    let p = crate::model::ModelSnapshot::builtin().unwrap().physics;
    let samples = |entry: [(i32, Option<i32>); 3]| {
        std::array::from_fn(|i| Frame {
            anchor: entry[i].1,
            ..pose(i as i32, entry[i].0)
        })
    };
    // Live-38/3 11226: the first sample crosses the row just before
    // the visible snap. The final resolved offsets are 59 and 60.
    let entry = samples([(439, Some(534)), (441, Some(500)), (408, Some(468))]);
    assert!(settled(&entry));
    assert!(supported_contact(&entry, &p, Some(0.9), false));
    assert!(!supported_contact(&entry, &p, Some(entry[1].t), false));
    let mut late_snap = entry;
    late_snap[2].anchor = Some(480);
    assert!(!supported_contact(&late_snap, &p, None, false));
    let mut impossible_entry = entry;
    impossible_entry[0].anchor = Some(550);
    assert!(!supported_contact(&impossible_entry, &p, None, false));

    // Live-38/2 4321: a Rush wipe leaves the first measured lamp,
    // while the hook continues moving left along the row.
    let wipe = samples([(464, Some(522)), (451, None), (426, None)]);
    assert!(settled(&wipe));
    assert!(supported_contact(&wipe, &p, Some(0.9), true));
    assert!(!supported_contact(&wipe, &p, Some(0.9), false));
    let mut missing = wipe;
    missing[0].anchor = None;
    assert!(!supported_contact(&missing, &p, None, true));
    let mut dropout = wipe;
    dropout[2].anchor = Some(484);
    assert!(supported_contact(&dropout, &p, None, false));
    dropout[2].anchor = Some(614);
    assert!(!supported_contact(&dropout, &p, None, true));
    let mut repeated = wipe;
    repeated[2].hook = repeated[1].hook;
    assert!(!supported_contact(&repeated, &p, None, true));
}

#[test]
fn high_speed_model_requires_owned_non_rush_flight_and_supported_release() {
    let model = std::sync::Arc::new(crate::model::ModelSnapshot::builtin().unwrap());
    let profile = crate::control::learning::Online::new(model, crate::model::Mode::Frozen).observe(
        pose(0, 400),
        &Estimate::default(),
        false,
    );
    for (shot, rush, expected) in [
        (Some((Action::Transfer, 1.)), false, true),
        (Some((Action::Transfer, 1.)), true, false),
        (Some((Action::Jump, 1.)), false, false),
        (Some((Action::Transfer, 0.8)), false, false),
        (None, false, false),
    ] {
        let mut flight = Flight {
            held: shot,
            ..Default::default()
        };
        flight.evidence.learned = Some(profile);
        let mut f = pose(6, 400);
        f.motion.speed = Some(985.);
        flight.latch(f, rush);
        let swing = flight.swing.as_ref().unwrap();
        assert_eq!(swing.prediction.is_some_and(|(p, _)| p.fast()), expected);
        if expected {
            assert_eq!(
                flight.deadline(&crate::control::Controller::default().step(
                    &Scene::fixture(&[]),
                    1,
                    1,
                    true
                )),
                Some(1. + physics::fast::HOLD)
            );
        }
    }
}

#[test]
fn lamp_identity_requires_compatible_translation_under_clutter() {
    let lamp = |x| Mark {
        kind: ANCHOR,
        left: x - 5,
        right: x + 6,
        top: 282,
        bottom: 293,
        ..Default::default()
    };
    let pair = Scene::fixture(&[lamp(275), lamp(737)]);
    let identify =
        |scene: &Scene, x, dx| physics::projectile::lamp(scene, x, 840., dx, 1. / 60., 2., 2.);
    assert_eq!(identify(&pair, 289, Some(14)), Some(275));
    assert_eq!(identify(&pair, 289, None), Some(275));
    assert_eq!(identify(&pair, 289, Some(0)), None);
    assert_eq!(identify(&pair, 522, None), None);
    assert_eq!(identify(&pair, 330, None), None);
    let aliases = Scene::fixture(&[lamp(275), lamp(261)]);
    assert_eq!(identify(&aliases, 289, None), None);
    assert_eq!(identify(&aliases, 289, Some(28)), Some(261));
}

#[test]
fn projected_hook_bounds_follow_the_old_lamp_and_repeats_do_not_renew_contact() {
    let mut tracking = attachment::Attachment::default();
    let mut sample = |ms: i32, lamp: i32, bounds: Option<(i32, i32)>| {
        let mut marks = vec![
            Mark {
                kind: ANCHOR,
                left: lamp - 5,
                right: lamp + 6,
                top: 282,
                bottom: 293,
                ..Default::default()
            },
            Mark {
                kind: ANCHOR,
                left: 630,
                right: 641,
                top: 282,
                bottom: 293,
                ..Default::default()
            },
        ];
        if let Some((left, right)) = bounds {
            marks.push(Mark {
                kind: HOOK,
                left,
                right,
                top: 272,
                bottom: 305,
                ..Default::default()
            });
        }
        let s = Scene::fixture(&marks);
        let f = Frame {
            t: ms as f64 / 1000.,
            active: true,
            anchor: Some(lamp),
            hook: s.find(HOOK).map(|m| m.center()),
            ..Default::default()
        };
        tracking.observe(&s, f, None, false)
    };
    sample(0, 286, Some((237, 272)));
    sample(17, 273, Some((224, 259)));
    assert_eq!(sample(33, 260, Some((212, 247))).hook, Visibility::Measured);
    let repeat = sample(43, 260, Some((212, 247)));
    assert_eq!(repeat.hook, Visibility::Missing);
    assert!((repeat.hook_age - 0.010).abs() < 1e-6);
    let clipped = sample(54, 248, Some((209, 237)));
    assert_eq!(
        (clipped.hook, clipped.projected),
        (Visibility::Clipped, Some((209, 235)))
    );
    let missing = sample(73, 235, None);
    assert_eq!(
        (missing.hook, missing.projected),
        (Visibility::Exited, Some((209, 222)))
    );
    assert!(!missing.aligned && !missing.rising && !missing.overlap);
    assert!(sample(90, 222, None).hook_age > 0.035);
}

#[test]
fn a_repeated_clipped_component_keeps_the_last_real_clock_and_exit() {
    for case in [
        "coherent",
        "changed",
        "different lamp",
        "no progress evidence",
        "no hook",
        "wrong row",
    ] {
        let mut witness = attachment::Attachment::default();
        let mut sample = |ms: u32, lamp: i32, left: i32, right: i32, y: i32, repeat: bool| {
            let mut marks = vec![Mark {
                kind: ANCHOR,
                left: lamp - 5,
                right: lamp + 6,
                top: 282,
                bottom: 293,
                quality: 96,
            }];
            if left > 0 {
                marks.push(Mark {
                    kind: HOOK,
                    left,
                    right,
                    top: y - 16,
                    bottom: y + 17,
                    quality: 78,
                });
            }
            let scene = Scene::fixture(&marks);
            let frame = Frame {
                active: true,
                t: f64::from(ms) / 1000.,
                anchor: Some(lamp),
                hook: scene.find(HOOK).map(|m| m.center()),
                ..Default::default()
            };
            witness.observe(&scene, frame, None, repeat)
        };
        sample(0, 291, 218, 253, 288, false);
        sample(28, 280, 209, 242, 288, false);
        let measured = sample(35, 269, 209, 236, 289, false);
        assert_eq!(measured.hook, Visibility::Clipped);
        let r = match case {
            "changed" => sample(49, 269, 209, 235, 289, true),
            "different lamp" => sample(49, 263, 209, 236, 289, true),
            "no progress evidence" => sample(49, 269, 209, 236, 289, false),
            "no hook" => sample(49, 269, 0, 0, 289, true),
            "wrong row" => sample(49, 269, 209, 236, 299, true),
            _ => sample(49, 269, 209, 236, 289, true),
        };
        assert_eq!(r.hook == Visibility::Repeated, case == "coherent", "{case}");
        if case == "coherent" {
            assert!((r.hook_age - 0.014).abs() < 1e-6);
            let next = sample(60, 269, 209, 236, 289, true);
            assert!((next.hook_age - 0.025).abs() < 1e-6);
            assert_eq!(sample(68, 257, 0, 0, 289, false).hook, Visibility::Exited);
        }
    }
}

#[test]
fn three_visible_crosses_cannot_confirm_an_unobserved_hook() {
    let mut tracking = attachment::Attachment::default();
    let scene = Scene::fixture(&[]);
    for (i, y) in [482, 471, 460, 460, 550].into_iter().enumerate() {
        let f = Frame {
            active: true,
            t: 1. + i as f64 / 60.,
            healing_y: Some(y),
            ..Default::default()
        };
        let h = tracking.observe(&scene, f, None, false);
        assert_eq!(h.hook, Visibility::Missing);
        if i == 2 {
            assert!(h.rising && h.distinct);
        }
        if i == 3 {
            assert!(!h.distinct);
        }
        if i == 4 {
            assert!(!h.rising && !h.aligned);
        }
    }
}

#[test]
fn repeats_never_supply_the_third_latch_or_reduce_pose_error() {
    let mut belief = Belief::default();
    let scene = Scene::fixture(&[]);
    let flight = Flight::default();
    let observe = |b: &mut Belief, i: i32, x: i32, step: i32| {
        let mut f = pose(i, x);
        f.motion.step = Some(step);
        b.observe(
            &scene,
            &mut f,
            &flight,
            1.,
            Policy {
                shadow: true,
                ..Policy::default()
            },
            false,
        )
    };
    assert!(!observe(&mut belief, 0, 431, 15).latch);
    let b = observe(&mut belief, 1, 416, 15);
    let repeat = observe(&mut belief, 2, 416, 0);
    assert!(!b.latch && !repeat.latch);
    assert_eq!(repeat.modes, b.modes);
    assert!(repeat.spread > b.spread && repeat.age > 0.);
    let e = observe(&mut belief, 3, 386, 30);
    assert!(e.latch);
    assert!((e.modes.iter().sum::<f64>() - 1.).abs() < 1e-9);
}

#[test]
fn skipped_ticks_require_hook_and_lamp_to_move_together() {
    let mut h = [pose(0, 431), pose(2, 398), pose(4, 365)];
    assert!(settled(&h));
    h[1].anchor = Some(425);
    assert!(!settled(&h));
    h[1] = pose(2, 398);
    h[2].t += 0.12;
    assert!(!settled(&h));
}

#[test]
fn rush_acquisition_beyond_the_normal_row_needs_a_recent_shot_and_two_measured_moves() {
    let mut series = [pose(0, 379), pose(2, 362), pose(3, 329)];
    series[0].hook = Some((379, 284));
    series[1].hook = Some((362, 285));
    assert!(!settled(&series));
    assert!(rush_settled(&series, 0.92));
    assert!(!rush_settled(&series, 0.82));
    assert!(!rush_settled(&series, 1.01));
    let mut bad = series;
    bad[1].anchor = series[0].anchor;
    assert!(!rush_settled(&bad, 0.92));
    bad[1] = series[0];
    assert!(!rush_settled(&bad, 0.92));
    bad[1] = series[1];
    bad[2].hook = Some((329, 284));
    assert!(!rush_settled(&bad, 0.92));
    for (rush, action, expected) in [
        (21, Some(Action::Transfer), true),
        (21, None, false),
        (21, Some(Action::Jump), false),
        (0, Some(Action::Transfer), false),
        (-1, Some(Action::Transfer), false),
    ] {
        let mut belief = Belief::default();
        let flight = Flight {
            held: action.map(|a| (a, 0.92)),
            ..Default::default()
        };
        let mut scene = Scene::fixture(&[]);
        scene.rush = rush;
        for (i, mut f) in series.into_iter().enumerate() {
            let (latch, _, _) = belief.observe_hook(&scene, &mut f, &flight, false);
            assert_eq!(latch, i == 2 && expected);
        }
    }
}

#[test]
fn cadence_conditions_on_progress_and_breaks_the_chain_on_unknown_steps() {
    let mut c = cadence::Cadence::default();
    let sample = |step| {
        let mut f = pose(0, 400);
        f.motion.step = step;
        f
    };
    let dt = 1. / 60.;
    let after = |c: &mut cadence::Cadence, dx| {
        c.observe(sample(Some(dx)), Some(dx), 1., dt);
        c.weights(true)
    };
    let single = after(&mut c, 15);
    let double = after(&mut c, 30);
    let repeat = after(&mut c, 0);
    assert!(double[0] > single[0] && repeat[2] > single[2]);
    assert!(repeat[2] > double[2]);
    assert_eq!(c.observe(sample(None), None, 1., dt), None);
    assert_eq!(c.observe(sample(Some(15)), Some(30), 1., dt), None);
    assert_eq!(after(&mut c, 0), repeat);
    let following = after(&mut c, 30);
    assert!(following[0] > 0.5);
    let learned = after(&mut c, 0);
    assert!(learned[2] > repeat[2]);
    for p in [learned, after(&mut c, 15), c.weights(false)] {
        assert!((p.iter().sum::<f64>() - 1.).abs() < 1e-9);
    }
    for _ in 0..120 {
        after(&mut c, 15);
    }
    assert!(c.weights(true)[2] < single[2]);
}

#[test]
fn clipped_hook_exit_needs_a_real_prior_swing_and_motion() {
    let scene = Scene::fixture(&[]);
    let mut flight = Flight::default();
    let mut belief = Belief::default();
    flight.latch(pose(0, 420), false);
    for (i, x) in [274, 258, 241, 241].into_iter().enumerate() {
        let mut f = pose(i as i32, x);
        belief.observe_hook(&scene, &mut f, &flight, false);
    }
    let mut f = pose(4, 208);
    f.hook = None;
    let (_, exit, _) = belief.observe_hook(&scene, &mut f, &flight, false);
    assert!(exit);
    assert!(!belief.observe_hook(&scene, &mut f, &flight, false).1);
    assert!(f.hook.is_none());
}

#[test]
fn out_of_band_object_needs_an_existing_shot_and_a_plausible_path() {
    let high = |x: i32| {
        Scene::fixture(&[Mark {
            kind: HOOK,
            left: x - 17,
            right: x + 18,
            top: 216,
            bottom: 249,
            quality: 98,
        }])
    };
    for (x, age, accept) in [(476, 0.065, true), (570, 0.065, false), (476, 0.110, false)] {
        let mut b = Belief::default();
        let mut f = pose(0, 439);
        f.hook = Some((439, 258));
        f.anchor = Some(569);
        b.observe_hook(&high(x), &mut f, &Flight::default(), false);
        let mut next = pose(1, x);
        next.anchor = Some(556);
        let flight = Flight {
            held: Some((Action::Transfer, next.t - age)),
            ..Flight::default()
        };
        let (_, _, rising) = b.observe_hook(&high(x), &mut next, &flight, true);
        assert_eq!(rising, accept);
        assert_eq!(next.hook.is_some(), accept);
    }
    let mut f = pose(0, 476);
    Belief::default().observe_hook(&high(476), &mut f, &Flight::default(), true);
    assert!(f.hook.is_none());
}

#[test]
fn outbound_launch_uses_observed_pose_not_a_vertical_band() {
    let hook = |x, y| Mark {
        kind: HOOK,
        left: x - 17,
        right: x + 18,
        top: y - 16,
        bottom: y + 17,
        quality: 95,
    };
    let lamp = |x| Mark {
        kind: ANCHOR,
        left: x - 5,
        right: x + 6,
        top: 282,
        bottom: 293,
        quality: 95,
    };
    let base = std::sync::Arc::new(crate::model::ModelSnapshot::builtin().unwrap());
    let mut online = crate::control::learning::Online::new(base, crate::model::Mode::Frozen);
    for (action, face, y) in [
        (Action::Grapple, 412, 350),
        (Action::Grapple, 465, 405),
        (Action::Transfer, 289, 229),
    ] {
        let start = Frame {
            face: Some((290, face)),
            feet: Some((290, face + 32)),
            hook: None,
            anchor: Some(511),
            ..pose(0, 363)
        };
        let mut f = Frame {
            face: None,
            feet: None,
            hook: None,
            anchor: Some(499),
            ..pose(1, 363)
        };
        let mut flight = Flight {
            held: Some((action, start.t)),
            shot: Some((start.t, Some(3))),
            airborne: true,
            attempted: true,
            ..Default::default()
        };
        flight.evidence.target = Some(3);
        flight.evidence.learned = Some(online.observe(start, &flight.evidence, false));
        let mut belief = Belief {
            previous: Some(start),
            ..Default::default()
        };
        let scene = Scene::fixture(&[lamp(499), hook(363, y), hook(457, face + 40)]);
        let (latch, _, outbound) = belief.observe_hook(&scene, &mut f, &flight, true);
        assert_eq!(f.hook, Some((363, y)));
        assert!(outbound && !latch);
        let repeated = |us| Frame {
            t: f.t + f64::from(us) * 1e-6,
            ..f
        };
        let mut copy = repeated(12518);
        let (latch, _, outbound) = belief.observe_hook(&scene, &mut copy, &flight, true);
        assert!(outbound && !latch);
        assert!(belief.hooks[1].hook.is_none());
        let mut stale = repeated(flight.evidence.learned.unwrap().repeat_us + 1);
        assert!(!belief.observe_hook(&scene, &mut stale, &flight, true).2);
        assert!(stale.hook.is_none());

        let mut tie = Belief {
            previous: Some(start),
            ..Default::default()
        };
        let ambiguous = Scene::fixture(&[lamp(499), hook(363, y), hook(369, y)]);
        assert!(!tie.observe_hook(&ambiguous, &mut f, &flight, true).2);
        assert!(f.hook.is_none());
        flight.evidence.target = Some(4);
        assert!(!tie.observe_hook(&scene, &mut f, &flight, true).2);
        assert!(f.hook.is_none());
        flight.held = None;
        assert!(!tie.observe_hook(&scene, &mut f, &flight, true).2);
        assert!(f.hook.is_none());
    }
}

#[test]
fn a_transfer_crossing_the_contact_row_needs_its_measured_launch() {
    // Live-30/4 4443–4446: the first outward sample sits on the
    // contact row, still 221 pixels short of the moving lamp.
    let model = std::sync::Arc::new(crate::model::ModelSnapshot::builtin().unwrap());
    let mut online = crate::control::learning::Online::new(model, crate::model::Mode::Frozen);
    let mark = |kind, x, y| Mark {
        kind,
        left: x - 6,
        right: x + 6,
        top: y - 6,
        bottom: y + 6,
        quality: 95,
    };
    for (face, target, expected) in [(353, 3, true), (241, 3, false), (353, 4, false)] {
        let launch = Frame {
            face: Some((290, face)),
            feet: Some((293, 395)),
            hook: None,
            anchor: Some(596),
            healing_y: Some(372),
            ..pose(0, 363)
        };
        let before = Frame {
            t: launch.t - 0.020877,
            anchor: Some(608),
            healing_y: Some(359),
            ..launch
        };
        let mut recent = [before, before, launch];
        let mut flight = Flight {
            held: Some((Action::Transfer, launch.t)),
            shot: Some((launch.t, Some(3))),
            airborne: true,
            attempted: true,
            ..Default::default()
        };
        flight.evidence.target = Some(target);
        flight.evidence.policy = Policy::predictive(true);
        flight.evidence.learned = Some(online.observe(launch, &flight.evidence, false));
        let mut belief = Belief {
            previous: Some(launch),
            ..Default::default()
        };
        for (us, x, y, lamp, cross) in [(11970, 363, 290, 584, 387), (32789, 401, 261, 571, 402)] {
            let scene = Scene::fixture(&[
                mark(HOOK, x, y),
                mark(ANCHOR, lamp, 287),
                mark(HEALING, 286, cross - 22),
            ]);
            let mut current = Frame {
                t: launch.t + f64::from(us) * 1e-6,
                hook: Some((x, y)),
                face: None,
                feet: None,
                anchor: Some(lamp),
                healing_y: Some(cross),
                ..launch
            };
            current.motion.speed = Some(749.);
            let (latch, _, flying) = belief.observe_hook(&scene, &mut current, &flight, true);
            assert!(!latch);
            assert_eq!(flying, expected);
            flight.evidence.projectile = flying;
            recent.rotate_left(1);
            recent[2] = current;
            assert_eq!(
                flight.pending_shot(&scene, &recent),
                expected.then_some(super::super::flight::Pending::Hold("pending-transfer"))
            );
            if !expected {
                break;
            }
            assert_eq!(belief.hook, Hook::Flying);
        }
    }
}

#[test]
fn projectile_uses_measured_travel_across_a_repeat_but_rejects_clutter() {
    let model = std::sync::Arc::new(crate::model::ModelSnapshot::builtin().unwrap());
    let mut online = crate::control::learning::Online::new(model, crate::model::Mode::Online);
    let forecast = online.observe(pose(0, 377), &Estimate::default(), false);
    for case in [
        "coherent",
        "ambiguous",
        "stale",
        "wrong speed",
        "wrong slope",
        "no shot",
        "no lamp",
    ] {
        let mut tracker = Belief::default();
        let mut flight = Flight {
            held: Some((Action::Transfer, 1.)),
            ..Default::default()
        };
        flight.evidence.learned = Some(forecast);
        for (dt, x, y, lamp) in [
            (31693, 377, 298, 566),
            (52561, 453, 244, 537),
            (63727, 453, 244, 537),
            (84042, 491, 218, 522),
        ] {
            let last = dt == 84042;
            let mut f = pose(0, x);
            f.t = 1. + f64::from(dt) * 1e-6;
            f.motion.speed = Some(717.);
            f.anchor = Some(lamp);
            let mut y = y;
            if last {
                match case {
                    "ambiguous" => flight.evidence.ambiguous = true,
                    "stale" => f.t += 0.10,
                    "wrong speed" => f.motion.speed = Some(450.),
                    "wrong slope" => y = 198,
                    "no shot" => flight.held = None,
                    "no lamp" => f.anchor = None,
                    _ => {}
                }
            }
            let scene = Scene::fixture(&[
                Mark {
                    kind: HOOK,
                    left: x - 17,
                    right: x + 18,
                    top: y - 16,
                    bottom: y + 17,
                    quality: 95,
                },
                Mark {
                    kind: ANCHOR,
                    left: lamp - 5,
                    right: lamp + 6,
                    top: 282,
                    bottom: 293,
                    quality: 95,
                },
            ]);
            let (latch, _, projectile) = tracker.observe_hook(&scene, &mut f, &flight, true);
            assert!(!latch);
            if last {
                assert_eq!(f.hook.is_some(), case == "coherent", "{case}");
                assert_eq!(projectile, case == "coherent", "{case}");
            }
        }
    }
}

#[test]
fn absent_measurements_decay_faster_in_clear_view_and_expire() {
    assert!(missed(0.9, 0.1) > missed(0.9, 0.95));
    assert!(missed(1., 1.).is_finite());
    let mut b = Belief::default();
    let mut s = Scene::fixture(&[]);
    s.hp = 14;
    assert_eq!(b.health(&s, 1., false), Some(14));
    s.hp = -1;
    assert_eq!(b.health(&s, 1.03, false), Some(13));
    assert_eq!(b.health(&s, 1.4, false), None);
    s.hp = 0;
    assert_eq!(b.health(&s, 1.5, false), Some(0));
}

#[test]
fn hidden_lamp_keeps_identity_without_becoming_a_target() {
    let mut objects = Objects::default();
    let lamp = |x| {
        Scene::fixture(&[Mark {
            kind: ANCHOR,
            left: x - 40,
            right: x + 40,
            top: 282,
            bottom: 298,
            ..Default::default()
        }])
    };
    let known = objects.observe(&lamp(600), 1., Some(15), 1., Some(600));
    let loss = objects.observe(&Scene::fixture(&[]), 1.017, Some(15), 1., None);
    assert_eq!((loss.lamp, loss.missing), (None, 1));
    let found = objects.observe(&lamp(570), 1.034, Some(15), 1., Some(570));
    assert_eq!(found.lamp, known.lamp);
    assert_eq!(found.dx, None);
    assert_ne!(
        objects
            .observe(&lamp(555), 1.140, Some(15), 1., Some(555))
            .lamp,
        found.lamp
    );
}
