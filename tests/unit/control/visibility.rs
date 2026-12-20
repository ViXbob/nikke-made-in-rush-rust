//! Replay a fork of the exact online controller just before a measurement.
//! Only the unperturbed run supplies the subsequent confirmation label.
use super::*;
use crate::{
    calibration,
    model::{Mode, ModelSnapshot},
    vision::Mark,
};
use anyhow::{Result, ensure};
use std::{
    io::Write,
    path::{Component, Path},
    sync::Arc,
};

pub(super) fn change(scene: &Scene, mut mutate: impl FnMut(&mut Mark) -> bool) -> Scene {
    let mut marks = scene.objects().to_vec();
    marks.retain_mut(|m| mutate(m));
    let mut altered = Scene::fixture(&marks);
    altered.edge = scene.edge;
    altered.hp = scene.hp;
    altered.rush = scene.rush;
    altered.fragments = scene.fragments;
    altered.total_score = scene.total_score;
    altered.training_restart = scene.training_restart;
    altered.menu = scene.menu;
    altered.metres = scene.metres;
    altered.silver = scene.silver;
    altered.gold = scene.gold;
    altered.overflow = scene.overflow;
    altered
}
fn hide(scene: &Scene, dx: i32) -> Scene {
    change(scene, |mark| {
        if mark.kind == HOOK {
            mark.left += dx;
            mark.right += dx;
        }
        !matches!(mark.kind, PLAYER | FEET)
    })
}
pub(super) fn online() -> Controller {
    let model = Arc::new(if let Some(path) = std::env::var_os("RUSH_STRESS_MODEL") {
        ModelSnapshot::parse(&std::fs::read(path).unwrap()).unwrap()
    } else {
        ModelSnapshot::builtin().unwrap()
    });
    learning::Player::new(Policy::predictive(true), Some((model, Mode::Online))).active
}
#[test]
fn masking_only_removes_body_landmarks() {
    let mut src = Scene::fixture(&[
        Mark {
            kind: FEET,
            ..Default::default()
        },
        Mark {
            kind: HOOK,
            quality: 98,
            ..Default::default()
        },
    ]);
    src.hp = -1;
    let test = hide(&src, 0);
    assert_eq!(test.objects(), &src.objects()[1..]);
    assert_eq!(test.hp, -1);
    assert_eq!(src.objects().len(), 2);
}

fn box_at(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 4,
        bottom: y + 4,
        quality: 98,
    }
}

// Use real press and state transitions with the fitted profile and a
// synthetic sensor surface. No gate timestamps enter the controller.
#[test]
fn owned_ascent_uses_motion_across_sixty_ms_and_expires_on_contradiction() {
    for action in [Action::Grapple, Action::Transfer] {
        let mut c = online();
        let launch = Scene::fixture(&[
            box_at(ANCHOR, 578, 287),
            box_at(GAP, 300, 591),
            box_at(PLAYER, 293, 421),
            box_at(FEET, 263, 438),
        ]);
        let mut d = c.step(&launch, 1_000_000, 1_000_000, true);
        d.frame.anchor = Some(578);
        d.anchor = Some(578);
        d.evidence.target = Some(42);
        d.evidence.projectile = true;
        d.evidence.progress = Some(1);
        d.evidence.ambiguous = false;
        d.evidence.learned.as_mut().unwrap().speed = 750.;
        c.flight.airborne = true;
        c.flight.evidence = d.evidence;
        c.flight.press(d, action, "launch");
        assert!(c.flight.tracks_shot());
        let advance =
            |flight: &mut Flight, mut decision: Decision, us: u32, (lamp, x, y), hits: bool| {
                let mut marks = vec![box_at(ANCHOR, lamp, 287), box_at(GAP, 300, 591)];
                if hits {
                    marks.push(box_at(HOOK, x, y));
                }
                let scene = Scene::fixture(&marks);
                let f = &mut decision.frame;
                f.face = None;
                f.feet = None;
                f.t = 1. + f64::from(us) * 1e-6;
                f.hook = hits.then_some((x, y));
                f.anchor = Some(lamp);
                let recent = [*f; 3];
                flight.observe_shot(&scene, &recent, &mut decision);
                let result = flight.pending_shot(&scene, &recent);
                (decision.recovery, result)
            };
        for (us, pos) in [(19_804, (565, 363, 367)), (34_685, (553, 401, 328))] {
            assert!(matches!(
                advance(&mut c.flight, d, us, pos, true).1,
                Some(Pending::Hold(_))
            ));
        }
        for age in [59_000, 60_000, 60_654, 61_000] {
            let mut fork = c.flight.clone();
            let (trace, state) = advance(&mut fork, d, age, (540, 439, 290), true);
            assert_eq!(trace.reason, "approaching");
            assert!(matches!(state, Some(Pending::Hold(_))));
            assert!(fork.swing.is_none());
            let mut repeat = d;
            repeat.evidence.progress = Some(0);
            let (held, _) = advance(&mut fork, repeat, age + 10000, (540, 439, 290), true);
            assert_eq!(held.reason, "repeated-measurement");
            assert!((held.support_age.unwrap() - 0.01).abs() < 1e-8);
            assert!(
                advance(&mut fork, repeat, age + 45000, (540, 439, 290), true)
                    .1
                    .is_none()
            );
        }
        for case in [
            "wrong lamp",
            "wrong identity",
            "reversal",
            "missing",
            "time",
            "ambiguous",
            "unowned",
        ] {
            let mut fork = c.flight.clone();
            let mut sample = d;
            let mut pos = (540, 439, 290);
            let mut age = 60654;
            match case {
                "wrong lamp" => pos.0 = 700,
                "wrong identity" => sample.evidence.target = Some(11),
                "reversal" => pos.1 = 330,
                "missing" => {
                    age = 103000;
                    sample.evidence.projectile = false;
                }
                "time" => age = 260000,
                "ambiguous" => sample.evidence.ambiguous = true,
                _ => fork.attempted = false,
            }
            assert!(
                advance(&mut fork, sample, age, pos, case != "missing")
                    .1
                    .is_none(),
                "{case}"
            );
        }
        // A third row contact arriving at the absolute timeout must
        // never re-arm a new swing, even with a recovered full pose.
        let mut expired = c.clone();
        let mut hit = d.frame;
        hit.t = 1.260;
        hit.hook = Some((440, 288));
        assert!(expired.flight.pending_expired(&[hit; 3]));
        expired.previous = Some((1_240_000, 1_240_000));
        let stop = expired.step(&launch, 1_260_000, 1_260_000, true);
        assert_eq!(stop.action, Action::Release);
        assert_eq!(stop.reason, "hook-timeout");
        assert!(expired.flight.held.is_none());
    }
}

#[test]
#[ignore = "full archives with RUSH_STRESS_MANIFEST, otherwise the synthetic transition checks"]
fn pose_loss_and_timing_study() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        owned_ascent_uses_motion_across_sixty_ms_and_expires_on_contradiction();
        return Ok(());
    };
    let inputs = calibration::Manifest::read(Path::new(&path))?;
    let mut tested = 0;
    let mut binned = [0; 3];
    let mut failures = Vec::new();
    let mut offset_checks = 0;
    let mut output = String::from(
        "session,run,frame,age_ms,reference,masked,decision,hook,lamp,phase,occluded,minus_pixel,plus_pixel,minus_ms,plus_ms,launch,advancing,occlusion_end\n",
    );
    for archive in &inputs.archives {
        let run = calibration::load(archive)?;
        let mut ctrl = online();
        let mut launched = None;
        let mut pending = Vec::new();
        let key = (archive.id.session, archive.id.run);
        for (i, v) in run.inputs.iter().enumerate() {
            let candidate = launched.is_some() && v.scene.find(HOOK).is_some();
            let saved = candidate.then(|| ctrl.clone());
            if key == (39, 2) && i == 5804 {
                for dt in [-1_000, 0, 1000] {
                    let mut branch = ctrl.clone();
                    let trace = branch.step(
                        &v.scene,
                        v.capture.checked_add_signed(dt).unwrap(),
                        v.observed.checked_add_signed(dt).unwrap(),
                        v.focus,
                    );
                    assert_eq!(trace.action, Action::Hold);
                    assert_eq!(trace.recovery.reason, "approaching");
                    assert!(!trace.evidence.latch);
                }
                for wrong in [ANCHOR, HOOK] {
                    let hazard = change(&v.scene, |m| {
                        if m.kind == wrong {
                            m.left -= 145;
                            m.right -= 145;
                        }
                        true
                    });
                    let trace = ctrl.clone().step(&hazard, v.capture, v.observed, v.focus);
                    assert_eq!(trace.action, Action::Release, "signal {wrong}");
                }
            }
            if key == (39, 1) && i == 5990 {
                // One measured leg should be sufficient with an existing
                // shot even when the cross itself is hidden or unrelated.
                for drop in [false, true] {
                    let perturbed = change(&v.scene, |m| {
                        if m.kind == HEALING {
                            m.top -= 100;
                            m.bottom -= 100;
                            return !drop;
                        }
                        true
                    });
                    let trace = ctrl
                        .clone()
                        .step(&perturbed, v.capture, v.observed, v.focus);
                    assert_eq!(trace.action, Action::Hold);
                    assert!(!trace.evidence.latch);
                }
            }
            if key == (39, 2) && i == 2358 {
                for kind in [LASER, GAP] {
                    let altered = change(&v.scene, |m| {
                        if m.kind == FLOOR {
                            m.kind = kind;
                        }
                        true
                    });
                    // A laser needs measured terrain underneath it.
                    let mut alternate = altered;
                    if kind == LASER {
                        alternate = v.scene.clone();
                        let mut danger = box_at(LASER, 530, 566);
                        danger.left = physics::ROOT_X;
                        danger.right = 750;
                        alternate.add_prediction(danger);
                    }
                    let trace = ctrl
                        .clone()
                        .step(&alternate, v.capture, v.observed, v.focus);
                    assert_eq!(trace.action, Action::Hold, "hazard {kind}");
                    assert_ne!(trace.recovery.reason, "marker-clear-floor");
                }
            }
            let d = ctrl.step(&v.scene, v.capture, v.observed, v.focus);
            if matches!(d.action, Action::Grapple | Action::Transfer) {
                launched = Some((i, v.observed));
                pending.clear();
                continue;
            }
            if d.action != Action::Hold {
                launched = None;
                pending.clear();
                continue;
            }
            let (Some(mut before), Some((launch, start))) = (saved, launched) else {
                continue;
            };
            let elapsed = v.observed - start;
            let large = matches!(
                (key, launch),
                ((28, 1), 6176)
                    | ((33, 2), 6521)
                    | ((34, 2), 7434)
                    | ((34, 3), 2378)
                    | ((36, 2), 10697)
                    | ((36, 3), 11504)
            );
            let ordinary = v.scene.rush < 0 && v.scene.hp > 0;
            if let Some((x, _)) = d.frame.hook
                && d.frame.face.is_some()
                && d.frame.feet.is_some()
                && (ordinary || large)
            {
                let altered = |dx: i32, delta: i64| {
                    let mut fork = before.clone();
                    fork.step(
                        &hide(&v.scene, dx),
                        v.capture.checked_add_signed(delta).unwrap(),
                        v.observed.checked_add_signed(delta).unwrap(),
                        v.focus,
                    )
                };
                let masked = altered(0, 0);
                // The wide contact at live-36/3 was measured at zero HP.
                // Keep that safety check. Independently isolate the
                // geometry in a positive-HP copy of the same observation.
                let mut contact_control = masked.action == Action::Hold;
                if large && d.evidence.latch && v.scene.hp == 0 {
                    assert!(masked.evidence.latch);
                    assert_eq!(masked.action, Action::Release);
                    assert_eq!(masked.reason, "empty-gauge");
                    let mut active = hide(&v.scene, 0);
                    active.hp = 1;
                    let variant = before.clone().step(&active, v.capture, v.observed, v.focus);
                    contact_control = variant.evidence.latch && variant.action == Action::Hold;
                }
                let sweep = [
                    altered(-1, 0),
                    altered(1, 0),
                    altered(0, -1000),
                    altered(0, 1000),
                ];
                for frame in sweep.iter().chain([&masked]) {
                    assert!(!frame.action.press());
                    if frame.evidence.projectile {
                        assert!(!frame.evidence.latch);
                    }
                }
                let mut end = "held";
                for sample in run.inputs.iter().skip(i).take(3) {
                    let a = before.step(
                        &hide(&sample.scene, 0),
                        sample.capture,
                        sample.observed,
                        sample.focus,
                    );
                    if a.action != Action::Hold {
                        end = if a.recovery.reason.is_empty() {
                            a.reason
                        } else {
                            a.recovery.reason
                        };
                        break;
                    }
                }
                let lamp = d.frame.anchor.unwrap_or_default();
                let stable = ordinary
                    && d.evidence.projectile
                    && !d.evidence.ambiguous
                    && d.evidence.target.is_some()
                    && d.evidence.progress.is_some_and(|n| n > 0)
                    && lamp > x
                    && d.frame.motion.speed.is_some();
                let [a, b, c, e] = sweep.map(|f| f.action == Action::Hold);
                let row = format!(
                    "{},{},{i},{:.3},{:?},{:?},{},{x},{lamp},{:?},{},{a},{b},{c},{e},{launch},{stable},{end}\n",
                    key.0,
                    key.1,
                    elapsed as f64 / 1000.,
                    d.action,
                    masked.action,
                    masked.recovery.reason,
                    d.evidence.hook,
                    end == "held"
                );
                pending.push((
                    row,
                    stable,
                    contact_control && (!stable || (a && b && c && e)),
                    end == "held",
                    large,
                    d.evidence.latch,
                ));
            }
            if d.evidence.latch {
                for (row, stable, ok, held, large, at_contact) in pending.drain(..) {
                    output.push_str(&row);
                    tested += 1;
                    if stable {
                        binned[0] += 1;
                        binned[1] += usize::from(ok);
                        binned[2] += usize::from(held);
                    }
                    if large && at_contact {
                        offset_checks += 1;
                    }
                    if (stable || (large && at_contact)) && !ok {
                        failures.push(row);
                    }
                }
                launched = None;
            }
        }
    }
    if let Some(file) = std::env::var_os("RUSH_STRESS_OUTPUT") {
        let path = Path::new(&file);
        ensure!(
            path.starts_with("recordings")
                && path.components().all(|p| matches!(p, Component::Normal(_))),
            "choose a new local recordings path"
        );
        crate::recording::create_output(path)?.write_all(output.as_bytes())?;
    }
    println!(
        "{tested} masked poses on subsequently confirmed shots, {binned:?} eligible, held once, held through three, {offset_checks} large offsets, {} early releases",
        failures.len()
    );
    assert!(tested > 0 && binned[0] > 0);
    if inputs.archives.last().is_some_and(|v| v.id.session >= 36) {
        assert_eq!(offset_checks, 6);
    }
    assert!(
        failures.is_empty(),
        "{:?}",
        failures.iter().take(8).collect::<Vec<_>>()
    );
    Ok(())
}
