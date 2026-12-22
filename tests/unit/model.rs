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
            0 => bad.schema = PHASE6 + 1,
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
fn shot_probabilities_are_versioned_and_required() {
    let mut m = ModelSnapshot::builtin().unwrap();
    let mut fit = m.shots.take().unwrap();
    assert!(m.validate().is_err());
    m.schema = 10;
    let saved = serde_json::to_vec(&m).unwrap();
    assert_eq!(ModelSnapshot::parse(&saved).unwrap(), m);
    m.shots = Some(fit.clone());
    assert!(m.validate().is_err());
    m.schema = 11;
    assert!(m.validate().is_err());
    fit.gap = None;
    m.shots = Some(fit.clone());
    m.validate().unwrap();
    let saved = serde_json::to_vec(&m).unwrap();
    assert_eq!(ModelSnapshot::parse(&saved).unwrap(), m);
    m.schema = 12;
    assert!(m.validate().is_err());
    m.schema = 11;
    fit.first[0] = f64::NAN;
    m.shots = Some(fit);
    assert!(m.validate().is_err());
}

#[test]
fn transfer_response_distribution_is_required_from_schema_nine() {
    let mut m = ModelSnapshot::builtin().unwrap();
    m.physics.launch = None;
    m.shots = None;
    m.schema = 9;
    for ticks in [
        None,
        Some([0.; 3]),
        Some([1., -0.25, 0.25]),
        Some([0., f64::NAN, 1.]),
    ] {
        m.physics.transfer_ticks = ticks;
        assert!(m.validate().is_err());
    }
    m.physics.transfer_ticks = Some([0.5, 0.5, 0.]);
    m.validate().unwrap();
    m.schema = 8;
    assert!(m.validate().is_err());
    m.physics.transfer_ticks = None;
    let old = serde_json::to_string(&m).unwrap();
    assert!(!old.contains("transfer_ticks"));
    assert_eq!(ModelSnapshot::parse(old.as_bytes()).unwrap(), m);
}

#[test]
fn launch_geometry_is_versioned_and_rejects_invalid_support() {
    let mut model = ModelSnapshot::builtin().unwrap();
    model.schema = 10;
    model.shots = None;
    let fit = model.physics.launch.take().unwrap();
    assert!(model.validate().is_err());
    for i in 0..7 {
        let mut bad = fit;
        match i {
            0 => bad.samples = 0,
            1 => bad.through = 0,
            2 => bad.height.reverse(),
            3 => bad.descent[0] = f64::NAN,
            4 => bad.offset_coeff[0] = f64::INFINITY,
            5 => bad.error[1] = -1.,
            _ => bad.cuts[0] = bad.cuts[1],
        }
        model.physics.launch = Some(bad);
        assert!(model.validate().is_err());
    }
    model.schema = 9;
    model.physics.launch = Some(fit);
    assert!(model.validate().is_err());
    model.physics.launch = None;
    let v9 = serde_json::to_vec(&model).unwrap();
    assert_eq!(ModelSnapshot::parse(&v9).unwrap(), model);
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
fn only_reviewed_detector_revisions_are_compatible_with_older_profiles() {
    let mut m = ModelSnapshot::builtin().unwrap();
    assert_eq!(m.schema, VERSION);
    assert_eq!(m.detector, UNIFIED_DETECTOR);
    m.detector = REVISED_COUNTERS;
    assert!(m.validate().is_err());
    m.schema = 5;
    m.physics.recovery = None;
    let transfer_ticks = m.physics.transfer_ticks.take();
    let launch = m.physics.launch.take();
    let shots = m.shots.take();
    assert!(m.validate().is_ok());
    m.schema = 6;
    m.detector = UNIFIED_DETECTOR;
    assert!(m.validate().is_ok());
    m.schema = VERSION;
    m.physics.recovery = ModelSnapshot::builtin().unwrap().physics.recovery;
    m.physics.transfer_ticks = transfer_ticks;
    m.physics.launch = launch;
    m.shots = shots;
    assert!(m.validate().is_ok());
    m.detector = ORIGINAL_COUNTERS;
    assert!(m.validate().is_err(), "new model with the old detector");
    m.physics.recovery = None;
    m.physics.transfer_ticks = None;
    m.physics.launch = None;
    m.shots = None;
    m.schema = 4;
    assert!(m.validate().is_err(), "schema 4 used the revised reader");
    m.schema = 3;
    assert!(m.validate().is_ok());
    m.detector ^= 1;
    assert!(m.validate().is_err(), "unrelated detector change");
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
        tape.push(&Scene::fixture(&[]), t, t, true, false);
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
fn independent_recovery_and_negative_cases_run_under_the_builtin_model() {
    let m = Arc::new(ModelSnapshot::builtin().unwrap());
    assert_eq!(
        validation::guards::check(&m, &m, &mut || false).unwrap(),
        None
    );
    assert!(validation::guards::check(&m, &m, &mut || true).is_err());
    // A common failure is invisible to an equality check on its own.
    let mut bad = m.as_ref().clone();
    bad.repeat_us.fill(1);
    bad.validate().unwrap();
    let bad = Arc::new(bad);
    assert_eq!(
        validation::guards::check(&bad, &bad, &mut || false)
            .unwrap()
            .as_deref(),
        Some("SettledRepeat")
    );
}

// Controlled overlap events under a constant marker offset. One episode
// spans sixteen repeated marker observations, independent of world motion.
fn marker_recording(
    model: Arc<ModelSnapshot>,
    attempt: u32,
    offset: i32,
    episodes: usize,
) -> (batch::AttemptReport, validation::Tape) {
    let mut player = Player::new(Policy::predictive(true), Some((model, Mode::Batch)));
    let mut audit = Audit::default();
    let mark = |kind, x, y| Mark {
        kind,
        left: x - 4,
        right: x + 4,
        top: y - 2,
        bottom: y + 2,
        quality: 95,
    };
    for i in 0..1500usize {
        let mut objects = vec![
            mark(PLAYER, 287, 540),
            mark(FEET, 287, 590),
            Mark {
                left: 209,
                right: 751,
                ..mark(FLOOR, 480, 591)
            },
            mark(GOLD, 720 - (i % 40) as i32 * 10, 580),
        ];
        if i / 250 < episodes && (80..96).contains(&(i % 250)) {
            objects.push(mark(HEALING, 287, 590 - offset - 22));
        }
        let scene = Scene::fixture(&objects);
        let t = (i + 1) as u64 * 16_667;
        let (d, _) = player.step(&scene, t, t, true);
        audit.push(i, t, t, &d).unwrap();
        audit.tape.push(&scene, t, t, true, false);
    }
    let report = batch::AttemptReport {
        attempt,
        score: Some(1),
        complete: true,
        key_up: true,
        stop: "stationary".into(),
        frames_blake3: audit.digest(),
        summary: audit.summary,
    };
    (report, audit.tape)
}

#[test]
fn visibility_challenge_requires_disjoint_attempts_and_rolls_back_on_drift() {
    let m = Arc::new(ModelSnapshot::builtin().unwrap());
    let mut learner = BatchLearner::with_family(m.clone(), batch::Family::Visibility);
    let target = m.physics.cross_offset as i32 + 10;
    for (i, (episodes, offset, outcome)) in [
        (4, target, "uncertain"),
        (1, target, "uncertain"),
        (4, target, "accepted"),
        (3, target, "uncertain"),
        (4, target - 20, "rollback"),
    ]
    .into_iter()
    .enumerate()
    {
        let pin = learner.snapshot();
        let (report, tape) = marker_recording(pin.clone(), i as u32 + 1, offset, episodes);
        let prior = tape.score(&m, &mut || false).unwrap();
        let active = tape.score(&pin, &mut || false).unwrap();
        assert_eq!(active.loss().episodes, episodes);
        if i == 3 {
            assert!(active.loss().marker_mae < prior.loss().marker_mae);
            assert_eq!(active.digest, prior.digest);
        }
        let log = learner
            .record(report, Mode::Batch, true, tape, || false)
            .unwrap();
        assert_eq!(log.change.disposition, outcome, "attempt {} {log:?}", i + 1);
        if i == 2 {
            assert!(learner.snapshot().physics.cross_offset > m.physics.cross_offset);
            assert_eq!(
                learner.snapshot().physics.scroll_error,
                m.physics.scroll_error
            );
            assert_eq!(learner.snapshot().cadence, m.cadence);
        }
    }
    assert_eq!(learner.snapshot(), m);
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

#[test]
fn phase_six_is_explicit_and_a_saved_snapshot_replays_the_same_policy() {
    let old = Options {
        phase56: Some(Mode::Online),
        ..Default::default()
    }
    .load()
    .unwrap()
    .unwrap();
    let candidate = Options {
        phase6: Some(Mode::Online),
        ..Default::default()
    }
    .load()
    .unwrap()
    .unwrap();
    assert_eq!(old.schema, 18);
    assert_eq!(candidate.schema, PHASE6);
    assert_eq!(candidate.rush_entry, Some(crate::control::rush::Study::ALL));
    let mut physics = candidate.physics;
    assert_eq!(
        physics.collection.take(),
        Some(crate::physics::collection::Study::CURRENT)
    );
    assert_eq!(physics, old.physics);
    let mut legacy = (*old).clone();
    legacy.schema = COLLECTION;
    let legacy_id = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), legacy_id);
    legacy.schema = PHASE6;
    assert!(legacy.validate().is_err());
    legacy.physics.collection = Some(crate::physics::collection::Study::ALL);
    assert!(legacy.validate().is_err());
    legacy.schema = MARGINAL;
    let old_id = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), old_id);
    assert!(ModelSnapshot::parse(&serde_json::to_vec(&legacy).unwrap()).is_ok());
    legacy.physics.collection = candidate.physics.collection;
    assert!(legacy.validate().is_err());
    legacy.schema = TIMED_COLLECTION;
    legacy.physics.collection = Some(crate::physics::collection::Study::TIMED);
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    assert!(legacy.rush_entry.is_none());
    legacy.rush_entry = candidate.rush_entry;
    assert!(legacy.validate().is_err());
    legacy.schema = RUSH_ENTRY;
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    legacy.physics.collection = candidate.physics.collection;
    assert!(legacy.validate().is_err());
    legacy.schema = CONDITIONAL;
    assert!(legacy.validate().is_err());
    legacy.physics.collection = Some(crate::physics::collection::Study::FIXED_HEIGHT);
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    assert_ne!(legacy.id(), candidate.id());
    legacy.schema = STOPPING;
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    legacy.schema = FREE_HEIGHT;
    assert!(legacy.validate().is_err());
    legacy.physics.collection = Some(crate::physics::collection::Study::HEIGHT);
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    legacy.schema = COAST_FORECAST;
    assert!(legacy.validate().is_err());
    legacy.physics.collection = candidate.physics.collection;
    let previous = legacy.id();
    legacy.enable_collection().unwrap();
    assert_eq!(legacy.id(), previous);
    assert_eq!(candidate.handoff, Some(Handoff::ALL));
    legacy.schema = HANDOFF;
    assert!(legacy.validate().is_err());
    assert_ne!(candidate.id(), old.id());
    let saved = serde_json::to_vec(&candidate.as_ref()).unwrap();
    assert_eq!(ModelSnapshot::parse(&saved).unwrap().id(), candidate.id());
    let mut wrong = (*old).clone();
    wrong.schema = 17;
    assert!(wrong.enable_collection().is_err());
}
