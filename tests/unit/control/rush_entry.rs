use super::*;
use crate::control::{Action, Controller, Policy};
use crate::vision::Mark;

fn mark(kind: i32, left: i32, right: i32, y: i32) -> Mark {
    Mark {
        kind,
        left,
        right,
        top: y - 8,
        bottom: y + 9,
        quality: 95,
    }
}

fn lane(x: i32, gauge: i32, extra: Option<Mark>) -> Scene {
    let mut marks = vec![mark(FLOOR, 209, 751, 591)];
    for y in [341, 380, 419, 457] {
        for offset in [0, 38, 77] {
            marks.push(mark(GOLD, x + offset - 6, x + offset + 7, y));
        }
    }
    marks.extend(extra);
    let mut s = Scene::fixture(&marks);
    s.rush = gauge;
    s.fragments = 4;
    s.hp = -1;
    s
}

fn sample() -> Decision {
    let mut c = Controller::new(Policy::predictive(true));
    let mut d = c.step(&lane(645, 100, None), 1, 1, true);
    d.rush = true;
    d.frame.t = 1.;
    d.frame.support = Some((209, 751));
    d
}

fn entering(study: Study) -> Entry {
    let mut entry = Entry::default();
    assert!(
        entry
            .observe(&lane(645, 5, None), &sample(), study)
            .is_none()
    );
    entry.interrupt("lost-terrain");
    entry
}

#[test]
fn moving_lane_survives_pose_loss_but_never_fires_on_a_repeat_or_a_hazard() {
    let study = Study {
        lane: true,
        ..Study::default()
    };
    let mut e = entering(study);
    let mut d = sample();
    for _ in 0..4 {
        assert!(e.observe(&lane(645, 100, None), &d, study).is_none());
    }
    for obstacle in [GAP, LASER, OBSTACLE, HOOK] {
        let mut other = e.clone();
        if obstacle == HOOK {
            d.frame.hook = Some((451, 288));
        }
        assert!(
            other
                .observe(
                    &lane(629, 100, Some(mark(obstacle, 331, 363, 425))),
                    &d,
                    study
                )
                .is_none()
        );
        d.frame.hook = None;
    }
    d.frame.face = Some((290, 418));
    assert!(
        e.clone()
            .observe(&lane(629, 100, None), &d, study)
            .is_none()
    );
    d.frame.face = None;
    assert_eq!(
        e.observe(&lane(629, 100, None), &d, study),
        Some("rush-entry-lane")
    );
}

#[test]
fn face_vote_cannot_create_an_entry_by_itself_or_override_a_near_lamp() {
    let study = Study {
        face: true,
        ..Study::default()
    };
    let mut e = entering(study);
    let mut d = sample();
    d.rush_face = true;
    for x in [645, 629] {
        assert!(e.observe(&lane(x, 100, None), &d, study).is_none());
    }
    d.anchor = Some(515);
    assert!(
        e.clone()
            .observe(&lane(613, 100, None), &d, study)
            .is_none()
    );
    d.anchor = None;
    assert!(
        e.clone()
            .observe(&lane(629, 100, None), &d, study)
            .is_none()
    );
    assert_eq!(
        e.observe(&lane(613, 100, None), &d, study),
        Some("rush-entry-face")
    );
    assert!(d.frame.face.is_none());
}

#[test]
fn no_blind_resume_no_late_entry_and_no_rearm_from_one_airborne_pose() {
    let mut d = sample();
    let mut e = Entry::default();
    for x in [645, 629, 613, 597] {
        assert!(e.observe(&lane(x, 100, None), &d, Study::ALL).is_none());
    }
    let mut e = entering(Study::ALL);
    for x in [645, 629] {
        assert!(e.observe(&lane(x, 100, None), &d, Study::ALL).is_none());
    }
    let mut stale = e.clone();
    stale.interrupt("stale");
    assert!(
        stale
            .observe(&lane(613, 100, None), &d, Study::ALL)
            .is_none()
    );
    assert!(
        e.clone()
            .observe(&lane(613, 94, None), &d, Study::ALL)
            .is_none()
    );
    let mut flight = Flight::default();
    assert!(e.ready(&flight, &d));
    flight.held = Some((Action::Collect, 0.99));
    assert!(!e.ready(&flight, &d));
    flight.held = None;
    flight.released = Some(0.95);
    assert!(!e.ready(&flight, &d));
    flight.released = None;
    e.dispatched();
    assert!(!e.ready(&flight, &d));
    d.frame.face = Some((286, 430));
    d.frame.feet = Some((286, 470));
    d.frame.motion.step = Some(1);
    assert!(e.observe(&lane(580, 95, None), &d, Study::ALL).is_none());
    assert!(!e.ready(&flight, &d));
    d.frame.motion.step = Some(0);
    e.observe(&lane(580, 95, None), &d, Study::ALL);
    assert!(!e.ready(&flight, &d));
    d.frame.motion.step = Some(1);
    e.observe(&lane(565, 94, None), &d, Study::ALL);
    assert!(e.ready(&flight, &d));
}

#[test]
fn recent_runner_gives_the_original_gate_three_observations() {
    let mut e = entering(Study::ALL);
    let mut d = sample();
    d.frame.face = Some((296, 540));
    d.frame.motion.speed = Some(930.);
    d.frame.motion.step = Some(1);
    for x in [645, 629, 613] {
        assert!(e.observe(&lane(x, 100, None), &d, Study::ALL).is_none());
    }
    assert_eq!(
        e.observe(&lane(597, 100, None), &d, Study::ALL),
        Some("rush-entry-runner")
    );
}
