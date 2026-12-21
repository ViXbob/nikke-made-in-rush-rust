use super::*;
use crate::{
    calibration::corpus::{Id, Input},
    control::Controller,
    vision::{Mark, Scene, kind::*},
};

#[test]
fn rush_wipe_jump_taps_and_endings_are_distinct_from_confirmed_pose_losses() {
    let mut run = Attempt {
        id: Id {
            session: 36,
            run: 3,
        },
        inputs: vec![],
        recorded_coins: vec![],
        transfers: vec![],
        edges: vec![],
        armed: vec![],
        verified: true,
        score: Some(538950),
    };
    let mut ds = vec![];
    for (rush, hp, action, latch) in [
        (-1, 93, Action::Jump, false),
        (-1, 93, Action::Release, false),
        (-1, 93, Action::Transfer, false),
        (5, -1, Action::Hold, true),
        (64, -1, Action::Release, false),
        (-1, 7, Action::Grapple, false),
        (-1, 91, Action::Hold, true),
        (-1, 91, Action::Release, false),
        (-1, 0, Action::Transfer, false),
        (-1, 0, Action::Release, false),
    ] {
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
        s.metres = ds.len() as i32;
        let t = ds.len() as u64 * 16_667;
        let mut d = Controller::default().step(&s, t, t, true);
        d.action = action;
        d.reason = "lost-player";
        d.evidence.latch = latch;
        ds.push(d);
        run.inputs.push(Input {
            rush_face: false,
            capture: t,
            observed: t,
            focus: true,
            scene: s,
        });
        run.armed.push(true);
        run.edges.push(None);
    }
    let mut metrics = Metrics::default();
    super::releases(&run, &ds, &mut metrics);
    assert_eq!(metrics.tap_pose_losses, 1);
    assert_eq!(metrics.rush_releases, 1);
    assert_eq!(metrics.confirmed_pose_losses, 1);
    assert_eq!(metrics.ending_releases, 1);
    assert_eq!(metrics.censored_shots, 1);
    assert_eq!(metrics.early_releases, 1);
}
