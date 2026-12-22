//! Replay the same complete scenes through the incumbent and all four
//! Rush changes. Event labels are used only after policy execution.
use super::{Action, Policy, learning::Player, rush::Study};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot, TIMED_COLLECTION},
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy)]
struct Step {
    action: Action,
    reason: &'static str,
    latch: bool,
    face: bool,
}

#[test]
#[ignore = "Set RUSH_ENTRY_MANIFEST and RUSH_ENTRY_OUT for live-23 through live-52"]
fn opening_history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_ENTRY_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 97
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 945055,
        "expected the full 97-run history"
    );
    let dest = std::env::var_os("RUSH_ENTRY_OUT").expect("new report directory");
    let report = |name: &str| {
        crate::recording::create_output(&Path::new(&dest).join(name)).map(BufWriter::new)
    };
    let mut events = report("rush-events.csv")?;
    let mut summary = report("rush-checks.csv")?;
    let mut changes = report("rush-changes.csv")?;
    writeln!(
        events,
        "session,run,event,variant,entry,end,first_jump,gauge,delay_ms,jumps,first_grapple,reason,face_recoveries"
    )?;
    writeln!(
        summary,
        "session,run,variant,frames,events,jumps,shots,confirmed,collections,changed_actions,changed_shots,lost_confirmations,stop_changes,unrelated_changes"
    )?;
    writeln!(
        changes,
        "session,run,variant,frame,gauge,prior,prior_reason,action,reason"
    )?;
    let mut model = ModelSnapshot::builtin()?;
    model.enable_collection()?;
    model.handoff = None;
    model.schema = crate::model::RUSH_ENTRY;
    model.physics.collection = Some(crate::physics::collection::Study::TIMED);
    let none = Study::default();
    let variants = [
        ("baseline", None),
        ("off", Some(none)),
        (
            "P0",
            Some(Study {
                entry: true,
                ..none
            }),
        ),
        ("P1", Some(Study { lane: true, ..none })),
        ("P2", Some(Study { face: true, ..none })),
        (
            "P3",
            Some(Study {
                guard: true,
                ..none
            }),
        ),
        ("all", Some(Study::ALL)),
    ]
    .map(|(name, option)| {
        let mut m = model.clone();
        if option.is_none() {
            m.schema = TIMED_COLLECTION;
        }
        m.rush_entry = option;
        (name, Arc::new(m))
    });
    let mut event_count = 0;
    let mut failures = Vec::new();
    for archive in &manifest.archives {
        let id = archive.id;
        let mut run = load(archive)?;
        run.measure_rush(&id.path())?;
        let mut spans = Vec::new();
        let mut i = 0;
        while i < run.inputs.len() {
            if run.inputs[i].scene.rush <= 0 {
                i += 1;
                continue;
            }
            let start = i;
            while i < run.inputs.len() && run.inputs[i].scene.rush > 0 {
                i += 1;
            }
            if run.inputs[i - 1].observed - run.inputs[start].observed >= 5_000_000 {
                spans.push(start..i);
            }
        }
        event_count += spans.len();
        let mut reference: Vec<Step> = vec![];
        let mut old_catches = Vec::new();
        for (name, m) in &variants {
            m.validate()?;
            let mut player = Player::new(
                Policy::predictive(true),
                Some((Arc::clone(m), Mode::Online)),
            );
            let mut held = None;
            let mut caught = Vec::new();
            let mut pending = None;
            let mut nshots = 0;
            let mut steps = Vec::with_capacity(run.inputs.len());
            for (i, f) in run.inputs.iter().enumerate() {
                let (d, _) =
                    player.step_with_face(&f.scene, f.capture, f.observed, f.focus, f.rush_face);
                if d.action.press() {
                    ensure!(
                        held.replace(d.action).is_none() && f.focus,
                        "{} {name}: duplicate or unfocused press at {i}",
                        id.name()
                    );
                    if matches!(d.action, Action::Grapple | Action::Transfer) {
                        pending = Some(i);
                        nshots += 1;
                    }
                }
                if d.evidence.latch
                    && let Some(index) = pending.take()
                {
                    caught.push(index);
                }
                if d.action == Action::Release {
                    ensure!(held.take().is_some(), "unowned release at {i}");
                    pending = None;
                }
                ensure!(d.action.down() == held.is_some(), "unbalanced hold at {i}");
                steps.push(Step {
                    action: d.action,
                    reason: d.reason,
                    latch: d.evidence.latch,
                    face: d.rush_face,
                });
            }
            ensure!(held.is_none(), "input held at end of {}", id.name());
            if *name == "baseline" {
                reference = steps.clone();
                old_catches = caught.clone();
            }
            let mut changed = 0;
            let mut other = 0;
            let mut shots = 0;
            let mut stops = 0;
            for (i, (a, b)) in reference.iter().zip(&steps).enumerate() {
                let stop = |v: &Step| {
                    matches!(
                        v.reason,
                        "stationary"
                            | "stale"
                            | "no-takeoff"
                            | "unknown-screen"
                            | "focus"
                            | "result"
                    )
                };
                stops += usize::from(stop(a) != stop(b));
                if a.action != b.action {
                    changed += 1;
                    let important =
                        |x| matches!(x, Action::Grapple | Action::Transfer | Action::Collect);
                    shots += usize::from(important(a.action) || important(b.action));
                    if !spans.iter().any(|s| s.contains(&i)) {
                        other += 1;
                    }
                    writeln!(
                        changes,
                        "{},{},{name},{i},{},{:?},{},{:?},{}",
                        id.session,
                        id.run,
                        run.inputs[i].scene.rush,
                        a.action,
                        a.reason,
                        b.action,
                        b.reason
                    )?;
                }
            }
            let lost = old_catches
                .iter()
                .filter(|i| caught.binary_search(i).is_err())
                .count();
            let count = |action| steps.iter().filter(|s| s.action == action).count();
            writeln!(
                summary,
                "{},{},{name},{},{},{},{nshots},{},{},{changed},{shots},{lost},{stops},{other}",
                id.session,
                id.run,
                steps.len(),
                spans.len(),
                count(Action::Jump),
                caught.len(),
                count(Action::Collect)
            )?;
            if shots + lost + stops + other != 0
                || (*name == "off"
                    && (changed != 0
                        || reference
                            .iter()
                            .zip(&steps)
                            .any(|(a, b)| a.reason != b.reason || a.latch != b.latch)))
            {
                failures.push(format!(
                    "{} {name} shots={shots} lost={lost} stop={stops} outside={other}",
                    id.name()
                ));
            }
            for (index, span) in spans.iter().enumerate() {
                let start = span.start;
                let end = span.end;
                let jumps = |v: &[Step]| {
                    span.clone()
                        .filter(|&j| v[j].action == Action::Jump)
                        .collect::<Vec<_>>()
                };
                let old = jumps(&reference);
                let new = jumps(&steps);
                let jump = new.first().copied();
                let shot = span.clone().find(|&j| steps[j].action == Action::Grapple);
                let gauge = |j: usize| run.inputs[j].scene.rush;
                let delay = jump
                    .map(|j| (run.inputs[j].observed - run.inputs[start].observed) as f64 / 1000.);
                let field = |o: Option<usize>| o.map(|j| j.to_string()).unwrap_or_default();
                let reason = jump.map_or("", |j| steps[j].reason);
                let faces = steps[start..end].iter().filter(|s| s.face).count();
                writeln!(
                    events,
                    "{},{},{},{name},{start},{end},{},{},{},{},{},{reason},{faces}",
                    id.session,
                    id.run,
                    index + 1,
                    field(jump),
                    jump.map(gauge).map(|x| x.to_string()).unwrap_or_default(),
                    delay.map(|x| format!("{x:.3}")).unwrap_or_default(),
                    new.len(),
                    field(shot)
                )?;
                if new.len() < old.len()
                    || new.len() > old.len().max(1)
                    || old
                        .first()
                        .is_some_and(|&j| gauge(j) >= 99 && jump != Some(j))
                    || (*name == "all"
                        && ((id.session == 51 && id.run == 1)
                            || (id.session == 52 && id.run == 1 && index == 0))
                        && jump.is_none_or(|j| gauge(j) < 99))
                {
                    failures.push(format!(
                        "{} {name} event {} {old:?} -> {new:?}",
                        id.name(),
                        index + 1
                    ));
                }
            }
        }
    }
    events.flush()?;
    summary.flush()?;
    changes.flush()?;
    ensure!(
        event_count == 146,
        "expected 146 sustained Rush events, got {event_count}"
    );
    ensure!(failures.is_empty(), "regressions: {failures:?}");
    eprintln!("97 attempts, {event_count} Rush entries per variant");
    Ok(())
}
