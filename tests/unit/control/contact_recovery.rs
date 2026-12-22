use super::*;
use crate::control::{Controller, Policy, learning::Online};
use crate::model::{Mode, ModelSnapshot};
use crate::vision::Mark;

fn observe_point(time: f64, lamp: i32, x: i32, visible: bool) -> (Decision, Scene) {
    let point = |kind, cx, cy| Mark {
        kind,
        left: cx - 6,
        right: cx + 6,
        top: cy - 6,
        bottom: cy + 6,
        quality: 100,
    };
    let scene = Scene::fixture(&[point(ANCHOR, lamp, 287), point(HOOK, x, 289)]);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    let mut model = ModelSnapshot::builtin().unwrap();
    model.enable_collection().unwrap();
    d.frame.t = time;
    d.frame.anchor = Some(lamp);
    d.frame.hook = Some((x, 289));
    d.frame.face = Some((287, 478));
    d.frame.feet = visible.then_some((287, 510));
    d.evidence.latch = false;
    d.evidence.target = Some(1);
    d.evidence.progress = Some(1);
    d.evidence.ambiguous = false;
    d.evidence.projectile = false;
    let mut m = Online::new(model.into(), Mode::Frozen).observe(d.frame, &d.evidence, false);
    m.speed = 980.;
    d.evidence.learned = Some(m);
    (d, scene)
}

fn displaced() -> Progress {
    let (mut d, _) = observe_point(0., 590, 287, true);
    d.frame.hook = None;
    d.anchor = Some(590);
    let mut state = Progress::launch(&d, Action::Transfer).unwrap();
    let (d, _) = observe_point(0.079, 508, 515, true);
    state.stage = Stage::Settling;
    state.last = Some(d.frame);
    let (d, s) = observe_point(0.103, 492, 538, true);
    assert_eq!(state.observe(&s, &d, false), ("contact-drift", None));
    assert_eq!(state.last.unwrap().anchor, Some(508));
    state
}

#[test]
fn displaced_contact_can_bridge_one_missing_pose_but_cannot_latch() {
    let mut state = displaced();
    let (d, s) = observe_point(0.113, 475, 522, false);
    assert_eq!(
        state.observe(&s, &d, false),
        ("contact-reacquired", Some(Pending::Hold("settling-hook")))
    );
    assert_eq!(state.launch.t, 0.);
    assert_eq!(state.limit, 0.260);
    let (mut next, s) = observe_point(0.129, 459, 506, false);
    next.evidence.latch = true;
    assert_eq!(state.observe(&s, &next, false).1, Some(Pending::Caught));
}

#[test]
fn isolated_drift_stale_or_ambiguous_evidence_cannot_bridge() {
    for case in 0..6 {
        let mut state = displaced();
        let (mut d, s) = observe_point(0.113, 475, if case == 0 { 513 } else { 522 }, false);
        match case {
            0 => {}
            1 => d.evidence.ambiguous = true,
            2 => d.evidence.learned.as_mut().unwrap().handoff.contact = false,
            3 => d.evidence.target = Some(2),
            4 => d.frame.t = 0.261,
            _ => state.candidate = None,
        }
        assert!(state.observe(&s, &d, false).1.is_none(), "{case}");
    }
}
