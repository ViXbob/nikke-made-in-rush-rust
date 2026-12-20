//! Full-history comparison. Re-run the original no-press prefix to
//! inspect hypothetical launches after the new policy spends the hook.
use super::{Action, Decision, Policy, learning::Player};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot},
    physics::projectile::probability::GrapplePolicy,
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

fn log(w: &mut impl Write, stage: &str, i: usize, a: &Decision, b: &Decision) -> Result<()> {
    let f = b.frame;
    let r = b.comparison.rank;
    let mut values = [-1.; 14];
    if let Some(g) = b.comparison.grapple {
        let p = g.pair;
        let gain = p.advantage().unwrap();
        values = [
            g.floor as f64,
            g.hit,
            g.timely,
            g.contact,
            p.now.loss,
            p.now.lower,
            p.now.upper,
            p.wait.loss,
            p.wait.lower,
            p.wait.upper,
            p.wait.unspent,
            p.now.unknown,
            gain[0],
            gain[1],
        ];
    }
    write!(
        w,
        "{stage},{i},{:?},{:?},{},{},{},{},{},{},{},{},{},{},{},{}",
        a.action,
        b.action,
        a.reason,
        b.reason,
        b.anchor.unwrap_or(0),
        f.face.map_or(0, |p| p.1),
        f.feet.map_or(0, |p| p.1),
        b.evidence.learned.map_or(0., |m| m.speed),
        b.evidence.target_samples,
        b.evidence.progress.unwrap_or(9),
        r.choice,
        r.uncertainty,
        a.evidence.latch,
        b.evidence.latch
    )?;
    for x in values {
        write!(w, ",{x:.9}")?;
    }
    writeln!(w)?;
    Ok(())
}

#[test]
#[ignore = "Set RUSH_GRAPPLE_MANIFEST and RUSH_GRAPPLE_OUT for the full 84 run study"]
fn history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_GRAPPLE_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 84
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 791710,
        "expected full history through live-46"
    );
    let output =
        std::path::PathBuf::from(std::env::var_os("RUSH_GRAPPLE_OUT").expect("output directory"));
    std::fs::create_dir_all(&output)?;
    use GrapplePolicy::*;
    let stages = [
        ("base", None),
        ("A", Some(Vertical)),
        ("B", Some(Descent)),
        ("C", Some(Projectile)),
        ("D", Some(Ranked)),
        ("E", Some(Full)),
    ];
    let mut models = Vec::new();
    for (_, mode) in stages {
        let mut model = ModelSnapshot::builtin()?;
        model.schema = if mode.is_some() { 16 } else { 15 };
        model.shots.as_mut().unwrap().grapple = mode;
        model.validate()?;
        models.push(Arc::new(model));
    }
    let mut totals = [[0usize; 8]; 6];
    std::thread::scope(|scope| -> Result<()> {
        let mut handles = vec![];
        let output = &output;
        let models = &models;
        let archives = &manifest.archives;
        for thread in 0..5 {
            let worker = move || -> Result<_> {
                let mut counts = [[0usize; 8]; 6];
                for archive in archives.iter().rev().skip(thread).step_by(5) {
                    let id = archive.id;
                    let data = load(archive)?;
                    let mut players = models
                        .iter()
                        .map(|m| {
                            Player::new(
                                Policy::predictive(true),
                                Some((Arc::clone(m), Mode::Online)),
                            )
                            .active
                        })
                        .collect::<Vec<_>>();
                    let path = output.join(format!("{}-{:02}.csv", id.session, id.run));
                    let mut out = BufWriter::new(crate::recording::create_output(&path)?);
                    writeln!(
                        out,
                        "stage,frame,before,after,old_reason,reason,x,y,feet,speed,samples,progress,rank,error,old_latch,latch,floor,hit,timely,contact,shot,lo,hi,wait,wlo,whi,expired,unknown,gain_min,gain_max"
                    )?;
                    for (i, v) in data.inputs.iter().enumerate() {
                        if (id.session, id.run) == (46, 1) && (9605..=9612).contains(&i) {
                            let mut reference = players[0].clone();
                            let mut alternate = reference.clone();
                            alternate.online.as_mut().unwrap().base = Arc::clone(&models[5]);
                            let a = reference.step(&v.scene, v.capture, v.observed, v.focus);
                            let b = alternate.step(&v.scene, v.capture, v.observed, v.focus);
                            let g = b.comparison.grapple.expect("unpriced descent");
                            ensure!(0. <= g.timely && g.timely <= g.hit && g.hit <= 1.);
                            for action in [g.pair.now, g.pair.wait] {
                                ensure!(
                                    0. <= action.lower
                                        && action.lower <= action.loss
                                        && action.loss <= action.upper
                                        && action.upper <= 1.
                                );
                            }
                            log(&mut out, "prefix", i, &a, &b)?;
                        }
                        let mut original = None;
                        for (j, player) in players.iter_mut().enumerate() {
                            let b = player.step(&v.scene, v.capture, v.observed, v.focus);
                            let a = *original.get_or_insert(b);
                            let c = &mut counts[j];
                            c[0] += 1;
                            c[1] += usize::from(b.action == Action::Jump);
                            c[2] +=
                                usize::from(matches!(b.action, Action::Transfer | Action::Grapple));
                            c[3] += usize::from(a.action != b.action && a.action.press());
                            c[4] += usize::from(a.action != b.action && b.action.press());
                            c[5] += usize::from(a.evidence.latch && !b.evidence.latch);
                            c[6] += usize::from(b.comparison.grapple.is_some());
                            c[7] += usize::from(a.action != b.action);
                            if a.action != b.action
                                || j == 5
                                    && (a.action.press()
                                        || b.comparison.grapple.is_some()
                                        || a.evidence.latch != b.evidence.latch)
                            {
                                log(&mut out, stages[j].0, i, &a, &b)?;
                            }
                            if j == 5 {
                                match (id.session, id.run, i) {
                                    (46, 1, 9609) => ensure!(
                                        a.action == Action::Wait
                                            && b.action == Action::Grapple
                                            && b.reason == "risk-grapple"
                                    ),
                                    (46, 2, 10387) => {
                                        ensure!(a.action == Action::Grapple && a.action == b.action)
                                    }
                                    (46, 2, 10396) => ensure!(b.action == Action::Hold),
                                    _ => {}
                                }
                            }
                        }
                    }
                    out.flush()?;
                }
                Ok(counts)
            };
            handles.push(scope.spawn(worker));
        }
        for handle in handles {
            let counts = handle.join().unwrap()?;
            for (dst, row) in totals.iter_mut().zip(counts) {
                for (n, k) in dst.iter_mut().zip(row) {
                    *n += k;
                }
            }
        }
        Ok(())
    })?;
    for ((name, _), c) in stages.into_iter().zip(totals) {
        eprintln!("{name} frames jumps shots displaced added lost_latches evaluated changed {c:?}");
    }
    ensure!(
        totals[5][3] == 0
            && totals[5][4] == 1
            && totals[5][5] == 0
            && totals[1..5].iter().all(|v| v[7] == 0),
        "displaced historical actions"
    );
    Ok(())
}
