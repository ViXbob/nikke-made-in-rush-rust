use super::*;
use crate::control::{Controller, Policy, learning::Player};
use crate::vision::{Mark, Scene, kind::*};
use batch::{Audit, BatchLearner, Event, Summary};

fn samples(tick: u8) -> Summary {
    let mut s = Summary::default();
    for f in 0..1200 {
        let t = f as u64 * 16_667 + 1;
        s.add(
            f,
            t,
            t,
            Some(Event {
                row: 1,
                step: tick,
                dt_us: 16667,
            }),
        )
        .unwrap();
    }
    s
}

fn model() -> Arc<ModelSnapshot> {
    let mut m = ModelSnapshot::builtin().unwrap();
    m.cadence[1] = [0.25; 4];
    m.carry_fraction = 0.5;
    m.guards[1] = [0, 1200, 0, 0];
    Arc::new(m)
}

#[test]
fn snapshots_are_typed_bounded_and_round_trip() {
    let base = model();
    let v = serde_json::to_vec(&base.as_ref()).unwrap();
    assert_eq!(ModelSnapshot::parse(&v).unwrap().id(), base.id());
    for case in 0..9 {
        let mut bad = (*base).clone();
        match case {
            0 => bad.schema += 1,
            1 => bad.detector ^= 1,
            2 => bad.size = [741, 960],
            3 => bad.cadence[2][0] = f64::NAN,
            4 => bad.repeat_us[0] = u32::MAX,
            5 => bad.physics.fall_ticks[0] = -1.,
            6 => bad.physics.hook_drift = f64::INFINITY,
            7 => bad.support.fast_covered = bad.support.fast_validation + 1,
            _ => bad.physics.first_ticks = [0.; 3],
        }
        assert!(bad.validate().is_err(), "{case}");
    }
    assert!(ModelSnapshot::parse(b"{}").is_err());
    let mut extra = serde_json::to_value(base.as_ref()).unwrap();
    extra["command"] = "run".into();
    assert!(ModelSnapshot::parse(&serde_json::to_vec(&extra).unwrap()).is_err());
}

#[test]
fn measured_motion_has_distinct_contact_classes_and_bounded_sensor_support() {
    let mut m = ModelSnapshot::builtin().unwrap();
    let v = m.physics.measured.as_mut().unwrap();
    let moving = measured::relative_motion((566, 288, 484), (550, 289, 466));
    let flying = measured::relative_motion((453, 244, 537), (491, 218, 522));
    assert!(v.contact(moving) > 0.5 && v.contact(flying) < 0.5);
    for obstacle in [true, false] {
        assert!((0.0..1.).contains(&v.reliability(obstacle)));
    }
    v.contacts.swap(0, 1);
    assert!(m.validate().is_err());
}

#[test]
fn guards_reject_unsafe_replay_and_unsupported_parameter_changes() {
    use validation::{ChangeStats, Comparison, Tape};
    let certain = ChangeStats {
        samples: 10,
        delta: -0.2,
        half_width: 0.01,
    };
    let sparse = ChangeStats {
        samples: 1,
        ..certain
    };
    assert!(!sparse.better());
    let mut candidate = Comparison {
        timing: certain,
        visibility: sparse,
        ..Default::default()
    };
    assert!(candidate.better());
    candidate.motion = ChangeStats {
        delta: 0.1,
        ..certain
    };
    assert!(candidate.worse() && !candidate.better());
    let mut tape = Tape::default();
    let m = model();
    for i in 0..360 {
        let t = i * 16_667;
        tape.push(&Scene::fixture(&[]), t, t, true);
    }
    let mut blocks = 0;
    assert!(
        tape.score(&m, &mut || {
            blocks += 1;
            blocks == 2
        })
        .is_err()
    );
    let a = tape.score(&m, &mut || false).unwrap();
    let mut b = tape.score(&m, &mut || false).unwrap();
    assert!(a.compare(&b, 0, tape.len()).unchanged);
    b.digest.push('x');
    assert!(!a.compare(&b, 0, tape.len()).unchanged);
}

#[test]
fn batch_updates_are_ordered_isolated_and_rollback_is_exact() {
    let original = model();
    let mut b = BatchLearner::new(original.clone());
    let first = b.snapshot();
    let before = first.id();
    let good = samples(1);
    let proposal = b.finish(1, &good, true, true).unwrap();
    assert_eq!(proposal.disposition, "accepted");
    assert_ne!(before, b.snapshot().id());
    assert_eq!(before, first.id());
    assert_eq!(b.snapshot().physics, original.physics);
    assert_eq!(b.snapshot().repeat_us, original.repeat_us);
    assert!(b.finish(1, &good, true, true).is_err());
    assert!(b.finish(3, &good, true, true).is_err());
    let rollback = b.finish(2, &samples(0), true, true).unwrap();
    assert_eq!(rollback.disposition, "rollback");
    assert_eq!(b.snapshot().id(), before);
    assert_eq!(rollback.evidence.runs, 0);
    let mut independent = BatchLearner::new(original);
    assert_eq!(independent.finish(1, &good, true, true).unwrap(), proposal);
    assert_eq!(
        independent.finish(2, &samples(0), true, true).unwrap(),
        rollback
    );
}

#[test]
fn no_update_after_partial_unverified_rejected_or_last_attempt() {
    let m = model();
    let mut b = BatchLearner::new(m.clone());
    let good = samples(1);
    let invalid = b.finish(1, &good, false, true).unwrap();
    assert_eq!(invalid.disposition, "ineligible");
    let rejection = b.finish(2, &samples(2), true, true).unwrap();
    assert_eq!(rejection.disposition, "guard-rejected");
    assert_eq!(rejection.parent, rejection.next);
    let mut changed = good.clone();
    changed.blocks[0][1][1] = u32::MAX;
    assert_eq!(
        b.finish(3, &changed, true, true).unwrap().disposition,
        "ineligible"
    );
    assert_eq!(
        b.finish(4, &Summary::default(), true, true)
            .unwrap()
            .disposition,
        "insufficient"
    );
    assert_eq!(
        b.finish(5, &good, true, false).unwrap().disposition,
        "terminal"
    );
    assert_eq!(b.snapshot().id(), m.id());
    let mut s = Summary::default();
    s.add(0, 50, 40, None).unwrap();
    assert!(s.add(0, 51, 41, None).is_err());
    assert!(s.add(1, 49, 42, None).is_err());
}

#[test]
fn shadow_has_its_own_state_and_never_selects_the_active_key() {
    let mut p = Player::new(Policy::default(), Some((model(), Mode::Shadow)));
    let mut old = Controller::new(Policy::predictive(true));
    let mut audit = Audit::default();
    for i in 0..24 {
        let t = (i + 1) * 16667;
        let x = 612 - 10 * i as i32;
        let s = Scene::fixture(&[
            Mark {
                kind: PLAYER,
                left: 280,
                right: 294,
                top: 538,
                bottom: 542,
                ..Default::default()
            },
            Mark {
                kind: FEET,
                left: 280,
                right: 294,
                top: 588,
                bottom: 592,
                ..Default::default()
            },
            Mark {
                kind: FLOOR,
                left: 209,
                right: x,
                top: 580,
                bottom: 590,
                ..Default::default()
            },
            Mark {
                kind: GAP,
                left: x,
                right: 750,
                top: 580,
                bottom: 590,
                ..Default::default()
            },
        ]);
        let focus = i != 22;
        let reference = old.step(&s, t, t, focus);
        let (d, shadow) = p.step(&s, t, t, focus);
        let candidate = shadow.unwrap();
        assert_eq!(
            (d.state, d.action, d.reason),
            (reference.state, reference.action, reference.reason)
        );
        assert!(d.evidence.learned.is_none());
        if !focus {
            assert!(!d.action.down() && !candidate.action.down());
        } else {
            assert!(candidate.evidence.learned.is_some());
        }
        audit.push(i as usize, t, t, &candidate).unwrap();
    }
    assert_eq!(audit.summary.frames, 24);
}
