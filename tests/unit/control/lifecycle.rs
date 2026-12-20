//! Fork the controller before a gap, a damage blink, a transfer or a
//! post-release coast. The two clocks and focus come from the same original
//! observation. Masking compares proposals, without attributing outcomes.
use super::{
    Action, Controller, Decision, Policy, State,
    learning::Player,
    visibility::{change, online},
};
use crate::{
    calibration,
    model::{Mode, ModelSnapshot},
    physics::ROOT_X,
    vision::{Mark, Scene, kind::*},
};
use anyhow::{Result, ensure};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy)]
struct Sample<'a> {
    scene: &'a Scene,
    capture: u64,
    observed: u64,
    focus: bool,
}
impl Sample<'_> {
    fn step(self, c: &mut Controller) -> Decision {
        c.step(self.scene, self.capture, self.observed, self.focus)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Released,
    Transfer,
    Blink,
    Approach,
    Jump,
}
impl Phase {
    fn airborne(self) -> bool {
        matches!(self, Self::Released | Self::Transfer)
    }
}

fn hazard(s: &Scene) -> Option<&Mark> {
    s.objects()
        .iter()
        .filter(|m| matches!(m.kind, GAP | LASER | OBSTACLE) && m.right > ROOT_X && m.quality > 0)
        .min_by_key(|m| m.left)
}

// Choose windows only from the unperturbed reference. The observed press,
// if any, labels a sensitivity case and is never passed to the fork.
fn phase(prev: Decision, d: Decision, s: &Scene, near: bool, was_near: bool) -> Option<Phase> {
    if prev.action.down() || !d.frame.active || d.rush || s.hp <= 0 || s.total_score >= 0 {
        return None;
    }
    if prev.flight.latched.is_some() && prev.flight.released.is_some() {
        if prev.action == Action::Release {
            return Some(Phase::Released);
        }
        if d.action == Action::Transfer {
            return Some(Phase::Transfer);
        }
    }
    if !prev.frame.grounded() || hazard(s).is_none() {
        return None;
    }
    if d.evidence.blink && (d.frame.face.is_none() || d.frame.feet.is_none()) {
        return Some(Phase::Blink);
    }
    if d.action == Action::Jump {
        return Some(Phase::Jump);
    }
    (near && !was_near).then_some(Phase::Approach)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mask {
    Original,
    One,
    Three,
    Long,
    Repeat,
    NoCross,
    NoLamp,
}
const MASKS: [Mask; 7] = [
    Mask::Original,
    Mask::One,
    Mask::Three,
    Mask::Long,
    Mask::Repeat,
    Mask::NoCross,
    Mask::NoLamp,
];

#[derive(Debug, Default)]
struct Trace {
    observed: usize,
    removed: usize,
    // In flight, the first lost latch identity. On approach, the first
    // suspended observation. Both this and the press index are offsets.
    first_reset: Option<usize>,
    press: Option<(usize, Action)>,
    end: &'static str,
    unsafe_inputs: usize,
}
impl Trace {
    fn write(&self, out: &mut impl Write) -> Result<()> {
        let index = |i: Option<usize>| i.map(|x| x.to_string()).unwrap_or_default();
        let action = self.press.map(|(_, a)| a).unwrap_or(Action::Wait);
        write!(
            out,
            ",{},{},{},{},{action:?},{},{}",
            self.observed,
            self.removed,
            index(self.first_reset),
            index(self.press.map(|p| p.0)),
            self.end,
            self.unsafe_inputs
        )?;
        Ok(())
    }
}

// All windows start key-up. Stop at the first new press, grounded
// observation after release, safety stop or end of the measured window.
// A lost state can return later, so keep the first reset separately.
fn probe(initial: &Controller, phase: Phase, samples: &[Sample<'_>], mask: Mask) -> Trace {
    let mut ctrl = initial.clone();
    let mut result = Trace::default();
    let latched = ctrl.flight.trace().latched;
    let count = match mask {
        Mask::Original => 0,
        Mask::One => 1,
        Mask::Three => 3,
        _ => samples.len(),
    };
    for (offset, &sample) in samples.iter().enumerate() {
        let raw = if mask == Mask::Repeat && offset == 1 {
            samples[0].scene
        } else {
            sample.scene
        };
        let masked = (offset < count).then(|| {
            change(raw, |m| {
                !matches!(m.kind, PLAYER | FEET)
                    && !(mask == Mask::NoCross && m.kind == HEALING)
                    && !(mask == Mask::NoLamp && m.kind == ANCHOR)
            })
        });
        let scene = masked.as_ref().unwrap_or(raw);
        if offset < count && (raw.find(PLAYER).is_some() || raw.find(FEET).is_some()) {
            result.removed += 1;
        }
        let d = ctrl.step(scene, sample.capture, sample.observed, sample.focus);
        result.observed += 1;
        result.end = d.reason;
        if d.action.press() {
            let measured = match d.action {
                Action::Transfer | Action::Grapple => {
                    let lamp = scene.objects().iter().any(|m| {
                        m.kind == ANCHOR && m.quality > 0 && Some(m.center().0) == d.anchor
                    });
                    lamp && (d.frame.face.is_some()
                        || d.frame.feet.is_some()
                        || scene
                            .objects()
                            .iter()
                            .any(|m| m.kind == HEALING && m.quality > 0))
                }
                Action::Jump => d.frame.grounded() || hazard(scene).is_some(),
                _ => unreachable!(),
            };
            result.unsafe_inputs += usize::from(
                !measured
                    || !sample.focus
                    || !d.frame.active
                    || (scene.find(FLOOR).is_none() && scene.find(GAP).is_none())
                    || scene.overflow > 0
                    || !super::fresh(sample.capture, sample.observed),
            );
            result.press = Some((offset, d.action));
            break;
        }
        if d.action != Action::Wait || ctrl.flight.held.is_some() {
            result.unsafe_inputs += 1;
            break;
        }
        if !sample.focus
            || d.state == State::GameOver
            || matches!(
                d.reason,
                "stationary" | "stale" | "lost-terrain" | "unknown-screen"
            )
        {
            break;
        }
        if phase.airborne() && d.frame.grounded() {
            break;
        }
        let reset = if phase.airborne() {
            d.flight.latched != latched
        } else {
            d.state == State::Suspended
        };
        if reset {
            result.first_reset.get_or_insert(offset);
        }
    }
    result
}

#[derive(Default)]
struct Counts {
    windows: usize,
    resets: usize,
    presses: usize,
    changed: usize,
    unsafe_inputs: usize,
}
impl Counts {
    fn add(&mut self, row: &Trace, base: &Trace) {
        self.windows += 1;
        self.resets += usize::from(row.first_reset.is_some());
        self.presses += usize::from(row.press.is_some());
        self.changed += usize::from(row.press != base.press);
        self.unsafe_inputs += row.unsafe_inputs;
    }
}

fn reference() -> Result<Controller> {
    let path = std::env::var_os("RUSH_LIFECYCLE_BASELINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("recordings/live-40/run-01/snapshot.json"));
    let model = ModelSnapshot::parse(&std::fs::read(path)?)?;
    ensure!(model.schema == 7, "expected a schema 7 reference snapshot");
    Ok(Player::new(
        Policy::predictive(true),
        Some((Arc::new(model), Mode::Online)),
    )
    .active)
}

#[test]
#[ignore = "paired online lifecycle study with RUSH_STRESS_MANIFEST"]
fn mask_visibility() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        hidden_pose_does_not_weaken_stops();
        return Ok(());
    };
    let manifest = calibration::Manifest::read(Path::new(&path))?;
    let baseline = reference()?;
    let candidate = online();
    let mut results = Vec::new();
    write!(
        results,
        "session,run,frame,observed_us,phase,hazard,blink,mask,matched"
    )?;
    for label in ["reference", "candidate"] {
        write!(
            results,
            ",{label}_observed,{label}_removed,{label}_reset,{label}_at,{label}_action,{label}_end,{label}_unsafe"
        )?;
    }
    writeln!(results)?;
    let mut stats = std::collections::BTreeMap::<String, [Counts; 2]>::new();
    for archive in &manifest.archives {
        let run = calibration::load(archive)?;
        let samples: Vec<_> = run
            .inputs
            .iter()
            .map(|v| Sample {
                scene: &v.scene,
                capture: v.capture,
                observed: v.observed,
                focus: v.focus,
            })
            .collect();
        let (mut old, mut new) = (baseline.clone(), candidate.clone());
        let mut prior = None;
        let mut was_near = false;
        for (i, &sample) in samples.iter().enumerate() {
            let before = [old.clone(), new.clone()];
            let d = sample.step(&mut old);
            sample.step(&mut new);
            let near = hazard(sample.scene)
                .zip(d.frame.motion.speed)
                .is_some_and(|(m, v)| m.left > ROOT_X && f64::from(m.left - ROOT_X) <= v * 0.250);
            let prev = prior.replace(d);
            let last = std::mem::replace(&mut was_near, near);
            let Some(kind) = prev.and_then(|p| phase(p, d, sample.scene, near, last)) else {
                continue;
            };
            // The two historical policies can already disagree. Only pair
            // forks that start in the same physical phase and key state.
            let matched = new_phase(&before[1], kind, &before[0]);
            let span = if kind.airborne() { 23 } else { 19 };
            let window = &samples[i..(i + span).min(samples.len())];
            let original = before
                .each_ref()
                .map(|c| probe(c, kind, window, Mask::Original));
            for mask in MASKS {
                let hazard = hazard(sample.scene).map_or("", |h| crate::vision::kind::name(h.kind));
                write!(
                    results,
                    "{},{},{i},{},{kind:?},{hazard},{},{mask:?},{matched}",
                    run.id.session, run.id.run, sample.observed, d.evidence.blink
                )?;
                let counts = stats.entry(format!("{kind:?}/{mask:?}")).or_default();
                for k in 0..2 {
                    if k == 1 && !matched {
                        write!(results, ",,,,,,,")?;
                        continue;
                    }
                    let trial;
                    let row = if mask == Mask::Original {
                        &original[k]
                    } else {
                        trial = probe(&before[k], kind, window, mask);
                        &trial
                    };
                    row.write(&mut results)?;
                    if matched {
                        counts[k].add(row, &original[k]);
                    }
                }
                writeln!(results)?;
            }
        }
    }
    if let Some(path) = std::env::var_os("RUSH_LIFECYCLE_OUTPUT") {
        let file = Path::new(&path);
        ensure!(
            file.strip_prefix("recordings")?
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "expected a local recordings path"
        );
        crate::recording::create_output(file)?.write_all(&results)?;
    }
    let mut unsafe_inputs = 0;
    for (key, [a, b]) in &stats {
        println!(
            "{key}: {} paired windows, resets {} -> {}, presses {} -> {}, changes vs own unmasked {} -> {}, unsafe {} -> {}",
            a.windows,
            a.resets,
            b.resets,
            a.presses,
            b.presses,
            a.changed,
            b.changed,
            a.unsafe_inputs,
            b.unsafe_inputs
        );
        unsafe_inputs += b.unsafe_inputs;
    }
    ensure!(
        stats.contains_key("Released/Long") && stats.contains_key("Jump/Long"),
        "no eligible windows"
    );
    ensure!(
        unsafe_inputs == 0,
        "{unsafe_inputs} candidate unsafe inputs"
    );
    Ok(())
}

fn new_phase(candidate: &Controller, phase: Phase, baseline: &Controller) -> bool {
    if candidate.flight.held.is_some() {
        return false;
    }
    if phase.airborne() {
        let a = candidate.flight.trace();
        let b = baseline.flight.trace();
        a.latched == b.latched && a.released == b.released
    } else {
        candidate.recent[2].grounded()
    }
}

#[test]
fn hidden_pose_does_not_weaken_stops() {
    let mark = |kind, left, right, y| Mark {
        kind,
        left,
        right,
        top: y - 2,
        bottom: y + 2,
        quality: 98,
    };
    let edge = |x| {
        Scene::fixture(&[
            mark(PLAYER, 280, 294, 540),
            mark(FEET, 280, 294, 590),
            mark(FLOOR, 209, x, 591),
            mark(GAP, x, 751, 591),
        ])
    };
    let mut ctrl = online();
    for i in 0..9 {
        let t = (i + 1) * 16_667;
        assert_eq!(
            ctrl.step(&edge(750 - i as i32 * 10), t, t, true).action,
            Action::Wait
        );
    }
    let before = ctrl.previous;
    let at = 10 * 16_667;
    let view = edge(660);
    let sample = Sample {
        scene: &view,
        capture: at,
        observed: at,
        focus: true,
    };
    for mask in MASKS {
        let trace = probe(&ctrl, Phase::Approach, &[sample; 1], mask);
        assert_eq!(trace.unsafe_inputs, 0);
        assert_eq!(trace.removed, usize::from(mask != Mask::Original));
        assert_eq!(ctrl.previous, before);
    }
    let hidden = change(&view, |m| !matches!(m.kind, PLAYER | FEET));
    let conflicting = change(&hidden, |m| !matches!(m.kind, GAP | FLOOR));
    for (scene, focus, t, reason) in [
        (&hidden, false, at, "focus"),
        (&conflicting, true, at, "lost-terrain"),
        (&hidden, true, at + super::STALE_US + 1, "stale"),
    ] {
        let mut fork = ctrl.clone();
        let d = fork.step(scene, t, t, focus);
        assert_eq!(d.action, Action::Wait);
        assert_eq!(d.reason, reason);
        assert!(fork.flight.held.is_none());
    }
}

#[test]
fn release_keeps_one_missing_pose_but_cannot_renew_itself() {
    use crate::physics::Frame;

    let mut ctrl = online();
    // Start immediately after the key-up of a measured non-Rush latch.
    let mut contact = Frame {
        active: true,
        t: 1.,
        hook: Some((420, 288)),
        ..Default::default()
    };
    contact.motion.speed = Some(740.);
    ctrl.flight.held = Some((Action::Grapple, 0.9));
    ctrl.flight.latch(contact, false);
    ctrl.flight.held = None;
    ctrl.flight.released = Some(1.48);
    ctrl.flight.last_body = Some(Frame {
        t: 1.48,
        hook: None,
        face: Some((293, 287)),
        feet: Some((290, 319)),
        ..contact
    });
    ctrl.previous = Some((1_480_000, 1_480_000));
    let view = Scene::fixture(&[Mark {
        kind: GAP,
        left: 209,
        right: 751,
        top: 581,
        bottom: 600,
        quality: 100,
    }]);
    let samples = [1_496_667, 1_513_334, 1_563_335].map(|t| Sample {
        scene: &view,
        capture: t,
        observed: t,
        focus: true,
    });
    let first = probe(&ctrl, Phase::Released, &samples[..1], Mask::Long);
    let expired = probe(&ctrl, Phase::Released, &samples, Mask::Long);
    assert_eq!(first.first_reset, None);
    assert!(expired.first_reset.is_some_and(|i| i > 0));
    assert!(expired.press.is_none());
    assert_eq!(expired.unsafe_inputs, 0);
    assert_eq!(ctrl.flight.trace().latched, Some(contact.t));
    assert_eq!(ctrl.previous, Some((1_480_000, 1_480_000)));
}
