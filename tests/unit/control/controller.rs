use super::*;
use crate::vision::Mark;

fn mark(kind: i32, left: i32, right: i32, y: i32) -> Mark {
    Mark {
        kind,
        left,
        right,
        top: y - 2,
        bottom: y + 2,
        quality: 95,
    }
}

fn person(kind: i32, y: i32) -> Mark {
    mark(kind, 280, 294, y)
}

fn approach(x: i32) -> Scene {
    Scene::fixture(&[
        person(PLAYER, 540),
        person(FEET, 590),
        mark(FLOOR, 209, x, 591),
        mark(GAP, x, 751, 591),
    ])
}

fn tick(c: &mut Controller, i: i32, s: &Scene) -> Decision {
    let t = i as u64 * 16_667;
    c.step(s, t, t, true)
}

fn jumping() -> Controller {
    let mut c = Controller::default();
    for i in 0..=20 {
        let d = tick(&mut c, i, &approach(610 - 10 * i));
        if i < 20 {
            assert_eq!(d.action, Action::Wait);
        } else {
            assert_eq!(d.action, Action::Jump);
        }
    }
    c
}

#[test]
fn every_collectible_can_fill_the_crest_or_a_shoulder() {
    let evaluate = |slots: [i32; 5], extra: Option<Mark>| {
        let mut marks = vec![mark(FLOOR, 209, 751, 591)];
        for (i, k) in slots.into_iter().enumerate() {
            let dx = (i as i32 - 2) * 38;
            marks.push(mark(k, 490 + dx, 522 + dx, 419 + dx.abs()));
        }
        marks.extend(extra);
        let s = Scene::fixture(&marks);
        takeoff(&s, 679., Some(project(&s, 679., 0.503, 0.05)), None, false)
    };
    for k in [GOLD, SILVER, FRAGMENT, MAGNET, SHIELD, CHOCOLATE] {
        for i in 1..=3 {
            let mut slots = [GOLD; 5];
            slots[i] = k;
            assert_eq!(
                evaluate(slots, None),
                Some("gold-arc"),
                "kind {k}, slot {i}"
            );
        }
    }
    assert_eq!(
        evaluate([GOLD, MAGNET, SHIELD, CHOCOLATE, FRAGMENT], None),
        Some("gold-arc")
    );
    assert_eq!(evaluate([GOLD, BUBBLE, GOLD, GOLD, GOLD], None), None);
    assert_eq!(evaluate([GOLD, MAGNET, GOLD, GOLD, HOOK], None), None);
    assert_eq!(
        evaluate([SILVER; 5], Some(mark(SILVER, 452, 484, 419))),
        None
    );
    assert_eq!(
        evaluate([GOLD; 5], Some(mark(OBSTACLE, 620, 660, 553))),
        None
    );
}

#[test]
fn jumps_a_standalone_obstacle_only_with_a_clear_landing() {
    let s = Scene::fixture(&[mark(FLOOR, 209, 751, 591), mark(OBSTACLE, 405, 450, 574)]);
    let landing = project(&s, 510., 0.503, 0.05);
    assert_eq!(
        takeoff(&s, 510., Some(landing), None, false),
        Some("obstacle")
    );
    assert_eq!(takeoff(&s, 510., None, None, false), None);
    let blocked = project(&s, 510., 0.37, 0.05);
    assert!(!blocked.clear);
    assert_eq!(takeoff(&s, 510., Some(blocked), None, false), None);
    let mut controller = Controller::default();
    for i in 0..=20 {
        let x = 640 - 10 * i;
        let scene = Scene::fixture(&[
            person(PLAYER, 540),
            person(FEET, 590),
            mark(FLOOR, 209, 751, 591),
            mark(OBSTACLE, x - 22, x + 23, 553),
        ]);
        let d = tick(&mut controller, i, &scene);
        if d.action.press() {
            assert_eq!((d.action, d.reason), (Action::Jump, "obstacle"));
            return;
        }
    }
    panic!("no jump from standalone obstacle motion");
}

#[test]
fn a_missing_rabbit_on_the_takeoff_frame_keeps_the_jump() {
    let mut normal = Controller::default();
    let mut occluded = Controller::default();
    for i in 0..=23 {
        let x = 640 - 10 * i;
        let mut marks = vec![
            person(PLAYER, 540),
            person(FEET, 590),
            mark(FLOOR, 209, 751, 591),
            mark(SILVER, x + 72, x + 96, 440),
            mark(OBSTACLE, x - 22, x + 23, 553),
        ];
        let reference = tick(&mut normal, i, &Scene::fixture(&marks));
        if reference.action == Action::Jump {
            marks.pop();
        }
        let raw = Scene::fixture(&marks);
        let actual = tick(&mut occluded, i, &raw);
        assert_eq!(actual.action, reference.action, "frame {i}");
        if reference.action == Action::Jump {
            assert!(raw.find(OBSTACLE).is_none());
            assert_eq!(actual.reason, "obstacle");
            return;
        }
    }
    panic!("expected takeoff before the rabbit");
}

#[test]
fn damage_occlusion_preserves_world_motion_but_requires_three_fresh_poses() {
    let mut c = Controller::default();
    for i in 0..=32 {
        let x = 730 - 10 * i;
        let visible = !(12..30).contains(&i);
        let s = if visible {
            approach(x)
        } else {
            Scene::fixture(&[mark(FLOOR, 209, x, 591), mark(GAP, x, 751, 591)])
        };
        let d = tick(&mut c, i, &s);
        if !visible {
            assert_eq!(d.reason, "lost-player");
        }
        if i >= 12 {
            assert_eq!(d.frame.motion.speed.unwrap().round(), 600.);
        }
        assert_eq!(d.action, if i == 32 { Action::Jump } else { Action::Wait });
    }
}

#[test]
fn requires_a_whole_landing_window_on_one_supported_span() {
    let gap = Scene::fixture(&[
        mark(FLOOR, 209, 375, 591),
        mark(GAP, 375, 575, 591),
        mark(FLOOR, 575, 751, 591),
    ]);
    let short = project(&gap, 600., 0.5, 0.05);
    assert_eq!(short.x, 587);
    assert!(!short.clear);
    assert_eq!(takeoff(&gap, 600., Some(short), None, false), None);
    let clear = project(&gap, 660., 0.5, 0.05);
    assert!(clear.clear);
    assert_eq!(takeoff(&gap, 660., Some(clear), None, false), Some("gap"));
    assert!(!project(&gap, 900., 0.5, 0.05).clear);
    let laser = Scene::fixture(&[mark(FLOOR, 209, 751, 591), mark(LASER, 420, 535, 553)]);
    assert!(!project(&laser, 600., 0.5, 0.05).clear);
    assert_eq!(
        takeoff(&laser, 600., None, Some(620), false),
        Some("laser-route")
    );
}

#[test]
fn waits_for_the_short_far_edge_at_high_speed() {
    // The far side of a short gap was still clipped in run 2, frame 7593.
    let scene = Scene::fixture(&[mark(FLOOR, 209, 472, 591), mark(GAP, 473, 747, 591)]);
    assert_eq!(
        takeoff(
            &scene,
            861.,
            Some(project(&scene, 861., 0.503, 0.05)),
            None,
            false
        ),
        None
    );
}

#[test]
fn a_tap_releases_before_the_rope_and_a_missed_hook_times_out() {
    let mut c = jumping();
    let mut changes = Vec::new();
    for i in 21..=55 {
        let x = 620 - 10 * (i - 21);
        let scene = Scene::fixture(&[
            person(PLAYER, 425),
            person(FEET, 460),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        if d.action.press() || d.action == Action::Release {
            changes.push((d.action, d.reason));
        }
    }
    assert_eq!(
        changes,
        [
            (Action::Release, "tap-complete"),
            (Action::Grapple, "chandelier"),
            (Action::Release, "hook-timeout")
        ]
    );
}

#[test]
fn an_arc_over_a_long_gap_leaves_time_to_bring_the_lamp_closer() {
    // Run 2, frames 5758 and 5765. Hold the pose on the floor to test
    // the later jump even though the recorded player already jumped.
    let ledge = |lip| {
        Scene::fixture(&[
            mark(FLOOR, 209, lip, 591),
            mark(GAP, lip, 750, 591),
            mark(GOLD, lip + 55, lip + 63, 457),
            mark(GOLD, lip + 94, lip + 102, 419),
            mark(GOLD, lip + 132, lip + 140, 457),
        ])
    };
    assert_eq!(takeoff(&ledge(444), 756., None, None, false), None);
    assert_eq!(
        takeoff(&ledge(357), 744., None, None, false),
        Some("gap-route")
    );
    assert_eq!(
        takeoff(&ledge(444), 756., None, Some(680), false),
        Some("gap-route")
    );
}

#[test]
fn a_wide_arc_over_a_clipped_gap_delays_the_jump_until_the_lip_is_close() {
    let ledge = |lip: i32, grid| {
        let mut marks = vec![
            mark(FLOOR, 209, lip, 591),
            mark(GAP, lip, 750, 591),
            person(PLAYER, 540),
            person(FEET, 590),
        ];
        for (dx, y) in [
            (59, 496),
            (98, 457),
            (136, 419),
            (175, 419),
            (214, 419),
            (252, 457),
        ] {
            marks.push(mark(GOLD, lip + dx - 4, lip + dx + 4, y));
        }
        if grid {
            marks.push(mark(SILVER, lip + 171, lip + 179, 457));
        }
        Scene::fixture(&marks)
    };
    let early = ledge(450, false);
    assert_eq!(takeoff(&early, 822., None, None, false), None);
    assert_eq!(
        takeoff(&ledge(364, false), 841., None, None, false),
        Some("gap-route")
    );
    assert_eq!(
        takeoff(&early, 822., None, Some(600), false),
        Some("gap-route")
    );
    assert_eq!(
        takeoff(&ledge(450, true), 822., None, None, false),
        Some("gap-route")
    );
    // Replay the approach at 840 px/s with Ade still on the floor.
    let mut c = Controller::default();
    for i in 0..=16 {
        let lip = 590 - i * 14;
        let s = if i < 8 {
            approach(lip)
        } else {
            ledge(lip, false)
        };
        let d = tick(&mut c, i, &s);
        assert_eq!(d.action == Action::Jump, i == 16, "lip {lip}");
    }
}

#[test]
fn waits_for_a_lower_shot_at_the_edge_of_grapple_range() {
    let mut c = jumping();
    for i in 21..=39 {
        let face = match i {
            38 => 422,
            39 => 428,
            _ => 417,
        };
        let x = 609 + (37 - i) * 11;
        let scene = Scene::fixture(&[
            person(PLAYER, face),
            person(FEET, face + 32),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        assert_eq!(d.action == Action::Grapple, i == 39, "tick {i}");
    }
}

#[test]
fn distant_first_shot_waits_one_more_tick_on_descent() {
    let mut c = jumping();
    for i in 21..=43 {
        let face = match i {
            42 => 452,
            43 => 461,
            _ => 425,
        };
        let mut marks = vec![
            person(PLAYER, face),
            person(FEET, face + 32),
            mark(GAP, 209, 751, 591),
        ];
        if i >= 37 {
            let x = 684 + (42 - i) * 10;
            marks.push(mark(ANCHOR, x - 4, x + 4, 288));
        } else {
            let x = 580 - (i - 21) * 10;
            marks.push(mark(GOLD, x - 4, x + 4, 420));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if i == 43 {
            assert_eq!(d.action, Action::Grapple);
        } else {
            assert!(!d.action.press(), "early shot at tick {i}");
        }
    }
}

#[test]
fn transfer_waits_for_the_distant_lamp_and_rejects_late_shots() {
    // Run 1, frames 3392 and 3394. The old rule fired two ticks earlier.
    assert!(!transfer_ready(606, 317, 744.));
    assert!(transfer_ready(581, 358, 743.));
    // Run 2, frame 6692. A close lamp in Rush needs a higher shot.
    assert!(transfer_ready(409, 296, 986.));
    // Run 1, frame 2318. The hook crossed the row behind the lamp.
    assert!(!transfer_ready(451, 371, 971.));
    assert!(!transfer_ready(399, 300, 971.));
    assert!(!transfer_ready(625, 390, 745.));
}

#[test]
fn repeated_images_do_not_retime_the_descent_or_bridge_a_pose_loss() {
    let mut flight = Flight::default();
    flight.latch(Frame::default());
    let swing = flight.swing.as_mut().unwrap();
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let pose = |t, y, x| Frame {
        t,
        face: Some((287, y)),
        feet: Some((287, y + 35)),
        anchor: Some(x),
        ..Frame::default()
    };
    // Run 4, frames 10576–10580. The clock still advances on duplicates.
    for (t, y, x, fresh) in [
        (0., 311, 735, true),
        (0.010800, 311, 735, false),
        (0.033387, 352, 702, true),
        (0.046309, 352, 702, false),
        (0.066623, 386, 669, true),
    ] {
        assert_eq!(swing.observe(pose(t, y, x), false), fresh);
    }
    assert_eq!(swing.descent.map(|p| p.t), [0., 0.033387, 0.066623]);
    assert!(planner::closing_transfer(&gap, &swing.descent, 669, 942.));
    let mut stale = swing.descent;
    stale[2].t = 0.081;
    assert!(!planner::closing_transfer(&gap, &stale, 669, 942.));
    assert!(!swing.observe(Frame::default(), false));
    assert!(swing.observe(pose(0.078, 400, 653), false));
    assert!(!planner::closing_transfer(&gap, &swing.descent, 653, 927.));
}

#[test]
fn predictive_rush_reserves_time_for_takeoff_and_a_grapple() {
    let run = |predictive, gauge| {
        let mut controller = Controller::new(Policy::predictive(predictive));
        for i in 0..=12 {
            let x = 740 - i * 10;
            let mut marks = vec![
                mark(FLOOR, 209, 751, 591),
                mark(PLAYER, 291, 301, 541),
                person(FEET, 586),
                mark(ANCHOR, x - 5, x + 5, 288),
            ];
            for y in [341, 380, 419, 457] {
                for u in [x - 175, x - 137, x - 98] {
                    marks.push(mark(GOLD, u - 5, u + 5, y));
                }
            }
            let mut scene = Scene::fixture(&marks);
            scene.rush = gauge;
            let d = tick(&mut controller, i, &scene);
            if i == 12 {
                return (d.action, d.reason);
            }
            assert_eq!(d.action, Action::Wait);
        }
        unreachable!()
    };
    assert_eq!(run(true, 1), (Action::Wait, "rush-approach"));
    assert_eq!(run(true, 8), (Action::Wait, "rush-approach"));
    assert_eq!(run(true, 9), (Action::Jump, "rush-lane"));
    assert_eq!(run(false, 1), (Action::Jump, "rush-lane"));
}

#[test]
fn rush_exit_suppresses_a_first_grapple_only_on_recent_clear_floor() {
    let attempt = |exit, hazard| {
        let mut marks = vec![
            mark(FLOOR, 209, 751, 591),
            mark(ANCHOR, 495, 505, 288),
            person(PLAYER, 415),
            person(FEET, 445),
        ];
        if let Some(kind) = hazard {
            marks.push(mark(kind, 380, 600, 555));
        }
        let mut scene = Scene::fixture(&marks);
        scene.rush = 0;
        let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
        d.frame.motion.speed = Some(1030.);
        d.frame.t = 0.3;
        d.evidence.rush_exit = exit;
        let mut flight = Flight {
            airborne: true,
            launch: Some(0.),
            ..Default::default()
        };
        flight.update(&scene, &[d.frame; 3], d, 415).action
    };
    assert_eq!(attempt(true, None), Action::Wait);
    assert_eq!(attempt(false, None), Action::Grapple);
    for hazard in [GAP, LASER, OBSTACLE] {
        assert_eq!(attempt(true, Some(hazard)), Action::Grapple);
    }
}

#[test]
fn a_lingering_rush_lamp_is_skipped_only_over_clear_floor() {
    let transfer = |gauge, terrain| {
        let mut controller = Controller::default();
        // No landing estimate for a latch outside the fitted range.
        controller.flight.latch(Frame::default());
        for i in 0..=10 {
            let x = 676 - i * 16;
            let y = if i == 10 { 318 } else { 270 };
            let mut s = Scene::fixture(&[
                person(PLAYER, y),
                person(FEET, y + 36),
                mark(ANCHOR, x - 5, x + 5, 288),
                terrain,
            ]);
            s.rush = if i == 10 { gauge } else { 1 };
            let d = tick(&mut controller, i, &s);
            if i == 10 {
                return d.action;
            }
            assert_eq!(d.action, Action::Wait);
        }
        unreachable!()
    };
    let floor = mark(FLOOR, 209, 751, 591);
    assert_eq!(transfer(0, floor), Action::Wait);
    assert_eq!(transfer(1, floor), Action::Transfer);
    assert_eq!(transfer(0, mark(GAP, 209, 751, 591)), Action::Transfer);
}

#[test]
fn a_blink_needs_a_measured_rise_and_an_approaching_lamp_over_the_gap() {
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let samples = [(0., 456, 436), (0.006, 447, 421), (0.036, 438, 407)].map(|(t, y, x)| {
        let mut f = Frame {
            t,
            face: Some((295, y)),
            anchor: Some(x),
            ..Frame::default()
        };
        f.motion.speed = Some(838.);
        f
    });
    assert_eq!(route::blink_ascent(&gap, &samples), Some(438));
    assert_eq!(route::blink_ascent(&approach(500), &samples), None);
    for change in [
        "hidden",
        "falling",
        "late",
        "stationary",
        "healing",
        "speed",
    ] {
        let mut frames = samples;
        match change {
            "hidden" => frames[2].face = None,
            "falling" => frames[2].face = Some((295, 453)),
            "late" => frames[2].t = 0.081,
            "stationary" => frames.iter_mut().for_each(|p| p.anchor = Some(407)),
            "healing" => frames[2].healing_y = Some(450),
            _ => frames[2].motion.speed = None,
        }
        assert_eq!(route::blink_ascent(&gap, &frames), None, "{change}");
    }
}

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
    assert_eq!(flight.occluded_hold(&gap, &recent), None);
    flight.held = Some((Action::Grapple, 0.017));
    assert_eq!(flight.occluded_hold(&gap, &recent), Some("pending-grapple"));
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
fn incomplete_transfer_needs_a_moving_hook_at_the_lamp() {
    let prepare = |action: Option<Action>| {
        let mut c = Controller::default();
        c.flight.airborne = true;
        c.flight.held = action.map(|a| (a, 0.0));
        let visible = Scene::fixture(&[
            mark(GAP, 209, 751, 591),
            person(PLAYER, 450),
            person(FEET, 478),
        ]);
        tick(&mut c, 6, &visible);
        c
    };
    let hidden = |x: i32, y, lamp: i32| {
        let mut marks = vec![mark(GAP, 209, 751, 591)];
        if x > 0 {
            marks.push(mark(HOOK, x - 4, x + 4, y));
        }
        if lamp > 0 {
            marks.push(mark(ANCHOR, lamp - 4, lamp + 4, 288));
        }
        Scene::fixture(&marks)
    };
    let first = hidden(479, 288, 519);
    let mut idle = prepare(None);
    assert_eq!(tick(&mut idle, 7, &first).action, Action::Wait);
    let mut grapple = prepare(Some(Action::Grapple));
    assert_eq!(tick(&mut grapple, 7, &first).action, Action::Release);
    for bad in [
        hidden(0, 288, 507),
        hidden(467, 288, 0),
        hidden(467, 281, 507),
        hidden(467, 288, 620),
        hidden(467, 288, 519),
        hidden(491, 288, 531),
    ] {
        let mut c = prepare(Some(Action::Transfer));
        assert_eq!(tick(&mut c, 7, &first).reason, "settling-hook");
        assert_eq!(tick(&mut c, 8, &bad).action, Action::Release);
        assert_eq!(tick(&mut c, 9, &first).action, Action::Wait);
    }
    let mut stalled = prepare(Some(Action::Transfer));
    for i in 7..=9 {
        let d = tick(&mut stalled, i, &first);
        assert_eq!(d.action, if i < 9 { Action::Hold } else { Action::Release });
    }
    let mut timeout = prepare(Some(Action::Transfer));
    assert_eq!(
        timeout.step(&first, 186_000, 186_000, true).action,
        Action::Release
    );
    let mut late = prepare(Some(Action::Transfer));
    assert_eq!(tick(&mut late, 11, &approach(400)).action, Action::Hold);
    assert_eq!(tick(&mut late, 13, &first).action, Action::Release);
    let mut lost_focus = prepare(Some(Action::Transfer));
    assert_eq!(tick(&mut lost_focus, 7, &first).action, Action::Hold);
    assert_eq!(
        lost_focus.step(&first, 133_336, 133_336, false).action,
        Action::Release
    );
}

#[test]
fn first_grapple_needs_two_settled_samples_before_holding_without_a_pose() {
    let sample = |lamp, hook, y, visible| {
        let mut marks = vec![
            mark(GAP, 209, 750, 591),
            mark(ANCHOR, lamp - 4, lamp + 4, 287),
            mark(HOOK, hook - 4, hook + 4, y),
        ];
        if visible {
            marks.extend([person(PLAYER, 555), person(FEET, 594)]);
        }
        Scene::fixture(&marks)
    };
    let prepare = || {
        let mut c = Controller::default();
        c.flight.airborne = true;
        c.flight.held = Some((Action::Grapple, 0.));
        tick(&mut c, 6, &sample(607, 548, 288, true));
        c
    };
    for bad in [
        sample(607, 548, 288, false),
        sample(607, 519, 288, false),
        sample(579, 519, 281, false),
        sample(579, 540, 288, false),
    ] {
        let mut c = prepare();
        assert_eq!(tick(&mut c, 7, &bad).action, Action::Release);
        assert_eq!(tick(&mut c, 8, &bad).action, Action::Wait);
    }
    let mut c = prepare();
    let hidden = sample(579, 519, 289, false);
    assert_eq!(tick(&mut c, 7, &hidden).reason, "settling-hook");
    assert!(c.flight.swing.is_none());
    assert_eq!(tick(&mut c, 8, &hidden).reason, "tracking-hook");
    assert!(c.flight.swing.is_some());
    let gone = Scene::fixture(&[mark(GAP, 209, 750, 591)]);
    assert_eq!(tick(&mut c, 9, &gone).action, Action::Release);
}

#[test]
fn transfer_can_confirm_while_hidden_then_follow_normal_release_timing() {
    let mut c = Controller::default();
    c.flight.airborne = true;
    c.flight.held = Some((Action::Transfer, 0.0));
    for i in 6..=39 {
        let mut marks = vec![mark(GAP, 209, 751, 591)];
        if (7..=9).contains(&i) {
            let x = 347 - (i - 7) * 12;
            marks.extend([
                mark(HOOK, x - 4, x + 4, 288),
                mark(ANCHOR, x + 36, x + 44, 288),
            ]);
        } else {
            marks.extend([person(PLAYER, 440), person(FEET, 476)]);
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        match i {
            7..=8 => assert_eq!(d.reason, "settling-hook"),
            9 => {
                assert_eq!(d.reason, "tracking-hook");
                assert_eq!(c.flight.swing.as_ref().unwrap().highest, None);
            }
            10..=38 => assert_eq!(d.reason, "attached"),
            39 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
            _ => {}
        }
    }
}

#[test]
fn only_a_continuously_visible_latch_can_sustain_a_hold_during_occlusion() {
    for stop in ["lost-hook", "focus", "timeout", "no-hold"] {
        let mut c = Controller::default();
        c.flight.held = (stop != "no-hold").then_some((Action::Transfer, 0.0));
        for i in 1..=27 {
            let x = 435 - i * 7;
            let mut marks = vec![mark(GAP, 209, 751, 591)];
            if i <= 4 || stop != "lost-hook" {
                marks.push(mark(HOOK, x - 4, x + 4, 288));
            }
            if i <= 3 {
                marks.extend([person(PLAYER, 490), person(FEET, 540)]);
            }
            let t = i as u64 * 16_667;
            let d = c.step(&Scene::fixture(&marks), t, t, i <= 4 || stop != "focus");
            if i <= 3 {
                continue;
            }
            if stop == "no-hold" {
                assert_eq!(d.action, Action::Wait);
                break;
            }
            if i == 4 || (stop == "timeout" && i < 24) {
                assert_eq!((d.action, d.reason), (Action::Hold, "tracking-hook"));
            } else {
                assert_eq!(d.action, Action::Release);
                assert_eq!(d.state, State::Suspended);
                break;
            }
        }
    }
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
        flight.latch(frame(0, Some(430), 530));
        flight
    };
    let mut flight = confirmed();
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
    flight.latch(latch);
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
    assert!(!swing.apex_flash(&gap, &first, 0.));
    swing.hook_at_edge = true;
    assert!(swing.apex_flash(&gap, &first, 0.));
    let floor = Scene::fixture(&[mark(FLOOR, 209, 750, 591)]);
    assert!(!swing.apex_flash(&floor, &first, 0.));
    let mut bad = gap.clone();
    bad.hp = 0;
    assert!(!swing.apex_flash(&bad, &first, 0.));
    bad.hp = 27;
    bad.rush = 80;
    assert!(!swing.apex_flash(&bad, &first, 0.));
    for case in [
        "late", "stale", "falling", "hook", "missing", "distant", "speed",
    ] {
        let mut rows = first;
        match case {
            "late" => rows[2].t = 0.594,
            "stale" => rows[0].t -= 0.1,
            "falling" => rows[1].face = Some((284, 265)),
            "hook" => rows[1].hook = Some((315, 288)),
            "missing" => rows[2].healing_y = None,
            "distant" => rows[2].healing_y = Some(380),
            _ => rows[2].motion.speed = None,
        }
        assert!(!swing.apex_flash(&gap, &rows, 0.), "{case}");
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
    assert!(!swing.apex_flash(&gap, &second, 0.));
    assert_eq!(flight.occluded_hold(&gap, &first), Some("healing-swing"));
    assert_eq!(flight.occluded_hold(&gap, &second), Some("healing-swing"));
    let third = [
        flash,
        second[2],
        Frame {
            t: 0.591,
            ..second[2]
        },
    ];
    assert_eq!(flight.occluded_hold(&gap, &third), None);
    assert_eq!(flight.healing_height(&gap, &third), Some(288));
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
            flight.occluded_hold(&gap, &recent),
            Some("pending-transfer")
        );
        assert!(flight.swing.is_none());
    }
    assert!(!Flight::flying_transfer(&gap, &recent, 0.136));
    let mut stray = recent;
    stray[2].hook = Some((403, 288));
    assert!(!Flight::flying_transfer(&gap, &stray, 0.117));
    recent.rotate_left(1);
    recent[2] = sample(0.134, 526, 561, Some((491, 288)));
    assert_eq!(flight.occluded_hold(&gap, &recent), Some("tracking-hook"));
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
    let mut shot = Flight {
        airborne: true,
        held: Some((Action::Transfer, 0.)),
        ..Default::default()
    };
    let mut first = recent;
    first[2].motion.speed = Some(740.);
    first[2].t = 0.034;
    assert_eq!(shot.healing_height(&gap, &first), Some(392));
    first[2].t = 0.061;
    assert_eq!(shot.healing_height(&gap, &first), None);
}

#[test]
fn recovers_a_low_swing_after_occlusion_without_pressing_again() {
    // Run 2, frames 5805–5807. The feet are at floor height over a gap.
    let mut c = Controller::default();
    for (i, x) in [347, 335, 322].into_iter().enumerate() {
        let s = Scene::fixture(&[
            person(PLAYER, 577 - 6 * i as i32),
            person(FEET, 594),
            mark(GAP, 210, 750, 591),
            mark(HOOK, x - 5, x + 5, 288),
        ]);
        let d = tick(&mut c, i as i32, &s);
        assert_eq!(d.action, Action::Wait);
        assert_eq!(c.flight.swing.is_some(), i == 2);
    }
    assert!(c.flight.held.is_none());
}

#[test]
fn low_latch_needs_three_observations_before_a_swing_and_transfer() {
    let mut c = jumping();
    let mut actions = Vec::new();
    for i in 21..=94 {
        let x = 620 - 10 * (i - 21);
        let (head, feet) = match i {
            35..=38 => (525, 580), // near floor height but the floor is missing
            39..=76 => (270, 310),
            77.. => (340, 375),
            _ => (425, 460),
        };
        let mut marks = vec![
            person(PLAYER, head),
            person(FEET, feet),
            mark(GAP, 209, 751, 591),
        ];
        if i < 35 {
            marks.push(mark(ANCHOR, x - 4, x + 4, 288));
        }
        if (35..=38).contains(&i) {
            marks.push(mark(HOOK, 435 - (i - 35) * 10, 445 - (i - 35) * 10, 288));
        }
        if i >= 70 {
            marks.push(mark(ANCHOR, 665 - (i - 70) * 10, 675 - (i - 70) * 10, 288));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if i == 36 {
            assert_eq!(d.reason, "await-hook");
        }
        if i == 37 {
            assert_eq!(d.reason, "attached");
        }
        if d.action.press() || d.action == Action::Release {
            actions.push((d.action, d.reason));
        }
    }
    assert_eq!(
        actions,
        [
            (Action::Release, "tap-complete"),
            (Action::Grapple, "chandelier"),
            (Action::Release, "swing-release"),
            (Action::Transfer, "next-chandelier"),
            // No second latch in this sequence. The transfer must time out.
            (Action::Release, "hook-timeout"),
        ]
    );
}

#[test]
fn stale_missing_or_unfocused_frames_cancel_a_hold() {
    let t = 21 * 16_667;
    for reason in [
        "focus",
        "lost-player",
        "unknown-screen",
        "stale",
        "result",
        "lost-terrain",
        "overflow",
    ] {
        let mut c = jumping();
        let mut s = approach(400);
        let mut observed = t;
        match reason {
            "lost-player" => s = Scene::fixture(&[mark(FLOOR, 209, 751, 591)]),
            "lost-terrain" => s = Scene::fixture(&[person(PLAYER, 540), person(FEET, 590)]),
            "unknown-screen" => s.fragments = -1,
            "stale" => observed += STALE_US + 1,
            "result" => s.total_score = 123,
            "overflow" => s.overflow = 1,
            _ => (),
        }
        let d = c.step(&s, t, observed, reason != "focus");
        assert_eq!(d.action, Action::Release, "{reason}");
        assert_eq!(
            d.state,
            if reason == "result" {
                State::GameOver
            } else {
                State::Suspended
            }
        );
        assert_eq!(c.step(&s, t, observed, false).action, Action::Wait);
    }
}

#[test]
fn a_repeated_pose_cannot_keep_a_key_down_and_zero_hp_is_not_a_result() {
    let mut c = jumping();
    let mut scene = approach(410);
    scene.hp = 0;
    scene.rush = 0;
    let d = tick(&mut c, 21, &scene);
    assert!(!d.rush);
    assert_eq!(d.action, Action::Hold);
    tick(&mut c, 22, &scene);
    tick(&mut c, 23, &scene);
    let stopped = tick(&mut c, 24, &scene);
    assert_eq!(stopped.reason, "stationary");
    assert_eq!(stopped.action, Action::Release);
}

#[test]
fn rush_launch_needs_three_running_poses_a_moving_pattern_and_a_clear_floor() {
    let mut marks = vec![mark(FLOOR, 209, 751, 591), mark(PLAYER, 291, 301, 541)];
    for y in [341, 380, 419, 457] {
        for x in [625, 663, 702] {
            marks.push(mark(GOLD, x - 5, x + 5, y));
        }
    }
    let mut scene = Scene::fixture(&marks);
    let mut sample = Frame::new(&scene, 1., true, &mut Scroll::default());
    sample.motion.speed = Some(850.);
    sample.motion.step = Some(14);
    let mut poses = [sample; 3];
    assert!(!route::rush_takeoff(&scene, &poses, None));
    scene.rush = 100;
    assert!(route::rush_takeoff(&scene, &poses, None));
    assert!(!route::rush_takeoff(&scene, &poses, Some(510)));
    poses[0].face = None;
    assert!(!route::rush_takeoff(&scene, &poses, None));
    poses[0] = sample;
    poses[2].feet = Some((280, 505));
    assert!(!route::rush_takeoff(&scene, &poses, None));
    poses[2] = sample;
    for f in &mut poses {
        f.motion.step = Some(0);
    }
    assert!(!route::rush_takeoff(&scene, &poses, None));
    marks.push(mark(LASER, 500, 710, 525));
    let mut hazard = Scene::fixture(&marks);
    hazard.rush = 99;
    assert!(!route::rush_takeoff(&hazard, &[sample; 3], Some(720)));
}

#[test]
fn early_grapple_needs_a_lamp_that_will_still_be_ahead_at_dispatch() {
    let shot = |x, speed, elapsed| route::grapple_ready(x, 439, speed, elapsed, false);
    assert!(shot(406, 832., 0.1656));
    assert!(!shot(406, 832., 0.1498));
    assert!(!shot(406, 600., 0.1656));
    assert!(!shot(399, 887., 0.167));
    assert!(!shot(411, 860., 0.166));
    assert!(!shot(396, 880., 0.198));
}

#[test]
fn a_fast_anchor_can_leave_the_window_in_one_callback() {
    let mut c = jumping();
    // Keep the closing chandelier visible during the tap and release.
    for i in 21..=31 {
        let x = 405 + (31 - i) * 14;
        let scene = Scene::fixture(&[
            person(PLAYER, 425),
            person(FEET, 456),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        if i == 31 {
            assert_eq!(d.action, Action::Grapple);
        }
    }
}

#[test]
fn two_hook_samples_extend_the_timeout_only_until_confirmation() {
    let mut c = jumping();
    let mut pressed = None;
    for i in 21..=50 {
        let x = 620 - 10 * (i - 21);
        let mut marks = vec![
            person(PLAYER, 425),
            person(FEET, 460),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ];
        let count = i - pressed.unwrap_or(i);
        if count >= 12 {
            marks.push(mark(HOOK, 550 - count * 10, 560 - count * 10, 288));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if d.action == Action::Grapple {
            pressed = Some(i);
        }
        if count == 13 {
            assert_eq!(d.reason, "await-hook");
        }
        if count == 14 {
            assert_eq!(d.reason, "attached");
            return;
        }
    }
    panic!("expected a confirmed grapple");
}
