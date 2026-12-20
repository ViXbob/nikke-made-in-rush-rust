use super::*;

#[test]
fn briefly_hidden_objects_reuse_ids_only_at_consistent_positions() {
    let size = Size {
        width: 960,
        height: 740,
    };
    let mark = |kind, x, y| Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 5,
        bottom: y + 5,
        ..Mark::default()
    };
    for kind in [
        GOLD, CHOCOLATE, OBSTACLE, ANCHOR, LASER, PLAYER, FEET, HEALING,
    ] {
        let pose = matches!(kind, PLAYER | FEET | HEALING);
        let at = |i| {
            if pose {
                mark(kind, 286, 390 + 10 * i)
            } else {
                mark(kind, 600 - 10 * i, 420)
            }
        };
        let mut tr = Tracker::default();
        tr.observe(&[at(0)], size, 1);
        tr.observe(&[at(1)], size, 16_001);
        tr.observe(&[], size, 32_001);
        tr.observe(&[], size, 48_001);
        assert!(tr.tracks.is_empty());
        tr.observe(&[at(4), at(4)], size, 64_001);
        assert_eq!((tr.tracks[0].id, tr.tracks[1].id), (1, 2));
        assert_eq!(
            tr.tracks[0].velocity,
            Some(if pose { (0, 625) } else { (-625, 0) })
        );
    }
    for (x, t) in [(608, 48_001), (570, 79_000)] {
        let mut tr = Tracker::default();
        tr.observe(&[mark(GOLD, 600, 420)], size, 1);
        tr.observe(&[mark(GOLD, 590, 420)], size, 16_001);
        tr.observe(&[], size, 32_001);
        tr.observe(&[mark(GOLD, x, 420)], size, t);
        assert_ne!(tr.tracks[0].id, 1);
    }
}

#[test]
fn associates_coins_once_and_resets_after_a_gap() {
    let size = Size {
        width: 960,
        height: 740,
    };
    let coin = |x| Mark {
        kind: GOLD,
        left: x,
        right: x + 35,
        ..Default::default()
    };
    let mut tracker = Tracker::default();
    tracker.observe(&[coin(350), coin(388)], size, 1000);
    tracker.observe(&[coin(339), coin(377), coin(415)], size, 21000);
    assert_eq!(
        tracker.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(tracker.scroll, Some(-550));
    tracker.observe(&[coin(330)], size, 150000);
    assert_eq!(tracker.tracks[0].id, 4);
    assert_eq!(tracker.scroll, None);
    tracker.observe(&[], size, 166667);
    assert!(tracker.tracks.is_empty());
}

fn landmark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 5,
        bottom: y + 5,
        quality: 100,
    }
}

#[test]
fn a_compressed_interval_then_a_repeat_cannot_shift_the_grid_or_lamp_id() {
    let mut tracker = Tracker::default();
    let mut us = 1;
    // Live-37's last lamp advanced 667 -> 667 -> 638 -> 638 -> 609.
    // Start with a short interval to trigger the old velocity alias.
    for (x, dt, step) in [
        (681, 0, None),
        (667, 5_000, Some(14)),
        (667, 17_000, Some(0)),
        (638, 21_701, Some(29)),
        (638, 12_508, Some(0)),
        (609, 17_823, Some(29)),
    ] {
        us += dt;
        let mut marks = vec![landmark(ANCHOR, x, 287)];
        for y in [458, 496] {
            for i in 0..8 {
                marks.push(landmark(GOLD, x - 266 + i * 38, y));
            }
        }
        let scene = Scene::fixture(&marks);
        tracker.update(&scene, REFERENCE, us);
        let expected = step.map(|pixels| -pixels * 1_000_000 / dt as i32);
        assert_eq!(tracker.scroll, expected);
        for (i, t) in tracker.tracks.iter().enumerate() {
            assert_eq!(t.id, i as u32 + 1);
            assert_eq!(t.mark, marks[i]);
            assert_eq!(t.velocity.map(|v| v.0), expected);
        }
    }
}

#[test]
fn hidden_lamp_uses_measured_grid_travel_including_a_duplicate() {
    let mut tracker = Tracker::default();
    let scene = |x, lamp| {
        let mut marks = vec![landmark(GOLD, x - 100, 458)];
        if lamp {
            marks.push(landmark(ANCHOR, x, 287));
        }
        Scene::fixture(&marks)
    };
    tracker.update(&scene(681, true), REFERENCE, 1);
    tracker.update(&scene(667, true), REFERENCE, 5_001);
    tracker.update(&scene(667, false), REFERENCE, 22_001);
    assert_eq!(tracker.scroll, Some(0));
    tracker.update(&scene(638, true), REFERENCE, 39_001);
    assert_eq!(tracker.tracks[1].id, 2);
    assert_eq!(tracker.tracks[1].velocity, Some((-852, 0)));
    tracker.observe(&[], REFERENCE, 55_001);
    assert_eq!(tracker.scroll, None);
}

#[test]
fn non_reference_velocity_stays_in_image_pixels_and_a_resize_breaks_tracks() {
    let mut tr = Tracker::default();
    let size = Size {
        width: 480,
        height: 370,
    };
    tr.observe(&[landmark(ANCHOR, 190, 144)], size, 1);
    tr.observe(&[landmark(ANCHOR, 183, 144)], size, 16_001);
    assert_eq!(tr.scroll, Some(-437));
    assert_eq!(tr.tracks[0].id, 1);
    tr.observe(&[landmark(ANCHOR, 183, 144)], REFERENCE, 32_001);
    assert_eq!(tr.scroll, None);
    assert_ne!(tr.tracks[0].id, 1);
}
