use super::*;

#[test]
fn intervals_preserve_speed_limits_and_censored_support() {
    let jump = Flight::jump(878.).unwrap();
    let contact = jump.contact(0., 878.).unwrap();
    assert_eq!(contact.pad_px, 44);
    assert!(contact.travel_px > 441. && contact.travel_px < 442.);
    assert_eq!(Flight::jump(878.01).unwrap_err(), Unsupported::Speed);
    assert_eq!(Flight::jump(507.99).unwrap_err(), Unsupported::Speed);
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
