//! Same scenes, focus, Rush measurements and clocks on both sides.
//! No key observations are passed to either policy.
use super::corpus::{self, Id, Manifest};
use crate::{
    control::{Action, Policy, learning::Player},
    model::{COAST_FORECAST, CONDITIONAL, FREE_HEIGHT, Mode, ModelSnapshot, RUSH_ENTRY, STOPPING},
    physics::{
        Prediction,
        collection::{Study, trajectory::Projection},
    },
};
use anyhow::{Result, ensure};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

#[test]
#[ignore = "RUSH_PICKUP_DIR contains the live-23..53 history and receives per-run reports"]
fn paired_history() -> Result<()> {
    history("RUSH_PICKUP_DIR", CONDITIONAL)
}

#[test]
#[ignore = "RUSH_STOPPING_DIR contains the live-23..53 history and receives per-run reports"]
fn stopping_history() -> Result<()> {
    history("RUSH_STOPPING_DIR", STOPPING)
}

#[test]
#[ignore = "RUSH_HEIGHT_DIR contains the live-23..53 history and receives per-run reports"]
fn height_history() -> Result<()> {
    history("RUSH_HEIGHT_DIR", FREE_HEIGHT)
}

#[test]
#[ignore = "RUSH_FORECAST_DIR contains the live-23..53 history and receives per-run reports"]
fn forecast_history() -> Result<()> {
    history("RUSH_FORECAST_DIR", COAST_FORECAST)
}

struct Coast {
    frame: usize,
    step: usize,
    face: i32,
    drop: f64,
    pose: i32,
    feet: i32,
    margin: f64,
    curve: Prediction,
    elapsed: f64,
}

fn history(key: &str, schema: u32) -> Result<()> {
    let Some(path) = std::env::var_os(key) else {
        return Ok(());
    };
    let dir = Path::new(&path);
    let manifest = Manifest::read(&dir.join("history.json"))?;
    ensure!(
        manifest.archives.len() == 100
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 980205
    );
    // live-54 was stopped after five games. The sixth startup has no game.
    // Read each completed archive with the saved-attempt clock and HUD checks.
    let ids = manifest
        .archives
        .iter()
        .map(|a| a.id)
        .chain((1..=5).map(|run| Id { session: 54, run }))
        .collect::<Vec<_>>();
    let report = dir.join("paired");
    fs::create_dir(&report)?;
    if schema == FREE_HEIGHT {
        fs::create_dir(report.join("pose"))?;
    }
    std::thread::scope(|scope| {
        let jobs = (0..4)
            .map(|worker| {
                let ids = &ids;
                let manifest = &manifest;
                let report = &report;
                scope.spawn(move || -> Result<()> {
                    for i in (worker..ids.len()).step_by(4).rev() {
                        compare(ids[i], manifest, i, report, schema)?;
                    }
                    Ok(())
                })
            })
            .collect::<Vec<_>>();
        for job in jobs {
            job.join().unwrap()?;
        }
        Ok::<_, anyhow::Error>(())
    })?;
    Ok(())
}

fn compare(id: Id, manifest: &Manifest, index: usize, report: &Path, schema: u32) -> Result<()> {
    let path = id.path();
    let mut run = if id.session == 54 {
        let (run, _) = corpus::saved(path.parent().unwrap(), id.run)?;
        ensure!(run.verified);
        run
    } else {
        corpus::load(&manifest.archives[index])?
    };
    run.measure_rush(&path)?;
    let study = |version| match version {
        RUSH_ENTRY => Study::TIMED,
        FREE_HEIGHT => Study::HEIGHT,
        COAST_FORECAST => Study::CURRENT,
        _ => Study::FIXED_HEIGHT,
    };
    let mut next = if id.session >= 50 {
        let mut model = ModelSnapshot::parse(&fs::read(path.join("snapshot.json"))?)?;
        ensure!((crate::model::MARGINAL..=RUSH_ENTRY).contains(&model.schema));
        model.rush_entry = Some(crate::control::rush::Study::ALL);
        model.schema = schema;
        model.physics.collection = Some(study(schema));
        model
    } else {
        ModelSnapshot::builtin()?
    };
    next.enable_collection()?;
    next.schema = schema;
    next.handoff = None;
    next.physics.collection = Some(study(schema));
    if schema == COAST_FORECAST {
        next.physics.collection.as_mut().unwrap().projection =
            Some(match std::env::var("RUSH_PROJECTION").as_deref() {
                Ok("geometry") => Projection::Geometry,
                Ok("mean") => Projection::Mean,
                Ok("distribution") | Err(_) => Projection::Distribution,
                Ok(_) => anyhow::bail!("unknown RUSH_PROJECTION"),
            });
    }
    next.validate()?;
    let mut old = next.clone();
    old.schema = schema - 1;
    old.physics.collection = Some(study(old.schema));
    old.validate()?;
    let mut players = [old, next]
        .map(|m| Player::new(Policy::predictive(true), Some((Arc::new(m), Mode::Batch))).active);
    let mut file = BufWriter::new(crate::recording::create_output(
        &report.join(format!("{}-{:02}.csv", id.session, id.run)),
    )?);
    writeln!(
        file,
        "frame,version,action,reason,swing,shot,wait,heal,fragment,shield,magnet,coins,ticks,margin_ms,wait_one,wait_expected,wait_probability,face_y"
    )?;
    let mut owners = [None; 2];
    let mut pickups = [Vec::new(), Vec::new()];
    let mut pending = false;
    let (mut jumps, mut shots, mut catches, mut changed) = (0, 0, 0, 0);
    let mut first = None;
    let mut poses = if schema == FREE_HEIGHT {
        let mut out = BufWriter::new(crate::recording::create_output(
            &report
                .join("pose")
                .join(format!("{}-{:02}.csv", id.session, id.run)),
        )?);
        writeln!(out, "frame,step,face,drop,pose,feet,margin,curve,actual")?;
        Some(out)
    } else {
        None
    };
    let mut previous = None;
    let mut starts: Vec<Coast> = vec![];
    let mut pressed = false;
    for (frame, x) in run.inputs.iter().enumerate() {
        let mut protected = [Action::Wait; 2];
        let [a, b] = players
            .each_mut()
            .map(|c| c.step_with_face(&x.scene, x.capture, x.observed, x.focus, x.rush_face));
        // Score only uninterrupted coasts. A key edge at this observation
        // can affect later frames, never the image already presented.
        if let Some(out) = poses.as_mut() {
            if let (Some((fx, face)), Some((tx, feet)), Some(advance @ 1..)) =
                (b.frame.face, b.frame.feet, b.evidence.progress)
            {
                for Coast {
                    frame: i,
                    step,
                    face: y,
                    drop: dy,
                    pose,
                    feet: foot,
                    margin,
                    curve,
                    elapsed,
                } in &mut starts
                {
                    *step += usize::from(advance);
                    let t = *step as f64 / 60.;
                    if t + 3. / 60. <= *margin {
                        let projected =
                            *y as f64 + curve.feet_y(*elapsed + t) - curve.feet_y(*elapsed);
                        writeln!(
                            out,
                            "{i},{step},{y},{dy},{pose},{foot},{margin},{projected},{face}"
                        )?;
                    }
                }
                starts.retain(|s| (s.step + 3) as f64 / 60. < s.margin);
                if let (Some(r), Some(prev), Some((curve, origin))) =
                    (b.comparison.collection, previous, players[1].pickup_curve())
                {
                    let drop = f64::from(face - prev) / f64::from(advance);
                    starts.push(Coast {
                        frame,
                        step: 0,
                        face,
                        drop,
                        pose: fx - tx,
                        feet,
                        margin: r.earliest,
                        curve,
                        elapsed: b.frame.t - origin,
                    });
                }
            } else if b.evidence.progress != Some(0) {
                starts.clear();
            }
            previous = b.frame.face.map(|p| p.1);
            if let Some(edge) = run.edges[frame] {
                pressed = !matches!(edge, corpus::Edge::Up(_));
                starts.clear();
            }
            if pressed || !x.focus || b.frame.grounded() || b.rush {
                starts.clear();
            }
        }
        for (k, d) in [a, b].iter().enumerate() {
            if d.action.press() {
                ensure!(x.focus && owners[k].replace(d.action).is_none());
            }
            if d.action == Action::Collect {
                ensure!(d.landing.is_some_and(|(_, clear)| clear) && !d.rush && d.anchor.is_none());
                pickups[k].push(d.flight.latched.unwrap());
            }
            if owners[k] != Some(Action::Collect) {
                protected[k] = d.action;
            }
            if d.action == Action::Release {
                ensure!(owners[k].take().is_some());
            }
            ensure!(d.action.down() == owners[k].is_some());
            if let Some(r) = d.comparison.collection {
                ensure!(r.total().is_finite() && r.wait.is_finite());
                ensure!((0. ..=1. + 1e-12).contains(&r.wait_probability));
                ensure!((3..=9).contains(&r.ticks) && r.ticks as f64 / 60. <= r.earliest);
                ensure!(r.fire == (d.action == Action::Collect));
                writeln!(
                    file,
                    "{frame},{k},{:?},{},{:.6},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{:.3},{:.3},{:.3},{:.6},{}",
                    d.action,
                    d.reason,
                    d.flight.latched.unwrap(),
                    r.total(),
                    r.wait,
                    r.heal,
                    r.fragment,
                    r.shield,
                    r.magnet,
                    r.coins,
                    r.ticks,
                    r.earliest * 1000.,
                    r.wait_one,
                    r.wait_expected,
                    r.wait_probability,
                    d.frame.face.unwrap().1
                )?;
            }
        }
        ensure!(
            protected[0] == protected[1],
            "{} {frame} {:?} vs {:?}",
            id.name(),
            a.action,
            b.action
        );
        if a.action != b.action {
            first.get_or_insert(frame);
            changed += 1;
        }
        if a.action == Action::Jump {
            jumps += 1;
        }
        if matches!(a.action, Action::Grapple | Action::Transfer) {
            shots += 1;
            pending = true;
        }
        if pending {
            ensure!(
                a.evidence.latch == b.evidence.latch,
                "{} latch {frame}",
                id.name()
            );
            if a.evidence.latch {
                catches += 1;
                pending = false;
            }
            if a.action == Action::Release {
                pending = false;
            }
        }
        ensure!((a.reason == "no-takeoff") == (b.reason == "no-takeoff"));
    }
    ensure!(owners == [None, None]);
    ensure!(
        pickups[0].iter().all(|s| pickups[1].contains(s)),
        "lost pickup swing in {}",
        id.name()
    );
    file.flush()?;
    if let Some(mut out) = poses {
        out.flush()?;
    }
    eprintln!(
        "paired,{},{},{},{jumps},{shots},{catches},{changed},{}",
        id.session,
        id.run,
        run.inputs.len(),
        first.map_or(String::new(), |n| n.to_string())
    );
    Ok(())
}
