use super::*;

fn mark(kind: i32, x: i32) -> Mark {
    Mark {
        kind,
        left: x,
        right: x + 10,
        ..Default::default()
    }
}

#[test]
fn a_long_platform_step_breaks_a_repeated_coin_grid() {
    let row = |x| [mark(FLOOR, x), mark(SILVER, x + 10), mark(SILVER, x + 48)];
    let (old, new) = (row(484), row(447));
    assert_eq!(shift(&old[1..], &new[1..]), Some(0));
    assert_eq!(shift(&old, &new), Some(37));
    assert_eq!(shift(&new, &new), Some(0));
    let mut scroll = Scroll::default();
    scroll.update(&old, 0.);
    assert_eq!(scroll.update(&new, 0.016).step, None);
    assert_eq!(scroll.update(&row(410), 0.050).step, Some(37));
    assert_eq!(scroll.update(&row(410), 0.066).step, Some(0));
    assert_eq!(scroll.update(&row(373), 0.083).step, Some(37));
}

#[test]
fn refuses_magnet_motion_when_an_anchor_is_visible() {
    let old = [mark(ANCHOR, 511), mark(GOLD, 460), mark(GOLD, 498)];
    let new = [mark(ANCHOR, 500), mark(GOLD, 433), mark(GOLD, 471)];
    assert_eq!(shift(&old, &new), Some(11));
    assert_eq!(shift(&[mark(FLOOR, 209)], &[mark(FLOOR, 209)]), Some(0));
}

#[test]
fn a_short_glow_under_ade_cannot_override_moving_coins() {
    let glow = Mark {
        right: 295,
        ..mark(LASER, 268)
    };
    let old = [glow, mark(SILVER, 510), mark(SILVER, 548)];
    let new = [glow, mark(SILVER, 500), mark(SILVER, 538)];
    assert_eq!(shift(&old, &new), Some(10));
    assert_eq!(shift(&new, &new), Some(0));
    assert_eq!(shift(&[glow], &[glow]), Some(0));
    // Full beams and short fragments away from Ade remain landmarks.
    for beam in [Mark { right: 655, ..glow }, mark(LASER, 450)] {
        assert_eq!(shift(&[beam, old[1]], &[beam, new[1]]), Some(0));
    }
}

#[test]
fn split_laser_tracks_the_world_and_still_detects_a_frozen_frame() {
    let beam = |left, right| Mark {
        left,
        right,
        ..mark(LASER, left)
    };
    let split = [beam(209, 270), beam(289, 751)];
    let old = [split[0], split[1], mark(GOLD, 304), mark(GOLD, 342)];
    let new = [
        beam(209, 274),
        beam(290, 751),
        mark(GOLD, 279),
        mark(GOLD, 317),
    ];
    assert_eq!(shift(&old, &new), Some(25));
    assert_eq!(shift(&new, &new), Some(0));
    assert_eq!(shift(&split, &split), Some(0));
    // A visible far edge still takes precedence over a dragged pickup.
    let old = [split[0], beam(289, 621), mark(SILVER, 511)];
    let new = [split[0], beam(289, 609), mark(SILVER, 485)];
    assert_eq!(shift(&old, &new), Some(12));
}

#[test]
fn speed_uses_elapsed_time_and_expires() {
    let mut scroll = Scroll::default();
    for i in 0..=10 {
        let m = scroll.update(&[mark(ANCHOR, 650 - 10 * i)], 0.02 * f64::from(i));
        if i == 10 {
            assert!((m.speed.unwrap() - 500.).abs() < 0.01);
        } else {
            assert!(m.speed.is_none());
        }
    }
    let m = scroll.update(&[mark(ANCHOR, 540)], 0.4);
    assert!(m.speed.is_none() && m.step.is_none());
}

#[test]
fn four_tick_travel_needs_independent_uncropped_terrain_and_lamp_motion() {
    let row = |x| {
        [
            mark(FLOOR, x),
            mark(ANCHOR, x + 70),
            mark(GOLD, x + 105),
            mark(GOLD, x + 143),
        ]
        .map(|m| Mark { quality: 95, ..m })
    };
    let (before, after) = (row(525), row(460));
    for jitter in [-0.001, 0., 0.001] {
        let dt = 4. / 60. + jitter;
        assert_eq!(skipped_step(&before, &after, dt, 978.), Some(65));
        assert_eq!(skipped_step(&before[1..], &after[1..], dt, 978.), None);
        let mut wrong = after;
        wrong[0] = row(487)[0]; // 38 px pickup-grid alias on a nominal edge
        assert_eq!(skipped_step(&before, &wrong, dt, 978.), None);
        assert_eq!(skipped_step(&after, &after, dt, 978.), None);
    }
    assert_eq!(skipped_step(&before, &after, 0.017, 978.), None);
    assert_eq!(skipped_step(&before, &after, 0.067, 550.), None);
    let mut scroll = Scroll::default();
    for i in 0..=10 {
        scroll.update(&row(525 + 16 * (10 - i)), f64::from(i) / 60.);
    }
    assert_eq!(scroll.update(&after, 14. / 60.).step, Some(65));
    assert_eq!(scroll.update(&after, 15. / 60.).step, Some(0));
}
