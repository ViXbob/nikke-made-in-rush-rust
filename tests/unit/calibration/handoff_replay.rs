//! Matched replay on identical scene, focus, timing and Rush observations.
//! Recorded actions are never passed to the policies. A changed press
//! cannot show the resulting lamp or landing on these recorded frames.
use super::corpus::{self, Id, Manifest};
use crate::{
    control::{Action, Policy, learning::Player},
    model::{COAST_FORECAST, HANDOFF, Handoff, Mode, ModelSnapshot},
    physics::collection::Study,
};
use anyhow::{Result, ensure};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy)]
struct Step {
    time: f64,
    release_by: Option<f64>,
    action: Action,
    reason: &'static str,
    recovery: &'static str,
    latch: bool,
}

#[derive(Default)]
struct Trace {
    steps: Vec<Step>,
    catches: Vec<usize>,
}

#[test]
#[ignore = "RUSH_HANDOFF_DIR contains history.json for live-23..53 and receives reports"]
fn history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_HANDOFF_DIR") else {
        return Ok(());
    };
    let dir = Path::new(&path);
    let manifest = Manifest::read(&dir.join("history.json"))?;
    ensure!(
        manifest.archives.len() == 100
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 980205
    );
    // The last row in live-54 is a cleared startup. Require all five
    // verified games there and the three complete live-55 games.
    let ids = manifest
        .archives
        .iter()
        .map(|a| a.id)
        .chain((1..=5).map(|run| Id { session: 54, run }))
        .chain((1..=3).map(|run| Id { session: 55, run }))
        .collect::<Vec<_>>();
    ensure!(ids.len() == 108);
    let report = dir.join("paired");
    fs::create_dir(&report)?;
    let results = std::thread::scope(|scope| {
        let jobs = (0..4)
            .map(|worker| {
                let ids = &ids;
                let manifest = &manifest;
                let report = &report;
                scope.spawn(move || -> Result<Vec<(usize, usize)>> {
                    let mut counts = Vec::new();
                    for i in (worker..ids.len()).step_by(4).rev() {
                        counts.push(compare(ids[i], manifest, i, report)?);
                    }
                    Ok(counts)
                })
            })
            .collect::<Vec<_>>();
        let mut results = vec![];
        for job in jobs {
            results.extend(job.join().unwrap()?);
        }
        Ok::<_, anyhow::Error>(results)
    })?;
    ensure!(results.len() == 108 && results.iter().map(|r| r.0).sum::<usize>() == 1_068_266);
    ensure!(
        results.iter().all(|r| r.1 == 0),
        "see paired reports for lost or displaced actions"
    );
    Ok(())
}

fn compare(id: Id, manifest: &Manifest, index: usize, dir: &Path) -> Result<(usize, usize)> {
    let path = id.path();
    let mut run = if id.session >= 54 {
        let (run, _) = corpus::saved(path.parent().unwrap(), id.run)?;
        ensure!(run.verified);
        run
    } else {
        corpus::load(&manifest.archives[index])?
    };
    run.measure_rush(&path)?;
    let mut base = if id.session >= 50 {
        ModelSnapshot::parse(&fs::read(path.join("snapshot.json"))?)?
    } else {
        ModelSnapshot::builtin()?
    };
    if base.schema < COAST_FORECAST {
        base.schema = COAST_FORECAST;
        base.rush_entry = Some(crate::control::rush::Study::ALL);
        base.physics.collection = Some(Study::CURRENT);
    }
    ensure!(base.schema == COAST_FORECAST);
    base.validate()?;
    let none = Handoff::default();
    let variants = [
        ("base", None),
        ("off", Some(none)),
        (
            "P0",
            Some(Handoff {
                contact: true,
                ..none
            }),
        ),
        (
            "P1",
            Some(Handoff {
                phase: true,
                ..none
            }),
        ),
        (
            "P2",
            Some(Handoff {
                landmarks: true,
                ..none
            }),
        ),
        (
            "P3",
            Some(Handoff {
                partial_risk: true,
                ..none
            }),
        ),
        ("all", Some(Handoff::ALL)),
    ];
    let filename = |suffix: &str| {
        crate::recording::create_output(
            &dir.join(format!("{}-{:02}-{suffix}.csv", id.session, id.run)),
        )
        .map(BufWriter::new)
    };
    let mut summary = filename("summary")?;
    let mut events = filename("events")?;
    writeln!(
        summary,
        "session,run,variant,frames,jumps,shots,catches,collections,changed_actions,changed_reasons,first_change,missing_presses,lost_catches,extra_presses,changed_releases,new_takeoff_failures,partial_risks,contact_holds,phase_support"
    )?;
    writeln!(
        events,
        "session,run,variant,frame,observed_us,action,reason,recovery,baseline,baseline_reason,latch,face,feet,cross,hook,lamp,steps,coast,assessment,ranking,partial,shot,shot_low,shot_high,wait,wait_low,wait_high,unspent,deadline_left_ms"
    )?;
    let mut reference = Trace::default();
    let mut errors = 0;
    for (name, settings) in variants {
        let mut pin = base.clone();
        if let Some(s) = settings {
            pin.schema = HANDOFF;
            pin.handoff = Some(s);
        }
        pin.validate()?;
        let mut player =
            Player::new(Policy::predictive(true), Some((Arc::new(pin), Mode::Batch))).active;
        let mut trace = Trace::default();
        let mut held = None;
        let mut pending = None;
        let (mut jumps, mut shots, mut collections) = (0, 0, 0);
        let (mut changed, mut reasons, mut lost, mut added, mut releases, mut stops) =
            (0, 0, 0, 0, 0, 0);
        let (mut risks, mut contacts, mut phases) = (0, 0, 0);
        let mut first = None;
        for (i, x) in run.inputs.iter().enumerate() {
            let d = player.step_with_face(&x.scene, x.capture, x.observed, x.focus, x.rush_face);
            if d.action.press() {
                ensure!(
                    x.focus && held.replace(i).is_none(),
                    "{} {name} duplicate or unfocused press {i}",
                    id.name()
                );
                match d.action {
                    Action::Jump => jumps += 1,
                    Action::Collect => collections += 1,
                    _ => {
                        shots += 1;
                        pending = Some(i);
                    }
                }
            }
            if d.evidence.latch
                && let Some(press) = pending.take()
            {
                trace.catches.push(press);
            }
            if d.action == Action::Release {
                ensure!(held.take().is_some());
                pending = None;
            }
            ensure!(d.action.down() == held.is_some());
            let step = Step {
                time: d.frame.t,
                release_by: d.flight.release_by,
                action: d.action,
                reason: d.reason,
                recovery: d.recovery.reason,
                latch: d.evidence.latch,
            };
            let old = reference.steps.get(i).copied().unwrap_or(step);
            let diff = step.action != old.action;
            if diff {
                first.get_or_insert(i);
                changed += 1;
                lost += usize::from(old.action.press());
                added += usize::from(step.action.press());
                releases += usize::from(old.action == Action::Release);
            }
            stops += usize::from(step.reason == "no-takeoff" && old.reason != "no-takeoff");
            reasons += usize::from(old.reason != step.reason);
            let gap = d.comparison.gap;
            let pair = gap.risk;
            if id.session == 55 {
                match (id.run, i) {
                    (1, 10422) if settings.is_some_and(|s| s.contact) => {
                        ensure!(
                            d.action == Action::Hold
                                && !step.latch
                                && step.recovery == "contact-reacquired"
                        );
                    }
                    (1, 10423) if settings.is_some_and(|s| s.contact) => {
                        ensure!(d.action == Action::Hold && step.latch);
                    }
                    (2, 7280) if settings.is_some_and(|s| s.phase) => {
                        ensure!(d.action == Action::Hold && step.recovery == "phase-marker");
                    }
                    (2, 7282) if settings.is_some_and(|s| s.phase) => {
                        ensure!(d.action == Action::Release && d.reason == "swing-release");
                    }
                    (2, 7290 | 7292) if settings.is_some_and(|s| s.partial_risk) => {
                        ensure!(
                            d.action == Action::Wait
                                && pair.is_some_and(|p| p.wait.upper < p.now.lower)
                        );
                    }
                    (2, 7294) if settings.is_some_and(|s| s.partial_risk || s.landmarks) => {
                        ensure!(d.action == Action::Transfer);
                        if settings.is_some_and(|s| s.partial_risk) {
                            ensure!(
                                gap.partial && pair.is_some_and(|p| p.now.upper < p.wait.lower)
                            );
                        }
                    }
                    _ => {}
                }
            }
            risks += usize::from(gap.partial && pair.is_some());
            contacts += usize::from(step.recovery == "contact-reacquired");
            phases += usize::from(step.recovery == "phase-marker");
            let key = id.session == 55
                && ((id.run == 1 && (10407..=10448).contains(&i))
                    || (id.run == 2 && (7234..=7306).contains(&i)));
            if key
                || diff
                || step.reason != old.reason
                || step.recovery != old.recovery
                || gap.partial
                || step.latch != old.latch
            {
                let v = |x: Option<i32>| x.map_or(String::new(), |x| x.to_string());
                let mut values = String::from(",,,,,,");
                if let Some(p) = pair {
                    for z in [p.now, p.wait] {
                        ensure!(
                            z.lower <= z.loss + 1e-10
                                && z.loss <= z.upper + 1e-10
                                && z.lower >= -1e-10
                                && z.upper <= 1. + 1e-10
                        );
                    }
                    values = format!(
                        "{:.10},{:.10},{:.10},{:.10},{:.10},{:.10},{:.10}",
                        p.now.loss,
                        p.now.lower,
                        p.now.upper,
                        p.wait.loss,
                        p.wait.lower,
                        p.wait.upper,
                        p.wait.unspent
                    );
                }
                let remaining = d
                    .flight
                    .release_by
                    .map(|u| format!("{:.3}", (u - d.frame.t) * 1000.))
                    .unwrap_or_default();
                writeln!(
                    events,
                    "{},{},{name},{i},{},{:?},{},{},{:?},{},{},{},{},{},{},{},{},{:?},{},{},{},{values},{remaining}",
                    id.session,
                    id.run,
                    x.observed,
                    d.action,
                    d.reason,
                    step.recovery,
                    old.action,
                    old.reason,
                    step.latch,
                    v(d.frame.face.map(|p| p.1)),
                    v(d.frame.feet.map(|p| p.1)),
                    v(d.frame.healing_y),
                    v(d.frame.hook.map(|p| p.0)),
                    v(d.anchor),
                    v(d.evidence.progress.map(i32::from)),
                    gap.coast,
                    gap.reason,
                    d.comparison.rank.choice,
                    gap.partial
                )?;
            }
            trace.steps.push(step);
        }
        ensure!(held.is_none(), "{} {name} stuck key", id.name());
        let misses = reference
            .catches
            .iter()
            .filter(|k| !trace.catches.contains(k))
            .count();
        writeln!(
            summary,
            "{},{},{name},{},{jumps},{shots},{},{collections},{changed},{reasons},{},{lost},{misses},{added},{releases},{stops},{risks},{contacts},{phases}",
            id.session,
            id.run,
            run.inputs.len(),
            trace.catches.len(),
            first.map_or(String::new(), |i| i.to_string())
        )?;
        errors += lost + misses + stops;
        if name == "off" {
            errors += changed + reasons;
        }
        if name != "base" {
            for &press in &reference.catches {
                let release = |t: &Trace| {
                    t.steps[press..]
                        .iter()
                        .position(|s| s.action == Action::Release)
                };
                if release(&trace) != release(&reference) {
                    // The phase repair explicitly replaces an early
                    // contradiction release with the scheduled release.
                    // Check both clocks and every intervening hold.
                    let before = press + release(&reference).unwrap();
                    let after = press + release(&trace).unwrap();
                    let old = reference.steps[before];
                    let valid = old.reason == "marker-separated"
                        && trace.steps[before].recovery == "phase-marker"
                        && after > before
                        && old.release_by.is_some_and(|due| {
                            trace.steps[before..after].iter().all(|s| {
                                s.action == Action::Hold
                                    && s.release_by == Some(due)
                                    && s.time < due
                            }) && trace.steps[after].reason == "swing-release"
                                && trace.steps[after].release_by == Some(due)
                                && trace.steps[after].time >= due
                        });
                    errors += usize::from(!valid);
                }
            }
        }
        if name == "base" {
            reference = trace;
        }
    }
    summary.flush()?;
    events.flush()?;
    eprintln!(
        "{} {} frames, {errors} regressions",
        id.name(),
        run.inputs.len()
    );
    Ok((run.inputs.len(), errors))
}
