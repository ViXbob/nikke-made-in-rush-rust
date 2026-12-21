use super::*;
use crate::{
    calibration::corpus::{Id, Input},
    control::Controller,
    vision::{Mark, Scene, kind::*},
};

fn frames(rush_hp: &[(i32, i32)], verified: bool) -> (Attempt, Vec<Decision>) {
    let n = rush_hp.len();
    let mut run = Attempt {
        id: Id {
            session: 36,
            run: 1,
        },
        inputs: vec![],
        recorded_coins: vec![],
        transfers: vec![],
        edges: vec![None; n],
        armed: vec![true; n],
        verified,
        score: verified.then_some(1),
    };
    let mut c = Controller::default();
    let mut ds = Vec::new();
    for (i, (rush, hp)) in rush_hp.iter().copied().enumerate() {
        let mut s = Scene::fixture(&[Mark {
            kind: FLOOR,
            left: 209,
            right: 750,
            top: 582,
            bottom: 600,
            quality: 100,
        }]);
        s.hp = hp;
        s.rush = rush;
        s.metres = i as i32;
        let t = i as u64 * 16_667;
        ds.push(c.step(&s, t, t, true));
        run.inputs.push(Input {
            rush_face: false,
            capture: t,
            observed: t,
            focus: true,
            scene: s,
        });
    }
    (run, ds)
}

#[test]
fn terminal_release_needs_a_verified_card_and_no_restored_pose() {
    let (mut run, mut ds) = frames(&[(-1, 1), (-1, 0), (-1, 0), (-1, 0)], false);
    assert!(!labels(&run, &ds).iter().any(|l| l.ending));
    run.verified = true;
    ds[2].frame.face = Some((290, 460));
    ds[2].frame.feet = Some((290, 506));
    assert_eq!(
        labels(&run, &ds)
            .iter()
            .map(|l| l.ending)
            .collect::<Vec<_>>(),
        [false, false, false, true]
    );
    ds[2].frame.face = None;
    run.inputs[2].focus = false;
    assert!(!labels(&run, &ds)[1].ending);
}

#[test]
fn transition_labels_exclude_gauge_wipe_and_require_active_observations() {
    let (mut run, ds) = frames(
        &[
            (5, -1),
            (13, -1),
            (64, -1),
            (0, -1),
            (-1, -1),
            (-1, 7),
            (-1, 30),
            (-1, 54),
            (-1, 57),
            (-1, 57),
            (-1, 47),
        ],
        false,
    );
    let result = labels(&run, &ds);
    assert!(result[..3].iter().all(|l| l.rush_entry));
    assert!(result[..9].iter().all(|l| l.hp.is_none()));
    assert_eq!(result[9].hp, Some(57));
    assert_eq!(result[10].hp, Some(47));
    run.inputs[9].focus = false;
    run.inputs[10].capture += STALE_US + 1;
    assert!(labels(&run, &ds)[9..].iter().all(|l| !l.active));
}
