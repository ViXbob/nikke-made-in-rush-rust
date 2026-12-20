use super::*;
use crate::{
    control::{
        Controller, Policy,
        learning::{Online, Player},
    },
    model::{Mode, ModelSnapshot},
    vision::Mark,
};
use std::sync::Arc;

fn mark(kind: i32, left: i32, right: i32, y: i32) -> Mark {
    Mark {
        kind,
        left,
        right,
        top: y - 5,
        bottom: y + 6,
        quality: 98,
    }
}
fn road(lip: i32, lamp: Option<i32>) -> Scene {
    let mut marks = vec![mark(FLOOR, 209, lip - 2, 591), mark(GAP, lip, 750, 591)];
    if let Some(x) = lamp {
        marks.push(mark(ANCHOR, x - 5, x + 6, 287));
    }
    Scene::fixture(&marks)
}
fn ground() -> (RunUp, Decision) {
    let scene = road(463, None);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 1_000_000, 1_000_000, true);
    let mut online = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Online);
    d.frame.motion.speed = Some(730.);
    d.frame.motion.step = Some(12);
    d.frame.face = Some((295, 538));
    d.frame.feet = Some((296, 588));
    d.state = State::Running;
    d.evidence.blink = true;
    d.evidence.modes = [1., 0., 0., 0.];
    d.evidence.progress = Some(1);
    d.evidence.learned = Some(online.observe(d.frame, &d.evidence, false));
    assert!(d.frame.grounded());
    let mut approach = RunUp::default();
    approach.observe(&scene, d);
    (approach, d)
}
fn sample(mut d: Decision, t: u32, lip: i32, lamp: Option<i32>, step: i32) -> Decision {
    d.frame.t = 1. + f64::from(t) * 1e-6;
    d.frame.face = None;
    d.frame.feet = None;
    d.frame.support = Some((209, lip - 2));
    d.frame.anchor = lamp;
    d.frame.motion.step = Some(step);
    d.evidence.progress = Some((step / 12) as u8);
    d.evidence.target = lamp.map(|_| 309);
    d.evidence.target_samples = if lamp.is_some() { 2 } else { 0 };
    d.evidence.learned.as_mut().unwrap().same_lamp = lamp.is_some();
    d.anchor = lamp;
    d
}

// Live-40/1, observation 4180 was grounded before a confirmed damage
// blink. There was no lamp or usable beam plan until 4189.
fn before_shot(skip: bool) -> (RunUp, Flight, Decision) {
    let (mut approach, base) = ground();
    let mut flight = Flight::default();
    let mut prev = 463;
    for (t, lip) in [
        (14_400, 450),
        (35_100, 438),
        (49_800, 425),
        (63_100, 413),
        (79_900, 401),
        (95_000, 388),
        (115_300, 376),
        (133_700, 363),
        (146_800, 349),
    ] {
        if skip && t == 79_900 {
            continue;
        }
        let lamp = (lip == 349).then_some(738);
        let next = sample(base, t, lip, lamp, prev - lip);
        flight.evidence = next.evidence;
        let scene = road(lip, lamp);
        let d = approach
            .recover(&scene, next, &mut flight)
            .expect("credible terrain");
        assert_eq!(d.action, Action::Wait);
        approach.observe(&scene, d);
        prev = lip;
    }
    (approach, flight, base)
}

#[test]
fn newly_visible_lamp_needs_distinct_progress_on_the_same_lip() {
    for skip in [false, true] {
        let (mut approach, mut flight, base) = before_shot(skip);
        let repeat = sample(base, 155_000, 349, Some(738), 0);
        let scene = road(349, Some(738));
        let d = approach.recover(&scene, repeat, &mut flight).unwrap();
        assert_eq!(d.action, Action::Wait);
        approach.observe(&scene, d);
        let visible = sample(base, 164_200, 338, Some(725), 13);
        let scene = road(338, Some(725));
        flight.evidence = visible.evidence;
        let shot = approach.recover(&scene, visible, &mut flight).unwrap();
        assert_eq!(shot.action, Action::Jump, "{:?}", shot.plan);
        assert!(flight.gap_blink);
        assert!(!flight.airborne);
        approach.observe(&scene, shot);
        assert!(approach.recover(&scene, visible, &mut flight).is_none());
        let tapping = sample(base, 187_000, 326, Some(713), 12);
        let release = sample(base, 237_000, 288, Some(675), 13);
        assert_eq!(
            flight
                .recover_gap_jump(&road(326, Some(713)), tapping)
                .unwrap()
                .action,
            Action::Hold
        );
        assert_eq!(
            flight
                .recover_gap_jump(&road(288, Some(675)), release)
                .unwrap()
                .action,
            Action::Release
        );
        assert!(!flight.airborne && flight.held.is_none());
    }
}

#[test]
fn repeated_ground_does_not_refresh_a_blink_window() {
    let (mut approach, mut d) = ground();
    let scene = road(463, None);
    d.frame.motion.step = Some(0);
    d.frame.t += 0.014;
    assert!(
        approach
            .recover(&scene, d, &mut Flight::default())
            .is_none()
    );
    approach.observe(&scene, d);
    let edge = approach.edge.unwrap();
    assert_eq!((edge.grounded, edge.observed), (1., 1.));
    d.frame.active = false;
    d.state = State::Suspended;
    d.reason = "focus";
    approach.observe(&scene, d);
    assert!(approach.edge.is_none());
}

#[test]
fn a_late_lamp_cannot_override_missing_or_contradictory_evidence() {
    for case in [
        "old schema",
        "no blink",
        "stale",
        "repeated",
        "wrong lamp",
        "untrusted",
        "unmatched",
        "predicted",
        "empty hp",
        "rush",
        "no floor",
        "not aligned",
        "ambiguous",
        "no scroll",
        "bad scroll",
        "no lamp",
        "conflicting lamp",
        "laser",
        "airborne",
        "cooldown",
        "already pressed",
        "partial pose",
        "too late",
    ] {
        let (mut approach, mut flight, base) = before_shot(false);
        let mut frame = sample(base, 164_200, 338, Some(725), 13);
        let mut scene = road(338, Some(725));
        match case {
            "old schema" => frame.evidence.learned.as_mut().unwrap().schema = 7,
            "no blink" => frame.evidence.blink = false,
            "stale" => frame.frame.t = 1.23,
            "repeated" => frame.evidence.progress = Some(0),
            "wrong lamp" => frame.evidence.target = Some(33),
            "untrusted" => frame.evidence.modes[0] = 0.5,
            "unmatched" => frame.evidence.learned.as_mut().unwrap().same_lamp = false,
            "predicted" => {
                scene = road(338, None);
                scene.add_prediction(mark(ANCHOR, 720, 731, 287));
            }
            "empty hp" => scene.hp = 0,
            "rush" => scene.rush = 20,
            "no floor" => frame.frame.support = None,
            "not aligned" => {
                scene = road(338, Some(660));
                frame.anchor = Some(660);
                frame.frame.anchor = Some(660);
            }
            "ambiguous" => frame.evidence.ambiguous = true,
            "no scroll" => frame.frame.motion.step = None,
            "bad scroll" => frame.frame.motion.step = Some(35),
            "no lamp" => scene = road(338, None),
            "conflicting lamp" => scene.add_prediction(mark(ANCHOR, 650, 661, 287)),
            "laser" => scene.add_prediction(mark(LASER, 209, 744, 566)),
            "airborne" => flight.airborne = true,
            "cooldown" => flight.released = Some(1.15),
            "already pressed" => flight.held = Some((Action::Jump, 1.14)),
            "partial pose" => frame.frame.face = Some((287, 455)),
            "too late" => {
                frame = sample(base, 212_000, 301, Some(690), 48);
                scene = road(301, Some(690));
            }
            _ => unreachable!(),
        }
        assert!(
            approach
                .recover(&scene, frame, &mut flight)
                .is_none_or(|d| !d.action.press()),
            "{case}"
        );
    }
}

#[test]
#[ignore = "set RUSH_STRESS_MANIFEST to an import through live-40 to replay the original prefix"]
fn blink_after_an_unchanged_healing_and_laser_prefix() -> anyhow::Result<()> {
    use crate::calibration;
    use anyhow::Context;
    use std::path::Path;
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        newly_visible_lamp_needs_distinct_progress_on_the_same_lip();
        return Ok(());
    };
    let manifest = calibration::Manifest::read(Path::new(&path))?;
    let source = manifest
        .archives
        .iter()
        .find(|a| a.id.session == 40 && a.id.run == 1)
        .context("live-40 run 1 required")?;
    let run = calibration::load(source)?;
    assert_eq!(run.inputs.len(), 4221);
    let snapshot =
        ModelSnapshot::parse(&std::fs::read("recordings/live-40/run-01/snapshot.json")?)?;
    assert_eq!(snapshot.schema, 7);
    let mut prior = Player::new(
        Policy::predictive(true),
        Some((Arc::new(snapshot), Mode::Batch)),
    )
    .active;
    // Preserve the actual earlier no-transfer policy and let the new
    // run-up logic see the same damage window independently. The source
    // contains no observations of the proposed jump's outcome.
    for v in &run.inputs[..4177] {
        prior.step(&v.scene, v.capture, v.observed, v.focus);
    }
    let mut revised = prior.clone();
    Arc::make_mut(&mut revised.online.as_mut().unwrap().base).schema = 8;
    for (i, v) in run.inputs.iter().enumerate().skip(4177) {
        let original = prior.step(&v.scene, v.capture, v.observed, v.focus);
        let d = revised.step(&v.scene, v.capture, v.observed, v.focus);
        assert_eq!(original.action, Action::Wait);
        match i {
            4181..=4189 => assert_eq!((d.action, d.reason), (Action::Wait, "track-gap")),
            4190 => assert_eq!((d.action, d.reason), (Action::Jump, "gap-route")),
            4191..=4193 => assert_eq!(d.action, Action::Hold),
            4194 => assert_eq!(d.action, Action::Release),
            _ => assert_eq!(d.action, Action::Wait),
        }
        assert!(!d.evidence.latch);
    }
    assert!(revised.flight.held.is_none());
    Ok(())
}
