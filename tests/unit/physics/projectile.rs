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
