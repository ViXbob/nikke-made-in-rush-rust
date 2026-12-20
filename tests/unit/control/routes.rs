use super::*;

#[test]
fn forward_projection_removes_only_past_ground() {
    use crate::control::route::{Coast, coast, forward_coast};
    use crate::physics::ROOT_X;
    let gap = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    assert_eq!(coast(&gap, 362, 170), Coast::Unknown);
    assert_eq!(forward_coast(&gap, 362, 170), Coast::FatalGap);
    assert_eq!(forward_coast(&gap, ROOT_X - 1, 12), Coast::Unknown);
    assert_eq!(forward_coast(&gap, 698, 60), Coast::Unknown);
    assert_eq!(forward_coast(&gap, 500, 0), Coast::Unknown);
    let edge = Scene::fixture(&[mark(FLOOR, 210, 310, 591), mark(GAP, 310, 750, 591)]);
    assert_eq!(forward_coast(&edge, 362, 170), Coast::Unknown);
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
