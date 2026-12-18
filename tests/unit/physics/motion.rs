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
