use super::*;
use crate::vision::Mark;

fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 8,
        right: x + 8,
        top: y - 8,
        bottom: y + 8,
        quality: 95,
    }
}

#[test]
fn a_shared_endpoint_collects_each_item_once() {
    let s = Scene::fixture(&[mark(GOLD, 347, 555), mark(CHOCOLATE, 347, 555)]);
    let w = World::new(&s, 600.);
    let mut o = Outcome::new(&s);
    let start = o.utility();
    w.travel(&mut o, 0., 0.1, None);
    w.travel(&mut o, 0.1, 0.3, None);
    assert_eq!(o.utility() - start, 32.);
}

#[test]
fn calibrated_score_uses_measured_payout_and_never_charges_a_boundary_twice() {
    use crate::model::{Mode, ModelSnapshot};
    let base = std::sync::Arc::new(ModelSnapshot::builtin().unwrap());
    let mut learner = crate::control::learning::Online::new(base.clone(), Mode::Frozen);
    let mut e = crate::control::belief::Estimate::default();
    e.learned = Some(learner.observe(Frame::default(), &e, false));
    let value = |kind| {
        let s = Scene::fixture(&[mark(kind, 347, 571)]);
        let world = World::new(&s, 600.);
        let mut o = Outcome::initial(&s, e);
        let before = o.projected_score(0.3);
        world.travel(&mut o, 0., 0.1, None);
        let first = o.projected_score(0.3);
        world.travel(&mut o, 0.1, 0.3, None);
        assert_eq!(o.projected_score(0.3), first);
        first - before
    };
    assert_eq!(value(SILVER), 1.);
    assert_eq!(value(GOLD), base.physics.gold / base.physics.silver);
}

fn span(kind: i32, left: i32, right: i32) -> Mark {
    Mark {
        left,
        right,
        ..mark(kind, 0, 591)
    }
}

fn observe(scene: &Scene) -> Decision {
    crate::control::Controller::default().step(scene, 0, 0, true)
}

#[test]
fn prefer_a_safe_delay_to_a_jump_into_a_gap() {
    let s = Scene::fixture(&[
        span(FLOOR, 209, 400),
        span(GAP, 400, 590),
        span(FLOOR, 590, 751),
        mark(CHOCOLATE, 445, 417),
    ]);
    let p = ground(&s, observe(&s), 600.).unwrap();
    assert_eq!((p.next, p.now()), (Action::Jump, Action::Wait));
    assert!((60..=150).contains(&p.delay_ms));
    assert!(p.expanded > 1);
    // Forecasts do not queue input. A newly observed clear route cancels it.
    let clear = Scene::fixture(&[span(FLOOR, 209, 751)]);
    assert_eq!(
        ground(&clear, observe(&clear), 600.).unwrap().next,
        Action::Wait
    );
}

#[test]
fn a_clipped_gap_requires_a_route_beyond_the_first_jump() {
    let gap = [span(FLOOR, 209, 400), span(GAP, 400, 750)];
    let s = Scene::fixture(&gap);
    assert!(ground(&s, observe(&s), 750.).is_none());
    let s = Scene::fixture(&[gap[0], gap[1], mark(ANCHOR, 636, 288)]);
    let p = ground(&s, observe(&s), 640.).unwrap();
    assert_eq!(p.now(), Action::Jump);
    assert!(p.depth >= 3, "jump, shot and release expected: {p:?}");
    assert!(p.risk > 0, "the shot has not latched yet");
    assert!(ground(&s, observe(&s), 1050.).is_none());
}

#[test]
fn healing_and_shields_have_only_their_remaining_value() {
    let mut s = Scene::fixture(&[span(FLOOR, 209, 751), mark(CHOCOLATE, 445, 417)]);
    s.hp = 100;
    assert_eq!(ground(&s, observe(&s), 600.).unwrap().now(), Action::Wait);
    s.hp = 20;
    assert_eq!(ground(&s, observe(&s), 600.).unwrap().now(), Action::Jump);
    let bubble = Scene::fixture(&[
        span(FLOOR, 209, 751),
        mark(SHIELD, 445, 417),
        mark(BUBBLE, 287, 550),
    ]);
    assert_eq!(
        ground(&bubble, observe(&bubble), 600.).unwrap().now(),
        Action::Wait
    );
}

#[test]
fn a_fatal_path_cannot_win_on_coins_or_heal_after_death() {
    let mut s = Scene::fixture(&[
        mark(GOLD, 311, 560),
        mark(LASER, 345, 553),
        mark(CHOCOLATE, 410, 558),
        mark(GOLD, 460, 559),
    ]);
    s.hp = 8;
    let mut search = Search::new(&s, 600., observe(&s));
    let safe = Node {
        stage: Stage::End,
        t: 0.,
        first: Some((Action::Jump, 0.)),
        depth: 1,
        outcome: Outcome::new(&s),
        timing_cost: 150.,
    };
    let mut dead = safe;
    dead.first = Some((Action::Wait, 0.));
    dead.timing_cost = 0.;
    search.world.travel(&mut dead.outcome, 0., 0.4, None);
    assert!(dead.outcome.fatal && dead.value() > safe.value());
    search.offer(dead);
    search.offer(safe);
    assert_eq!(search.best.unwrap().first.unwrap().0, Action::Jump);
}

#[test]
fn hazards_consume_one_shield_in_crossing_order() {
    let mut s = Scene::fixture(&[
        mark(LASER, 455, 553),
        mark(SHIELD, 310, 555),
        mark(OBSTACLE, 375, 535),
    ]);
    s.hp = 8;
    let w = World::new(&s, 600.);
    let mut o = Outcome::new(&s);
    w.travel(&mut o, 0., 0.15, None);
    assert!(!o.fatal);
    w.travel(&mut o, 0.15, 0.3, None);
    assert!(o.fatal);
}

#[test]
fn overlapping_obstacles_cost_one_shield_and_a_partial_margin_stays_uncertain() {
    let mut marks = vec![span(FLOOR, 209, 751), mark(BUBBLE, 287, 526)];
    for x in [475, 513, 552] {
        marks.push(Mark {
            top: 553,
            ..span(OBSTACLE, x, x + 45)
        });
    }
    let scene = Scene::fixture(&marks);
    let w = World::new(&scene, 845.);
    let mut o = Outcome::new(&scene);
    let start = o.utility();
    w.travel(&mut o, 0., 0.3, None);
    w.travel(&mut o, 0.3, 0.6, None);
    assert_eq!(start - o.utility(), 24.);
    let (model, margin) = physics::trajectory(845., None).unwrap();
    let p = Path {
        start: 0.,
        model,
        margin,
        swing: false,
    };
    assert!(w.edge_obstacle(p, ROOT_X));
    assert!(!route::project(&scene, 845., p.contact(), margin).clear);
    assert!(!World::new(&scene, 878.).edge_obstacle(p, ROOT_X));
    for extra in [
        span(GAP, 710, 751),
        mark(LASER, 695, 553),
        mark(OBSTACLE, 700, 552),
    ] {
        let mut blocked = marks.clone();
        blocked.push(extra);
        let s = Scene::fixture(&blocked);
        assert!(!World::new(&s, 845.).edge_obstacle(p, ROOT_X));
    }
}

#[test]
fn release_can_buy_the_cooldown_for_a_last_transfer() {
    let s = Scene::fixture(&[span(GAP, 209, 751), mark(ANCHOR, 453, 288)]);
    let model = physics::trajectory(700., Some(400));
    let p = airborne(&s, observe(&s), 700., 0.74, model, None, Some((0., 0.08))).unwrap();
    assert_eq!(p.now(), Action::Release);
    assert_eq!(p.depth, 2);
    let floor = Scene::fixture(&[span(FLOOR, 209, 751)]);
    let p = airborne(
        &floor,
        observe(&floor),
        700.,
        0.74,
        model,
        None,
        Some((0., 0.08)),
    )
    .unwrap();
    assert_eq!((p.next, p.now()), (Action::Release, Action::Hold));
    assert_eq!(p.delay_ms, 80);
}

#[test]
fn a_fast_descent_can_exit_the_shot_window_before_the_lamp_reaches_610() {
    let gap = Scene::fixture(&[span(GAP, 210, 750)]);
    let samples = [(0., 367, 705), (0.0126, 383, 690), (0.0265, 397, 676)].map(|(t, y, x)| Frame {
        t,
        face: Some((287, y)),
        anchor: Some(x),
        ..Frame::default()
    });
    assert!(closing_transfer(&gap, &samples, 676, 868.));
    let partial = Scene::fixture(&[span(GAP, 210, 710), span(FLOOR, 711, 751)]);
    assert!(closing_transfer(&partial, &samples, 676, 868.));
    for terrain in [
        span(FLOOR, 210, 750),
        span(GAP, 210, 390),
        span(GAP, 210, 675),
        span(LASER, 210, 750),
    ] {
        assert!(!closing_transfer(
            &Scene::fixture(&[terrain]),
            &samples,
            676,
            868.
        ));
    }
    // No extension outside calibration, on a stationary lamp or when
    // there is time to wait for a closer measurement.
    assert!(!closing_transfer(&gap, &samples, 676, 1020.));
    let mut bad = samples;
    bad[1].anchor = Some(676);
    assert!(!closing_transfer(&gap, &bad, 676, 868.));
    let mut early = samples;
    for f in &mut early {
        f.face.as_mut().unwrap().1 -= 20;
    }
    assert!(!closing_transfer(&gap, &early, 676, 868.));
    let mut rush = gap;
    rush.rush = 90;
    assert!(!closing_transfer(&rush, &samples, 676, 868.));
}

#[test]
fn a_last_tick_can_be_out_of_range_but_aligned_at_dispatch() {
    // Run 5 frame 9618. X=611 after one tick, 607 at dispatch.
    let samples = [(0., 353, 660), (0.016, 371, 644), (0.034, 388, 627)].map(|(t, y, x)| Frame {
        t,
        face: Some((287, y)),
        anchor: Some(x),
        ..Frame::default()
    });
    let gap = Scene::fixture(&[span(GAP, 210, 750)]);
    assert!(closing_transfer(&gap, &samples, 627, 971.));
    let short = Scene::fixture(&[span(GAP, 210, 626)]);
    assert!(!closing_transfer(&short, &samples, 627, 971.));
    let mut rush = gap;
    rush.rush = 1;
    assert!(!closing_transfer(&rush, &samples, 627, 971.));
}

#[test]
fn healing_markers_only_close_a_window_over_a_gap_reaching_the_lamp() {
    let mut gap = Scene::fixture(&[span(GAP, 209, 750)]);
    let samples =
        [(0., 341, 716), (0.031656, 367, 683), (0.067472, 399, 650)].map(|(t, y, x)| Frame {
            t,
            healing_y: Some(y),
            anchor: Some(x),
            ..Frame::default()
        });
    assert!(closing_transfer(&gap, &samples, 650, 941.));
    let short = Scene::fixture(&[span(GAP, 209, 649)]);
    assert!(!closing_transfer(&short, &samples, 650, 941.));
    for case in ["mixed", "missing", "stalled", "stale", "rising"] {
        let mut bad = samples;
        match case {
            "mixed" => bad[0].face = Some((287, 341)),
            "missing" => bad[1].healing_y = None,
            "stalled" => bad[1].anchor = Some(650),
            "stale" => bad[0].t -= 0.020,
            _ => bad[1].healing_y = Some(400),
        }
        assert!(!closing_transfer(&gap, &bad, 650, 941.), "{case}");
    }
    gap.hp = 0;
    assert!(!closing_transfer(&gap, &samples, 650, 941.));
}

#[test]
fn predictive_shots_require_a_moving_lamp_descent_and_hazard() {
    let gap = Scene::fixture(&[span(GAP, 209, 751)]);
    let floor = Scene::fixture(&[span(FLOOR, 209, 751)]);
    let samples = [(0., 335, 663), (0.015, 355, 648), (0.034, 389, 619)].map(|(t, y, x)| Frame {
        t,
        face: Some((287, y)),
        anchor: Some(x),
        ..Frame::default()
    });
    assert!(closing_transfer(&gap, &samples, 619, 828.));
    assert!(!closing_transfer(&floor, &samples, 619, 828.));
    assert!(!closing_transfer(&gap, &samples, 640, 828.));
    let mut bad = samples;
    bad[1].face = None;
    assert!(!closing_transfer(&gap, &bad, 619, 828.));
    bad = samples;
    bad[1].anchor = Some(619);
    assert!(!closing_transfer(&gap, &bad, 619, 828.));
    bad = samples;
    bad[1].face = Some((287, 392));
    assert!(!closing_transfer(&gap, &bad, 619, 828.));
}

#[test]
fn planned_and_actual_fast_flights_share_the_fixed_release_and_can_abstain() {
    use crate::{
        control::learning::Online,
        model::{Mode, ModelSnapshot},
    };
    let base = std::sync::Arc::new(ModelSnapshot::builtin().unwrap());
    let fit = base.physics.motion.unwrap().swing.unwrap();
    let mut online = Online::new(base, Mode::Frozen);
    let mut m = online.observe(Frame::default(), &Default::default(), false);
    m.speed = fit.max_speed;
    let future = Continuation::new(Some(m), true, false, Some(0.1));
    let travel = m.speed * future.delay;
    let lamp = 410 + travel.round() as i32 + future.offset;
    let (p, _) = future.project(m.speed, lamp, future.delay).unwrap();
    assert!(p.fast());
    assert_eq!(release_after(p, future.delay), physics::fast::HOLD);
    assert!(future.project(m.speed + 1., lamp, future.delay).is_none());
    assert!(
        Continuation::new(Some(m), true, true, Some(0.1))
            .project(m.speed, lamp, 0.1)
            .is_none()
    );
    assert!(
        Continuation::new(Some(m), true, false, Some(0.2))
            .project(m.speed, lamp, 0.2)
            .is_none()
    );
    let mut d = observe(&Scene::fixture(&[]));
    d.anchor = Some(lamp);
    d.evidence.learned = Some(m);
    for new in [false, true] {
        let decision = compare_shot(&mut d, Action::Transfer, "measured-motion", new, |d| {
            (!d.comparison.forecast.measured).then_some("next-chandelier")
        });
        assert_eq!(decision.is_some(), !new);
        assert_eq!(d.comparison.forecast.alternative, Some(Action::Wait));
    }
}

#[test]
fn an_unsampled_apex_cannot_erase_a_measured_departure_or_invent_one() {
    use crate::{
        control::{Policy, flight::Flight, learning::Online},
        model::{Mode, ModelSnapshot},
    };
    let lamp = mark(ANCHOR, 600, 287);
    let scene = Scene::fixture(&[span(GAP, 210, 750), lamp]);
    let model = std::sync::Arc::new(ModelSnapshot::builtin().unwrap());
    let mut online = Online::new(model, Mode::Frozen);
    for apex in [304, 305, 306, 307] {
        for jitter in [-0.001, 0., 0.001] {
            for case in [
                "ordinary",
                "duplicate",
                "receding",
                "used",
                "cooldown",
                "no lamp",
            ] {
                let pose = |t, x, y| {
                    let mut f = Frame {
                        active: true,
                        t,
                        anchor: Some(x),
                        face: Some((305, y)),
                        feet: Some((301, y + 40)),
                        ..Default::default()
                    };
                    f.motion.speed = Some(780.);
                    f.motion.step = Some(13);
                    f
                };
                let mut q = [
                    pose(1., 626, 350),
                    pose(1.017, 613, 368),
                    pose(1.033 + jitter, 600, 385),
                ];
                let mut f = Flight {
                    held: Some((Action::Grapple, 0.)),
                    ..Default::default()
                };
                f.latch(
                    Frame {
                        t: 0.22,
                        hook: Some((430, 288)),
                        ..q[0]
                    },
                    false,
                );
                f.held = None;
                f.released = Some(0.7);
                if case == "used" {
                    f.attempted = true;
                }
                if case == "cooldown" {
                    f.released = Some(1.);
                }
                if case == "receding" {
                    q[1].anchor = Some(590);
                }
                if case == "duplicate" {
                    q[2] = Frame { t: q[2].t, ..q[1] };
                }
                if case == "no lamp" {
                    q[2].anchor = None;
                }
                let s = f.swing.as_mut().unwrap();
                s.highest = Some(apex);
                s.descent = [Frame::default(), q[0], q[1]];
                let mut d = observe(&scene);
                d.anchor = q[2].anchor;
                d.frame = q[2];
                d.evidence.policy = Policy::predictive(true);
                d.evidence.progress = Some(if case == "duplicate" { 0 } else { 1 });
                d.evidence.target = Some(1);
                d.evidence.target_samples = 3;
                d.evidence.modes = [0., 0., 0., 1.];
                d.evidence.spread = 3.;
                d.evidence.age = 0.;
                d.evidence.ambiguous = false;
                d.evidence.learned = Some(online.observe(q[2], &d.evidence, false));
                f.evidence = d.evidence;
                let ans = f.update(&scene, &q, d, 385);
                if case == "ordinary" {
                    assert!(ans.comparison.rank.evaluated, "{apex} {jitter} {ans:?}");
                    assert!(ans.comparison.forecast.alternative.is_some());
                    assert_eq!(
                        ans.comparison.forecast.descent,
                        if apex <= 305 {
                            "observed-apex"
                        } else {
                            "curve-and-motion"
                        }
                    );
                } else if apex > 305 {
                    assert!(!ans.action.press(), "{case} {ans:?}");
                    assert!(!ans.comparison.rank.evaluated);
                }
            }
        }
    }
}
