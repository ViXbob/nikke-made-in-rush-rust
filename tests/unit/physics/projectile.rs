use super::*;

#[test]
fn sweep_includes_boundaries_parallel_motion_and_between_tick_contacts() {
    let rect = [1., 2., 1., 2.];
    assert_eq!(segment([0., 1.], [1., 0.], rect, 1.), Some((1., 1.)));
    assert_eq!(segment([0., 0.], [1., 0.], rect, 4.), None);
    assert_eq!(segment([0., 3.], [4., -4.], rect, 1.), Some((0.25, 0.5)));
    assert_eq!(segment([0., 3.], [4., -4.], rect, 0.24), None);
    assert_eq!(segment([0., 4.], [2., -1.], rect, 3.), None);
}

#[test]
fn conditional_transfer_angle_is_independent_of_the_observed_pose_mix() {
    let mut p = crate::model::ModelSnapshot::builtin().unwrap().physics;
    let predict = |model| project((600, 287), 740., 403., 450., 2., 8., Some((6, model)));
    let baseline = predict(p);
    assert_ne!(baseline.hit, Hit::Miss);
    for rise in [26., 28., 35.] {
        p.hook_dy = rise;
        let shot = predict(p);
        assert_eq!(
            (shot.hit, shot.ticks, shot.separation),
            (baseline.hit, baseline.ticks, baseline.separation)
        );
    }
}

#[test]
fn lamp_moves_once_and_snap_and_late_flight_are_excluded() {
    // First outward center X 363. At 840 px/s the lamp advances 14
    // per tick, giving a relative closing speed of 52.
    let shot = intercept((676, 287), 840., 399., 443., 1., 8.);
    assert_eq!(shot.hit, Hit::Core);
    assert!((shot.ticks - (1. + (676. - 14. - 363. - 73.) / 52.)).abs() < 1e-9);
    assert_eq!(shot.separation, 0.);
    let early = intercept((676, 287), 840., 399., 443., 1., 4.);
    assert_eq!(early.hit, Hit::Miss);
    assert!(early.separation > 0.);
    assert_eq!(
        intercept((676, 287), 840., 320., 350., 1., 8.).hit,
        Hit::Miss
    );
    assert_eq!(
        intercept((676, 287), 840., 399., 443., 3., 2.).hit,
        Hit::Miss
    );
    assert_eq!(
        intercept((676, 287), 840., 460., 498., 1., 8.).hit,
        Hit::Miss
    );
}

#[test]
fn four_tick_lamp_step_needs_the_matching_world_displacement() {
    use crate::vision::Mark;
    let s = Scene::fixture(&[Mark {
        kind: ANCHOR,
        left: 510,
        right: 520,
        top: 281,
        bottom: 293,
        quality: 92,
    }]);
    for dt in [0.065, 0.066, 0.067] {
        assert_eq!(lamp(&s, 580, 978., Some(65), dt, 2., 1.), Some(515));
        assert_eq!(lamp(&s, 580, 978., Some(38), dt, 2., 1.), None);
        assert_eq!(lamp(&s, 580, 978., None, dt, 2., 1.), None);
    }
    assert_eq!(lamp(&s, 580, 978., Some(65), 0.017, 2., 1.), None);
}

#[test]
fn small_sensor_errors_do_not_move_supported_launch_outside_the_swept_region() {
    for dx in -1..=1 {
        for dy in -1..=1 {
            for us in [-1000., 0., 1000.] {
                let hit = intercept(
                    (676 + dx, 287),
                    840.,
                    399. + f64::from(dy),
                    443. + f64::from(dy),
                    2. + 60. * us * 1e-6,
                    9.,
                );
                assert_ne!(hit.hit, Hit::Miss);
                assert!(hit.ticks <= 9.);
            }
        }
    }
}
