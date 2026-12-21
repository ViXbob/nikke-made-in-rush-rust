use super::*;

fn shot(kind: ShotKind) -> ProjectileInput {
    ProjectileInput {
        id: "case".into(),
        kind,
        lamp: None,
        speed: None,
        face: None,
        face_x: None,
        feet: None,
        descent: None,
        rush: false,
        manual: false,
        timing: None,
    }
}

#[test]
fn no_lamp_means_a_miss_even_without_a_pose_or_speed() {
    for kind in [ShotKind::Grapple, ShotKind::Transfer] {
        for rush in [false, true] {
            let p = forecast_shot(&ProjectileInput { rush, ..shot(kind) }).unwrap();
            assert!(!p.hit);
            assert_eq!(p.reason, "no-lamp");
            assert_eq!(p.outer, 0.);
            assert_eq!(p.hit_given_delay, [0.; 3]);
            assert_eq!((p.hit_probability, p.miss_probability), (0., 1.));
            assert!((p.delay_probabilities.iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }
}

#[test]
fn timing_changes_the_mixture_without_changing_any_conditional_path() {
    let mut q = ProjectileInput {
        lamp: Some([598, 287]),
        speed: Some(958.3),
        face: Some(421.),
        feet: Some(449.),
        descent: Some(14.),
        timing: Some(Timing {
            progress: Some(1),
            previous_progress: Some(1),
            capture_offset_us: 8100,
            interval_us: 16700,
            capture_interval_us: 16000,
        }),
        ..shot(ShotKind::Transfer)
    };
    let single = forecast_shot(&q).unwrap();
    q.manual = true;
    let manual = forecast_shot(&q).unwrap();
    q.manual = false;
    q.timing.as_mut().unwrap().progress = Some(2);
    let multi = forecast_shot(&q).unwrap();
    assert!(manual.delay_probabilities[0] < single.delay_probabilities[0]);
    assert!(single.delay_probabilities[0] < multi.delay_probabilities[0]);
    assert!(multi.hit_probability > manual.hit_probability);
    for p in [&single, &manual, &multi] {
        assert_eq!(p.hit_given_delay, single.hit_given_delay);
        let expected = p
            .delay_probabilities
            .iter()
            .zip(p.hit_given_delay)
            .map(|(w, h)| w * h)
            .sum::<f64>();
        assert!((expected - p.hit_probability).abs() < 1e-12);
        assert!((1. - expected - p.miss_probability).abs() < 1e-12);
        assert_eq!(p.hit, expected >= 0.5);
    }
    q.timing.as_mut().unwrap().interval_us = 0;
    assert!(forecast_shot(&q).is_err());
}

#[test]
fn initial_grapple_and_transfer_have_independent_trajectories() {
    let mut q = ProjectileInput {
        lamp: Some([515, 287]),
        face: Some(416.),
        speed: Some(850.),
        ..shot(ShotKind::Grapple)
    };
    assert!(forecast_shot(&q).unwrap().hit);
    q.lamp = Some([740, 287]);
    assert!(!forecast_shot(&q).unwrap().hit);
    q.lamp = Some([598, 287]);
    q.face = Some(421.);
    q.feet = Some(449.);
    q.descent = Some(14.);
    q.kind = ShotKind::Transfer;
    let p = forecast_shot(&q).unwrap();
    assert_eq!(p.paths[0], "outer");
    assert!(p.hit && p.inner < p.outer);
    q.speed = Some(f64::NAN);
    assert!(forecast_shot(&q).is_err());
}

#[test]
fn missing_pose_is_explicit_and_release_or_latch_fields_are_rejected() {
    let mut q = ProjectileInput {
        lamp: Some([500, 287]),
        speed: Some(900.),
        ..shot(ShotKind::Transfer)
    };
    assert!(forecast_shot(&q).unwrap().estimated_pose);
    q.rush = true;
    assert!(forecast_shot(&q).unwrap().estimated_pose);
    assert!(
        serde_json::from_str::<ProjectileInput>(r#"{"id":"f","kind":"Grapple","hit":true}"#)
            .is_err()
    );
}
