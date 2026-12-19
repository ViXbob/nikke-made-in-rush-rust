use super::*;
use crate::physics::Frame;

fn measured(t: f64, y: i32) -> Frame {
    let mut f = Frame {
        t,
        active: true,
        face: Some((285, y - 35)),
        feet: Some((290, y)),
        healing_y: Some(y + 5),
        ..Frame::default()
    };
    f.motion.step = Some(12);
    f.motion.speed = Some(720.);
    f
}

#[test]
fn projections_use_the_original_time_and_cannot_refresh_themselves() {
    let mut h = History::default();
    h.observe(&mut measured(0., 380), false);
    h.observe(&mut measured(0.020, 360), true);
    let mut duplicate = measured(0.032, 360);
    duplicate.motion.step = Some(0);
    h.observe(&mut duplicate, false);
    let mut missing = Frame {
        t: 0.050,
        ..Default::default()
    };
    let p = h.observe(&mut missing, false);
    assert_eq!((p.feet, p.healing), (Some(330), Some(335)));
    assert!(p.recently_shielded);
    assert!(missing.feet.is_none() && !missing.grounded());
    missing.t = 0.095;
    let p = h.observe(&mut missing, false);
    assert!(p.feet.is_none() && p.healing.is_none() && !p.recently_shielded);
}

#[test]
fn a_single_impossible_pose_cannot_supply_a_landing() {
    let mut h = History::default();
    h.observe(&mut measured(0., 350), false);
    h.observe(&mut measured(0.016, 360), false);
    let mut bad = measured(0.033, 585);
    bad.support = Some((209, 750));
    h.observe(&mut bad, false);
    assert!(!bad.grounded());
    assert!(bad.face.is_none() && bad.feet.is_none() && bad.healing_y.is_none());
    let mut good = measured(0.050, 385);
    let p = h.observe(&mut good, false);
    assert_eq!(p.feet, Some(381));
    assert_eq!(good.feet, Some((290, 385)));
}

fn road(hazard: Option<(i32, i32)>) -> Scene {
    let mut marks = vec![Mark {
        kind: FLOOR,
        left: 209,
        right: 751,
        ..Mark::default()
    }];
    if let Some((kind, x)) = hazard {
        marks.push(Mark {
            kind,
            left: x,
            right: x + if kind == LASER { 100 } else { 45 },
            top: 510,
            quality: 98,
            ..Mark::default()
        });
    }
    Scene::fixture(&marks)
}

#[test]
fn two_matching_hazards_can_bridge_two_misses_in_the_planning_copy_only() {
    for kind in [OBSTACLE, LASER] {
        let mut h = History::default();
        let empty = road(None);
        for i in 0..=4 {
            let scene = road((i < 2).then_some((kind, 600 - 12 * i)));
            let predicted = h.hazards(&scene, measured(f64::from(i) / 60., 590));
            if (2..=3).contains(&i) {
                let m = predicted.unwrap().find(kind).unwrap();
                assert_eq!((m.left, m.quality), (600 - 12 * i, 0));
                assert_eq!(scene, empty);
            } else {
                assert!(predicted.is_none());
            }
        }
    }
}

#[test]
fn isolated_or_contradicted_hazards_and_pickups_do_not_persist() {
    for (kind, second, next, t) in [
        (OBSTACLE, None, road(None), 0.032),
        (OBSTACLE, Some(570), road(None), 0.032),
        (OBSTACLE, Some(588), road(None), 0.080),
        (OBSTACLE, Some(588), road(Some((LASER, 552))), 0.032),
        (OBSTACLE, Some(588), Scene::fixture(&[]), 0.032),
        (GOLD, Some(588), road(None), 0.032),
        (ANCHOR, Some(588), road(None), 0.032),
    ] {
        let mut h = History::default();
        h.hazards(&road(Some((kind, 600))), measured(0., 590));
        h.hazards(&road(second.map(|x| (kind, x))), measured(0.016, 590));
        assert!(h.hazards(&next, measured(t, 590)).is_none());
    }
}
