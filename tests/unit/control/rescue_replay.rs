//! Full-scene matched comparisons. No recorded key or dispatch is an
//! input. A synthetic continuation is scored separately from replay.
use super::{Action, Decision, Policy, learning::Player, planner::window, transfer_replay::unshot};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot},
    physics::projectile::transfer::{Rescue, Study},
    vision::kind::ANCHOR,
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

const fn config(early: bool, regret: bool, partial: bool, recovery: bool) -> Rescue {
    Rescue {
        early,
        regret,
        partial,
        recovery,
    }
}
const CASES: [(&str, Rescue); 8] = [
    ("base", config(false, false, false, false)),
    ("P0", config(true, false, false, false)),
    ("P1", config(false, true, false, false)),
    ("P2", config(false, false, true, false)),
    ("P3", config(false, false, false, true)),
    ("P01", config(true, true, false, false)),
    ("P23", config(false, false, true, true)),
    ("all", Rescue::ALL),
];

fn row(w: &mut impl Write, stage: &str, i: usize, a: Decision, b: Decision) -> Result<()> {
    let c = b.comparison;
    let g = c.gap;
    let h = c.grapple;
    let r = c.rank;
    let f = b.frame;
    write!(
        w,
        "{stage},{i},{:?},{:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        a.action,
        b.action,
        a.reason,
        b.reason,
        b.anchor.unwrap_or(0),
        f.face.map_or(0, |p| p.1),
        f.feet.map_or(0, |p| p.1),
        b.evidence.progress.unwrap_or(9),
        r.reference.unwrap_or(""),
        r.choice,
        g.physical,
        h.is_some_and(|v| v.partial),
        r.uncertainty,
        a.evidence.latch,
        b.evidence.latch,
        b.evidence.blink,
        b.evidence.target.unwrap_or(0)
    )?;
    if let Some(v) = g.risk.or_else(|| h.map(|g| g.pair)) {
        let [lo, hi] = v.advantage().unwrap_or([f64::NAN; 2]);
        writeln!(
            w,
            ",{},{},{},{},{},{},{},{},{}",
            v.now.loss,
            v.now.lower,
            v.now.upper,
            v.wait.loss,
            v.wait.lower,
            v.wait.upper,
            v.wait.unspent,
            lo,
            hi
        )?;
    } else {
        writeln!(w, ",,,,,,,,,")?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires RUSH_RESCUE_MANIFEST and RUSH_RESCUE_OUT through live-48"]
fn history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_RESCUE_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 90
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 856868
    );
    let dest = std::path::PathBuf::from(std::env::var_os("RUSH_RESCUE_OUT").expect("output path"));
    std::fs::create_dir_all(&dest)?;
    let mut models = Vec::new();
    for (stage, rescue) in CASES {
        let mut model = ModelSnapshot::builtin()?;
        if stage == "base" {
            model.schema = 17;
        } else if stage != "all" {
            model.shots.as_mut().unwrap().transfer_study = Some(Study {
                rescue: Some(rescue),
                ..Study::ALL
            });
        }
        model.validate()?;
        models.push(Arc::new(model));
    }
    let mode = if std::env::var_os("RUSH_RESCUE_FROZEN").is_some() {
        Mode::Frozen
    } else {
        Mode::Online
    };
    let mut totals = [[0usize; 10]; CASES.len()];
    std::thread::scope(|scope| -> Result<()> {
        let mut handles = vec![];
        let dest = &dest;
        let models = &models;
        let archives = &manifest.archives;
        for thread in 0..5 {
            let worker = move || -> Result<_> {
                let mut counts = [[0usize; 10]; CASES.len()];
                for archive in archives.iter().rev().skip(thread).step_by(5) {
                    let id = archive.id;
                    let data = load(archive)?;
                    let mut players = models
                        .iter()
                        .map(|m| {
                            Player::new(Policy::predictive(true), Some((Arc::clone(m), mode)))
                                .active
                        })
                        .collect::<Vec<_>>();
                    let path = dest.join(format!("{}-{:02}.csv", id.session, id.run));
                    let mut out = BufWriter::new(crate::recording::create_output(&path)?);
                    writeln!(
                        out,
                        "stage,frame,before,after,old_reason,reason,x,y,feet,progress,prior,rank,physical,partial,error,old_latch,latch,blink,lamp_id,shot,lo,hi,wait,wlo,whi,expired,gain_min,gain_max"
                    )?;
                    let key = match (id.session, id.run) {
                        (48, 2) => Some(12113),
                        (48, 3) => Some(10789),
                        (41, 2) => Some(12329),
                        (42, 8) => Some(9248),
                        (47, 2) => Some(8553),
                        (47, 3) => Some(6984),
                        (34, 3) => Some(10285),
                        (38, 3) => Some(10989),
                        (46, 1) => Some(9609),
                        _ => None,
                    };
                    for (i, v) in data.inputs.iter().enumerate() {
                        let trace = key.is_some_and(|k: usize| i.abs_diff(k) <= 6);
                        if (id.session, id.run) == (48, 3) && trace {
                            let mut ctrl = players[0].clone();
                            ctrl.online.as_mut().unwrap().base = Arc::clone(models.last().unwrap());
                            let mut old = players[0].clone();
                            let a = old.step(&v.scene, v.capture, v.observed, v.focus);
                            if key == Some(i) {
                                // The unaltered run is handled separately. Remove one
                                // required observation at a time on controller clones.
                                use crate::vision::{
                                    Scene,
                                    kind::{ANCHOR, PLAYER},
                                };
                                for kind in [PLAYER, ANCHOR] {
                                    let mut negative = ctrl.clone();
                                    let marks = v
                                        .scene
                                        .objects()
                                        .iter()
                                        .filter(|m| m.kind != kind)
                                        .copied()
                                        .collect::<Vec<_>>();
                                    let missing = Scene::fixture(&marks);
                                    let test =
                                        negative.step(&missing, v.capture, v.observed, v.focus);
                                    ensure!(!test.action.press() && !test.frame.grounded());
                                }
                                let mut spent = ctrl.clone();
                                spent.flight.attempted = true;
                                ensure!(
                                    !spent
                                        .step(&v.scene, v.capture, v.observed, v.focus)
                                        .action
                                        .press()
                                );
                                let mut no_jump = ctrl.clone();
                                no_jump.flight.jump_pressed = None;
                                ensure!(
                                    !no_jump
                                        .step(&v.scene, v.capture, v.observed, v.focus)
                                        .action
                                        .press()
                                );
                            }
                            let b = ctrl.step(&v.scene, v.capture, v.observed, v.focus);
                            if (10789..=10794).contains(&i) {
                                let g = b.comparison.grapple.expect("missing partial-pose risk");
                                ensure!(g.partial && b.frame.feet.is_none() && !b.frame.grounded());
                                for v in [g.pair.now, g.pair.wait] {
                                    ensure!(
                                        0. <= v.lower
                                            && v.lower <= v.loss
                                            && v.loss <= v.upper
                                            && v.upper <= 1.
                                    );
                                }
                            }
                            row(&mut out, "prefix", i, a, b)?;
                        }
                        let mut original = None;
                        for (j, player) in players.iter_mut().enumerate() {
                            let stage = CASES[j].0;
                            let probe =
                                stage == "all" && key == Some(i) && (id.session, id.run) == (48, 2);
                            if probe {
                                window::begin_window();
                            }
                            let b = player.step(&v.scene, v.capture, v.observed, v.focus);
                            let a = *original.get_or_insert(b);
                            if stage == "all" && a.action != b.action {
                                ensure!(
                                    id.session == 48
                                        && matches!(
                                            (id.run, i),
                                            (2, 12113..=12125) | (3, 10789..=10793)
                                        ),
                                    "unexpected action change {} at {i}",
                                    id.name()
                                );
                                if a.action.press() || b.action.press() {
                                    ensure!(matches!(
                                        (id.run, i, a.action, b.action),
                                        (2, 12113, Action::Transfer, Action::Wait)
                                            | (3, 10789, Action::Wait, Action::Grapple)
                                    ));
                                }
                            }
                            if probe {
                                ensure!(
                                    b.action == Action::Wait
                                        && b.comparison.rank.choice == "risk-wait"
                                );
                                let future = &data.inputs[i..=i + 5];
                                let speed = b.evidence.learned.unwrap().speed;
                                let steps: Vec<_> = future
                                    .iter()
                                    .map(|u| {
                                        let x = u.scene.find(ANCHOR).unwrap().center().0;
                                        (f64::from(b.anchor.unwrap() - x) * 60. / speed).round()
                                            as usize
                                    })
                                    .collect();
                                let projected = window::take_window(&steps)?;
                                let mut trace = BufWriter::new(crate::recording::create_output(
                                    &dest.join("projection.csv"),
                                )?);
                                writeln!(
                                    trace,
                                    "frame,ticks,face,feet,shot,lo,hi,wait,wlo,whi,expired"
                                )?;
                                let mut branches = [player.clone(), player.clone(), player.clone()];
                                let mut fired = [None; 3];
                                for (k, (face, feet, p)) in projected.into_iter().enumerate() {
                                    let obs = &future[k];
                                    writeln!(
                                        trace,
                                        "{},{},{face},{feet},{},{},{},{},{},{},{}",
                                        i + k,
                                        steps[k],
                                        p.now.loss,
                                        p.now.lower,
                                        p.now.upper,
                                        p.wait.loss,
                                        p.wait.lower,
                                        p.wait.upper,
                                        p.wait.unspent
                                    )?;
                                    for (z, branch) in branches.iter_mut().enumerate() {
                                        if fired[z].is_some() {
                                            continue;
                                        }
                                        let pose = crate::physics::descent::early_release(
                                            b.frame.face.unwrap().1.into(),
                                            b.frame.feet.unwrap().1.into(),
                                            steps[k],
                                            z as f64 - 1.,
                                        );
                                        let d = if k == 0 {
                                            b
                                        } else {
                                            branch.step(
                                                &unshot(&obs.scene, &v.scene, pose.face, pose.feet),
                                                obs.capture,
                                                obs.observed,
                                                obs.focus,
                                            )
                                        };
                                        row(&mut out, ["low", "center", "high"][z], i + k, b, d)?;
                                        if d.action == Action::Transfer {
                                            fired[z] = Some(i + k);
                                        }
                                    }
                                }
                                trace.flush()?;
                                eprintln!("projected fires {fired:?}");
                                ensure!(
                                    fired == [Some(12116); 3],
                                    "unexpected conditional transfer timing"
                                );
                            }
                            let c = &mut counts[j];
                            c[0] += 1;
                            c[1] += usize::from(b.action == Action::Jump);
                            c[2] += usize::from(b.action == Action::Grapple);
                            c[3] += usize::from(b.action == Action::Transfer);
                            c[4] += usize::from(a.action != b.action && a.action.press());
                            c[5] += usize::from(a.action != b.action && b.action.press());
                            c[6] += usize::from(a.evidence.latch && !b.evidence.latch);
                            c[7] += usize::from(a.action != b.action);
                            c[8] += usize::from(b.comparison.grapple.is_some_and(|v| v.partial));
                            c[9] += usize::from(b.comparison.gap.physical);
                            if a.action != b.action
                                || key == Some(i)
                                || (stage == "all"
                                    && (trace
                                        || a.action.press()
                                        || b.comparison.grapple.is_some_and(|v| v.partial)
                                        || a.evidence.latch != b.evidence.latch))
                            {
                                row(&mut out, stage, i, a, b)?;
                            }
                        }
                    }
                    out.flush()?;
                }
                Ok(counts)
            };
            handles.push(scope.spawn(worker));
        }
        for h in handles {
            for (dst, orig) in totals.iter_mut().zip(h.join().unwrap()?) {
                for (u, v) in dst.iter_mut().zip(orig) {
                    *u += v;
                }
            }
        }
        Ok(())
    })?;
    let current = totals.last().unwrap();
    ensure!(current[1] == totals[0][1] && current[4..7] == [1, 1, 0]);
    for ((name, _), c) in CASES.into_iter().zip(totals) {
        eprintln!(
            "{name} frames jumps grapples transfers displaced added lost_latches changed partial physical {c:?}"
        );
    }
    Ok(())
}
