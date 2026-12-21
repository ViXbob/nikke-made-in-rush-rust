use super::*;

#[test]
fn intervals_preserve_speed_limits_and_censored_support() {
    let jump = Flight::ground_route(878.).unwrap();
    let contact = jump.contact(0., 878.).unwrap();
    assert_eq!(contact.pad_px, 44);
    assert!(contact.travel_px > 441. && contact.travel_px < 442.);
    assert_eq!(
        Flight::ground_route(878.01).unwrap_err(),
        Unsupported::Speed
    );
    assert_eq!(
        Flight::ground_route(507.99).unwrap_err(),
        Unsupported::Speed
    );
    assert!(
        jump.contact(jump.curve.seconds + jump.margin_s + 0.001, 878.)
            .is_none()
    );
    assert!(jump.contact(0., f64::NAN).is_none());
    assert_eq!(
        Flight::swing(977., 358, None, None).unwrap_err(),
        Unsupported::Hook
    );
    assert!(Flight::swing(977., 359, None, None).is_ok());
    assert_eq!(
        Flight::swing(978., 398, None, None).unwrap_err(),
        Unsupported::Speed
    );
}

#[test]
fn projected_and_actual_fast_swings_require_the_same_release_and_hook_support() {
    let model = crate::model::ModelSnapshot::builtin().unwrap();
    let fit = model.physics.motion.unwrap().swing.unwrap();
    let speed = fit.max_speed;
    let hook = fit.hook[0];
    let apply = |hook, delay| Flight::swing(speed, hook, Some(fit), delay);
    assert_eq!(apply(hook, None).unwrap_err(), Unsupported::Schedule);
    let latest = fast::HOLD - fit.release_s[0];
    assert_eq!(
        apply(hook, Some(latest + 0.001)).unwrap_err(),
        Unsupported::Schedule
    );
    let supported = apply(hook, Some(latest - 0.001)).unwrap();
    assert!(supported.curve.fast());
    assert_eq!(
        apply(hook - 1, Some(latest - 0.001)).unwrap_err(),
        Unsupported::Hook
    );
    let measured = fit.predict(speed, hook, fit.release_s[0] + 0.001).unwrap();
    assert_eq!(supported.curve.seconds, measured.0.seconds);
    assert_eq!(supported.margin_s, measured.1);
    assert_eq!(
        Flight::swing(speed + 0.01, hook, Some(fit), Some(0.1)).unwrap_err(),
        Unsupported::Speed
    );
}

#[test]
fn vertical_time_is_independent_of_scroll_and_ground_route_support() {
    let flight = Flight::jump();
    for speed in [490., 508., 878., 878.01, 922.94, 1000.] {
        let (curve, margin) = crate::physics::forecast(speed, None).unwrap();
        assert_eq!(curve.seconds, flight.curve.seconds);
        assert_eq!(margin, flight.margin_s);
        assert_eq!(curve.feet_y(0.26), flight.curve.feet_y(0.26));
        let c = flight.contact(0.4, speed).unwrap();
        assert!((c.travel_px / speed - 0.1009).abs() < 1e-9);
    }
    assert!(crate::physics::forecast(f64::NAN, None).is_err());
}

#[test]
fn a_repeat_does_not_spend_a_descent_step_and_late_contact_expires() {
    use crate::physics::{Frame, jump::Descent};
    let f = |t, y, v| Frame {
        t,
        face: Some((287, y)),
        feet: Some((287, v)),
        active: true,
        ..Default::default()
    };
    let a = f(0., 428, 459);
    let b = f(0.02, 443, 475);
    let repeat = f(0.035, 443, 475);
    let c = f(0.052, 452, 484);
    let x = Descent::observe(&[a, b, repeat], 0.393).unwrap();
    let y = Descent::observe(&[b, repeat, c], 0.410).unwrap();
    assert_eq!((x.floor, y.floor), (7, 6));
    assert_eq!(x.face(1), 452.);
    assert_eq!(x.timely(7., 0.), 1.);
    assert_eq!(x.timely(10., 0.), 0.);
    assert!(x.timely(8., -1.) < x.timely(8., 1.));
    assert!(Descent::observe(&[b, repeat, f(0.05, 428, 459)], 0.410).is_none());
    assert!(Descent::observe(&[b, repeat, repeat], 0.410).is_none());
}

#[test]
fn occluded_jump_phase_preserves_apex_ambiguity_and_rejects_an_inconsistent_pose() {
    use crate::physics::jump::LaunchPose;
    let pose = LaunchPose::face_only(0.249, 411, 447., 10.).unwrap();
    assert!((pose.phases.iter().map(|(_, w)| w).sum::<f64>() - 1.).abs() < 1e-12);
    assert!(pose.phases.iter().any(|(p, _)| p.rising(0)));
    assert!(pose.phases.iter().any(|(p, _)| !p.rising(0)));
    for (phase, _) in pose.phases {
        assert_eq!(phase.face(0), 411.);
        assert!(phase.face(6) > phase.face(0));
    }
    assert!(LaunchPose::face_only(0.515, 413, 448., 12.).is_none());
    assert!(LaunchPose::face_only(0.234, 413, 585., 12.).is_none());
    assert!(LaunchPose::face_only(0.234, 550, 448., 12.).is_none());
    assert!(LaunchPose::face_only(f64::NAN, 413, 448., 12.).is_none());
}
