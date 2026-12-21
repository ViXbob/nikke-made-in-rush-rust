use super::*;
use crate::{
    calibration::corpus::{Id, Input},
    control::Controller,
    vision::{Mark, Scene, kind::*},
};

fn geometry() -> Geometry {
    Geometry {
        launch_dx: 76.,
        hook_dx: 38.,
        hook_error: 1.,
        scroll_error: 2.25,
    }
}

// Each observation supplies a lamp and optionally an outbound slot.
// The callbacks are deliberately irregular, including a repeated pose.
fn sample(data: &[(u64, i32, Option<i32>)]) -> (Attempt, Vec<Decision>) {
    let mut run = Attempt {
        id: Id { session: 0, run: 0 },
        inputs: vec![],
        recorded_coins: vec![],
        transfers: vec![],
        edges: vec![],
        armed: vec![true; data.len()],
        verified: true,
        score: None,
    };
    let mut ds = vec![];
    for &(dt, lamp, slot) in data {
        let mark = |kind, x, y| Mark {
            kind,
            left: x - 5,
            right: x + 5,
            top: y - 4,
            bottom: y + 4,
            quality: 90,
        };
        let mut objects = vec![
            mark(ANCHOR, lamp, 287),
            mark(PLAYER, 280, 368),
            mark(FEET, 296, 411),
        ];
        if let Some(k) = slot {
            objects.push(mark(HOOK, 363 + 38 * k, 306 - 28 * k));
        }
        let scene = Scene::fixture(&objects);
        let observed = 1_000_000 + dt;
        let capture = observed + 10_000;
        let mut d = Controller::default().step(&scene, capture, observed, true);
        d.frame.motion.speed = Some(960.);
        ds.push(d);
        run.inputs.push(Input {
            rush_face: false,
            capture,
            observed,
            focus: true,
            scene,
        });
    }
    (run, ds)
}

fn add(s: &mut Samples, run: &Attempt, ds: &[Decision]) {
    let stages = recovery::stages(run, ds, 0, ds.len(), 1_001_560);
    s.observe(run, ds, 0, ds.len(), stages);
}

#[test]
fn motion_resolves_response_independently_of_clock_bin_and_confirmation() {
    let mut s = Samples::default();
    // Live-41/2: elapsed time rounds to two nominal ticks even though
    // the lamp moved one step by the first visible projectile.
    let (r, d) = sample(&[
        (0, 661, None),
        (26_395, 645, Some(0)),
        (34_877, 628, Some(1)),
    ]);
    add(&mut s, &r, &d);
    // One step before launch, then a hidden first outbound slot.
    let (r, d) = sample(&[
        (0, 661, None),
        (12_000, 645, None),
        (40_000, 613, Some(1)),
        (50_000, 613, Some(1)),
        (60_000, 597, Some(2)),
    ]);
    add(&mut s, &r, &d);
    let report = s.report(&geometry());
    assert_eq!(report.counts, [1, 1, 0]);
    assert_eq!(report.fit().unwrap(), [3. / 7., 3. / 7., 1. / 7.]);
    assert_eq!(report.unconfirmed, 2);
    assert_eq!(report.skipped_origin, 1);
}

#[test]
fn a_measured_third_tick_response_gets_one_vote_per_shot() {
    let (r, mut d) = sample(&[
        (0, 661, None),
        (47_000, 613, Some(0)),
        (62_000, 597, Some(1)),
        (79_000, 581, Some(2)),
        (92_000, 565, Some(3)),
    ]);
    d[4].evidence.latch = true;
    let mut s = Samples::default();
    add(&mut s, &r, &d);
    let report = s.report(&geometry());
    assert_eq!(report.counts, [0, 0, 1]);
    assert_eq!(report.unconfirmed, 0);
    assert_eq!(report.skipped_origin, 0);
}

#[test]
fn interrupted_and_ambiguous_trajectories_supply_no_lag() {
    let mut s = Samples::default();
    for case in 0..7 {
        let (mut run, mut d) = sample(&[
            (0, 661, None),
            (26_395, 645, Some(0)),
            (34_877, 628, Some(1)),
        ]);
        match case {
            0 => run.inputs[2].focus = false,
            1 => run.armed[2] = false,
            2 => d[2].rush = true,
            3 => run.inputs[2].capture = run.inputs[1].capture,
            4 => run.inputs[2].observed += STALE_US,
            5 => run.inputs[2].scene = run.inputs[1].scene.clone(),
            _ => d.truncate(2), // key-up before a second measurement
        }
        add(&mut s, &run, &d);
    }
    for (x, y) in [(645, 613), (637, 621), (597, 581)] {
        let (r, d) = sample(&[(0, 661, None), (35_000, x, Some(0)), (50_000, y, Some(1))]);
        add(&mut s, &r, &d);
    }
    let report = s.report(&geometry());
    assert_eq!(report.missing_pair, 7);
    assert_eq!(report.unresolved, 3);
    assert!(report.fit().is_err());
}
