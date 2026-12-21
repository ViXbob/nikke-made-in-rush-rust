use super::*;
use crate::{
    model::ModelSnapshot,
    physics::{ProjectileInput, ShotKind, Timing, descent, projectile::shot},
};

#[test]
fn upper_contact_has_joint_support_and_a_deeper_launch_is_distinct() {
    let p = ModelSnapshot::builtin().unwrap().physics;
    assert!(upper_pass((673, 287), 385., 872., p));
    assert!(!upper_pass((673, 287), 385., 965., p));
    assert!(!upper_pass((658, 287), 399., 872., p));
    assert_eq!(offset(388., Some(290)), 16);
    assert_eq!(offset(385., Some(274)), 0);
    assert_eq!(offset(399., None), 0);
    assert_eq!(offset(393., Some(274)), 0);
    assert_eq!(phase(365.), None);
    assert!(outside(44., 82.) > 0.);
    assert_eq!(outside(44., 58.), 0.);
}

#[test]
fn calibrated_path_can_enter_core_and_still_be_a_likely_miss() {
    let mut model = ModelSnapshot::builtin().unwrap();
    let mut x = ProjectileInput {
        id: "upper crossing".into(),
        kind: ShotKind::Transfer,
        lamp: Some([685, 287]),
        speed: Some(878.7872),
        face: Some(385.),
        face_x: Some(274),
        feet: Some(431.),
        descent: Some(55. / 3.),
        rush: false,
        manual: false,
        timing: Some(Timing {
            capture_offset_us: 10727,
            interval_us: 21777,
            capture_interval_us: 19802,
            progress: Some(2),
            previous_progress: Some(1),
        }),
    };
    let a = shot::forecast(&x, &model).unwrap();
    assert_eq!(a.paths[0], "core");
    assert!(!a.hit && a.hit_given_delay[0] < a.hit_given_delay[1]);
    model.schema = 16;
    let base = shot::forecast(&x, &model).unwrap();
    assert!(base.hit_probability > 0.9);
    assert_eq!(base.delay_probabilities, a.delay_probabilities);
    model.schema = 17;
    x.lamp = Some([673, 287]);
    x.speed = Some(965.);
    assert!(shot::forecast(&x, &model).unwrap().hit);
    x.face = Some(399.);
    x.feet = Some(443.);
    x.face_x = Some(268);
    assert!(shot::forecast(&x, &model).unwrap().hit);
}

#[test]
fn missing_response_or_short_window_cannot_create_edge_support() {
    let model = ModelSnapshot::builtin().unwrap();
    let p = model.physics;
    let mut path = Intercept::default();
    let mut pose = Pose {
        face: 385.,
        feet: 431.,
        descent: 55. / 3.,
        lag: 1,
    };
    refine(
        &mut path,
        (673, 287),
        872.,
        pose,
        [1., 5.99, 0.],
        p,
        Study::ALL,
    );
    assert!(path.edge.is_none());
    pose.lag = 2;
    refine(
        &mut path,
        (673, 287),
        872.,
        pose,
        [2., 8., 0.],
        p,
        Study::ALL,
    );
    assert!(path.edge.is_none());
}

#[test]
fn distinct_steps_change_pose_and_repeats_do_not() {
    let f = |n| descent::released(0, 385., 431., n, 0.);
    assert_eq!((f(0).face, f(0).feet), (385., 431.));
    assert_eq!((f(1).face, f(1).feet), (399., 443.));
    assert_eq!((f(2).face, f(2).feet), (413., 452.));
    assert!(descent::released(0, 385., 431., 1, 1.).feet > f(1).feet);
}

#[test]
fn fifth_sample_separates_high_pass_from_nearer_catch_with_the_same_pose() {
    let mut m = ModelSnapshot::builtin().unwrap();
    let mut query = ProjectileInput {
        id: "edge".into(),
        kind: ShotKind::Transfer,
        lamp: Some([673, 287]),
        face: Some(370.),
        feet: Some(414.),
        face_x: Some(281),
        speed: Some(983.206),
        descent: Some(19.25),
        rush: false,
        manual: false,
        timing: Some(Timing {
            capture_offset_us: 13093,
            interval_us: 15208,
            capture_interval_us: 23479,
            progress: Some(2),
            previous_progress: Some(0),
        }),
    };
    let miss = shot::forecast(&query, &m).unwrap();
    assert!(!miss.hit);
    m.schema = 17;
    let prior = shot::forecast(&query, &m).unwrap();
    assert!(prior.hit);
    assert_eq!(miss.delay_probabilities, prior.delay_probabilities);
    assert_eq!(miss.hit_given_delay[1..], prior.hit_given_delay[1..]);
    m.schema = 18;
    query.lamp = Some([645, 287]);
    assert!(shot::forecast(&query, &m).unwrap().hit);
    assert!(!early_pass((655, 287), 364., 977., m.physics));
    assert!(!early_pass((651, 287), 366., 935., m.physics));
    assert!(early_pass((673, 287), 370., 983., m.physics));
}

#[test]
fn a_repeat_does_not_create_a_new_release_pose() {
    let f = |steps| descent::early_release(370., 414., steps, 0.);
    assert_eq!((f(0).face, f(0).feet), (370., 414.));
    assert_eq!((f(1).face, f(1).feet), (386., 434.));
    assert_eq!((f(2).face, f(2).feet), (400., 446.));
}
