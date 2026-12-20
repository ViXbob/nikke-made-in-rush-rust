use super::*;
use crate::physics::ROOT_X;

fn pose(i: usize, y: i32, shoe: i32) -> Frame {
    Frame {
        t: 1. + i as f64 / 60.,
        active: true,
        face: Some((295, y)),
        feet: Some((286, shoe)),
        support: Some((209, ROOT_X + 110)),
        ..Frame::default()
    }
}

fn standing() -> (Tracker, Frame) {
    let mut m = Tracker::default();
    let mut prev = None;
    for i in 0..3 {
        let f = pose(i, 546, 590);
        let v = m.observe(f, prev, &Flight::default(), false);
        assert_eq!(v.landed(), i == 2);
        prev = Some(f);
    }
    (m, prev.unwrap())
}

#[test]
fn a_shortened_silhouette_cannot_start_a_flight_or_renew_floor_contact() {
    for marker in [None, Some(581)] {
        let (mut m, mut prev) = standing();
        for i in 3..=7 {
            let f = Frame {
                healing_y: marker,
                ..pose(i, 543, 563)
            };
            let v = m.observe(f, Some(prev), &Flight::default(), false);
            assert!(!v.ascent && !v.landed() && !v.reliable_feet);
            assert_eq!(v.retained(), i <= 6);
            prev = f;
        }
    }
}
#[test]
fn duplicate_contact_cannot_establish_or_renew_a_landing() {
    let mut m = Tracker::default();
    let mut prev = None;
    for i in 0..4 {
        let f = pose(i, 543, 591);
        let v = m.observe(f, prev, &Flight::default(), i >= 2);
        assert!(!v.landed());
        if i < 2 {
            prev = Some(f);
        }
    }
    let (mut m, prev) = standing();
    let f = pose(6, 546, 590);
    assert!(m.observe(f, Some(prev), &Flight::default(), true).landed());
    assert!(
        !m.observe(pose(7, 545, 563), Some(prev), &Flight::default(), false)
            .retained()
    );
}
#[test]
fn a_hook_or_lost_floor_invalidates_standing_memory() {
    for broken in [
        Frame {
            support: None,
            ..pose(3, 543, 563)
        },
        Frame {
            hook: Some((385, 288)),
            ..pose(3, 543, 563)
        },
    ] {
        let (mut m, prev) = standing();
        assert_eq!(
            m.observe(broken, Some(prev), &Flight::default(), false)
                .contact,
            Contact::Unknown
        );
        assert!(
            !m.observe(pose(4, 543, 563), Some(broken), &Flight::default(), false)
                .retained()
        );
    }
}
#[test]
fn real_ascent_survives_occlusion_with_or_without_a_command() {
    for commanded in [false, true] {
        let (mut m, prev) = standing();
        let flight = Flight {
            jump_pressed: commanded.then_some(prev.t),
            ..Default::default()
        };
        let f = Frame {
            healing_y: Some(575),
            ..pose(3, 535, 552)
        };
        let v = m.observe(f, Some(prev), &flight, false);
        assert!(v.ascent && v.contact == Contact::Unknown);
    }
}

#[test]
fn missing_or_clipped_shoes_are_not_negative_ground_evidence() {
    use super::super::Belief;
    for (face, feet, healing_y) in [
        (Some((295, 543)), None, None),
        (None, None, Some(581)),
        (Some((295, 543)), Some((267, 563)), Some(581)),
    ] {
        let (mut tracker, prev) = standing();
        let mut belief = Belief {
            modes: [1., 0., 0., 0.],
            ..Default::default()
        };
        let f = Frame {
            face,
            feet,
            healing_y,
            ..pose(3, 543, 563)
        };
        let flight = Flight::default();
        let motion = tracker.observe(f, Some(prev), &flight, false);
        assert!(!motion.reliable_feet && !motion.ascent && !motion.landed());
        let (height, _, spread, _) =
            belief.observe_pose(f, &flight, false, false, false, Some(motion));
        assert!(belief.modes[0] > 0.9 && belief.modes[1] < 0.1);
        assert!(belief.cross_offset.is_none());
        if face.is_none() {
            assert_eq!(height, Some(602.));
            assert_eq!(spread, 25.);
            assert!(!motion.retained());
        } else {
            assert_eq!(height, Some(578.));
            assert_eq!(spread, 12.);
        }
    }
}
