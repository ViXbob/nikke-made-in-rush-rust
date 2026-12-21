use super::*;
use crate::{
    calibration::corpus::{Id, Input},
    control::Controller,
    vision::{
        Mark,
        kind::{FEET, HEALING, PLAYER},
    },
};

fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        top: y - 4,
        right: x + 5,
        bottom: y + 4,
        quality: 90,
    }
}

fn sample(y: i32) -> (Attempt, Vec<Decision>) {
    let mut a = Attempt {
        id: Id { session: 0, run: 0 },
        inputs: vec![],
        recorded_coins: vec![],
        transfers: vec![],
        edges: vec![],
        armed: vec![true; 6],
        verified: true,
        score: None,
    };
    let mut d = vec![];
    for (i, (hook_x, hook_y, lamp)) in [
        (0, 0, 530),
        (401, y, 515),
        (439, y - 27, 500),
        (434, 288, 485),
        (434, 288, 485),
        (419, 289, 470),
    ]
    .into_iter()
    .enumerate()
    {
        let mut marks = vec![
            mark(PLAYER, 286, 320),
            mark(FEET, 288, 355),
            mark(ANCHOR, lamp, 287),
        ];
        if hook_x > 0 {
            marks.push(mark(HOOK, hook_x, hook_y));
        }
        let scene = Scene::fixture(&marks);
        let t = 1_000_000 + i as u64 * 16_667;
        let mut proposal = Controller::default().step(&scene, t, t, true);
        proposal.frame.motion.speed = Some(900.);
        // Simulate delayed first selection in the historical policy.
        if i < 3 {
            proposal.frame.hook = None;
        }
        proposal.evidence.latch = i == 5;
        d.push(proposal);
        a.inputs.push(Input {
            rush_face: false,
            capture: t,
            observed: t,
            focus: true,
            scene,
        });
    }
    (a, d)
}

#[test]
fn raw_and_associated_labels_are_independent_of_the_legacy_selector() {
    for y in [213, 237, 238, 239] {
        let (run, d) = sample(y);
        let x = stages(&run, &d, 0, 6, 1_001_000);
        assert_eq!(x.raw, Some(1));
        assert_eq!(x.associated, Some(1));
        assert_eq!(x.outbound, Some(1));
        assert_eq!(x.selected, Some(3));
        assert_eq!(x.settling, Some(3));
        assert_eq!(x.confirmation, Some(5));
        let early = stages(&run, &d, 0, 5, 1_001_000);
        assert_eq!(early.confirmation, None);
        // Repeat at 4 cannot validate settlement without 5.
        assert_eq!(early.settling, None);
    }
}

#[test]
fn co_motion_must_belong_to_the_launched_shot() {
    // The two visible contacts have the same lamp-relative offset and a
    // duplicate between them. A different moving lamp or a distant sprite
    // cannot establish settlement. Retain the wider live-36/3 offset.
    for (lamp_x, offset, valid) in [(485, 78, true), (485, 200, false), (620, 51, false)] {
        let (mut run, d) = sample(237);
        for (index, x) in [(3, lamp_x), (4, lamp_x), (5, lamp_x - 15)] {
            run.inputs[index].scene =
                Scene::fixture(&[mark(HOOK, x - offset, 288), mark(ANCHOR, x, 287)]);
        }
        let stages = stages(&run, &d, 0, 6, 1_001_000);
        assert_eq!(stages.associated, Some(1));
        assert_eq!(stages.settling, valid.then_some(3));
        // Controller confirmation is logged separately from this label.
        assert_eq!(stages.confirmation, Some(5));
    }

    let (mut run, d) = sample(237);
    run.inputs[0].scene = Scene::fixture(&[mark(ANCHOR, 530, 287), mark(HOOK, 400, 288)]);
    let s = stages(&run, &d, 0, 6, 1_001_000);
    assert_eq!(s.raw, Some(1));
    assert_eq!(s.associated, None);
    assert_eq!(s.settling, None);
}

#[test]
fn dispatch_delay_changes_response_statistics_but_not_observed_policy_age() {
    let (run, d) = sample(237);
    let mut s = Samples::default();
    s.lamps.push(1.);
    s.grapples.push((38., 41.));
    for (index, delay) in [1_000, 4_000].into_iter().enumerate() {
        let at = run.inputs[0].observed + delay;
        let labels = stages(&run, &d, 0, 6, at);
        s.shot(&run, 0, at, index + 1, labels, false);
        s.offsets[index].push(20.);
        s.velocities[index][2].push(1_000.);
        let t = &s.timing[index];
        assert_eq!(t.associated, vec![(16_667 - delay) as f64]);
        assert_eq!(t.settling, vec![(50_001 - delay) as f64]);
        assert_eq!(t.confirmed, vec![(83_335 - delay) as f64]);
    }
    let fit = s.fit(38., 1.).unwrap();
    assert_eq!(fit.first_us, [16_667.; 2]);
    assert_eq!(fit.progress_us, [16_667.; 2]);
    assert_eq!(fit.settling_us, [50_001.; 2]);
    assert_eq!(fit.confirmation_us, [83_335.; 2]);
    let report = s.report(fit);
    assert_eq!(report["transfer"]["associated_us"]["p99"], 12_667.);
    let ages = &report["transfer"]["decision_clock_us"];
    assert_eq!(ages["first_associated"]["p99"], 16_667.);
    assert_eq!(ages["settling"]["p99"], 50_001.);
}

#[test]
fn wrong_lamps_clutter_and_predictions_dont_supply_a_response() {
    for marks in [
        vec![mark(ANCHOR, 675, 287), mark(HOOK, 401, 237)],
        vec![mark(ANCHOR, 371, 287), mark(HOOK, 401, 237)],
        vec![mark(ANCHOR, 515, 287), mark(HOOK, 201, 237)],
        vec![mark(ANCHOR, 515, 287), mark(HOOK, 401, 520)],
        vec![
            mark(ANCHOR, 515, 287),
            mark(HOOK, 401, 237),
            mark(HOOK, 403, 239),
        ],
        vec![
            mark(ANCHOR, 515, 287),
            mark(HOOK, 401, 237),
            mark(ANCHOR, 520, 287),
        ],
        vec![
            mark(ANCHOR, 515, 287),
            Mark {
                quality: 0,
                ..mark(HOOK, 401, 237)
            },
        ],
    ] {
        let (mut run, d) = sample(237);
        run.inputs[1].scene = Scene::fixture(&marks);
        let x = stages(&run, &d, 0, 2, 1_001_000);
        assert_eq!(x.raw, Some(1));
        assert_eq!(x.outbound, None, "{marks:?}");
    }
    let (mut run, d) = sample(222);
    run.inputs[1].scene = Scene::fixture(&[mark(HOOK, 401, 222)]);
    assert_eq!(stages(&run, &d, 0, 2, 1_001_000).outbound, None);
    assert_eq!(stages(&run, &d, 0, 3, 1_001_000).outbound, Some(1));
    run.inputs[2].focus = false;
    assert_eq!(stages(&run, &d, 0, 3, 1_001_000).outbound, None);
}

#[test]
fn width_uses_only_interior_training_masks() {
    let w = widths(29).unwrap();
    assert_eq!(w.len(), 28);
    assert_eq!(median(&w), 28.);
    assert!(w.iter().all(|&x| (27.0..=28.0).contains(&x)));
    assert_eq!(widths(30).unwrap().len(), 32);
    assert!(widths(22).is_err());
    assert_eq!(FIRST.lines().skip(1).count(), 17);
}

#[test]
fn healing_groups_preserve_observed_and_censored_counts() {
    let (mut run, mut d) = sample(237);
    let mut samples = Samples::default();
    let at = 1_001_000;
    samples.shot(&run, 0, at, 2, stages(&run, &d, 0, 6, at), false);
    run.inputs[0].scene = Scene::fixture(&[mark(HEALING, 280, 350), mark(ANCHOR, 530, 287)]);
    d[1].rush = true;
    let censored = stages(&run, &d, 0, 2, at);
    assert_eq!(censored.raw, Some(1));
    assert_eq!(censored.associated, None);
    assert!(censored.healing);
    samples.shot(&run, 0, at, 2, censored, false);
    assert_eq!(samples.timing[1].shots, 2);
    assert_eq!(samples.timing[1].raw.len(), 2);
    assert_eq!(samples.visibility[1][0].confirmed.len(), 1);
    assert_eq!(samples.visibility[1][1].shots, 1);
    assert!(samples.visibility[1][1].confirmed.is_empty());
    assert!(samples.fit(38., 1.).is_err());
}

#[test]
fn duplicate_images_do_not_refresh_marker_clocks() {
    let (mut run, mut d) = sample(237);
    for (i, y) in [402, 402, 380, 380, 396, 400].into_iter().enumerate() {
        d[i].frame.healing_y = Some(y);
        run.inputs[i].scene = Scene::fixture(&[mark(HEALING, 286, y - 22)]);
    }
    d[4].frame.face = None;
    d[4].frame.feet = None;
    let mut samples = Samples::default();
    samples.observe(&run, &d);
    assert_eq!(samples.velocities[0][2], vec![22e6 / 33334.]);
    assert_eq!(samples.velocities[1][0], vec![16e6 / 33334.]);
    assert_eq!(samples.velocities[1][2], vec![4e6 / 16667.]);
    assert_eq!(samples.offsets[0].len(), 1);
    assert_eq!(samples.offsets[1].len(), 1);
}
