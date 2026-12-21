//! Independent controllers on complete, clock-checked scenes. Never
//! feed the dispatch log to a controller, even after policies diverge.
use super::{Action, Decision, Policy, learning::Player, planner::window};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot},
    physics::projectile::transfer::Study,
    vision::{
        Scene,
        kind::{ANCHOR, FEET, HOOK, PLAYER},
    },
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

const VARIANTS: [(&str, Study); 8] = [
    ("base", switches(false, false, false, false)),
    ("P0", switches(true, false, false, false)),
    ("P1", switches(false, true, false, false)),
    ("P2", switches(false, false, true, false)),
    ("P3", switches(false, false, false, true)),
    ("P01", switches(true, true, false, false)),
    ("P012", switches(true, true, true, false)),
    ("all", Study::ALL),
];
const fn switches(geometry: bool, contact: bool, descent: bool, opportunities: bool) -> Study {
    Study {
        rescue: None,
        geometry,
        contact,
        descent,
        opportunities,
    }
}

fn row(out: &mut impl Write, stage: &str, i: usize, a: &Decision, b: &Decision) -> Result<()> {
    let c = b.comparison;
    let g = c.gap;
    write!(
        out,
        "{stage},{i},{:?},{:?},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        a.action,
        b.action,
        a.reason,
        b.reason,
        b.anchor.unwrap_or(0),
        b.frame.face.map_or(0, |x| x.1),
        b.frame.feet.map_or(0, |x| x.1),
        b.evidence.progress.unwrap_or(9),
        c.rank.reference.unwrap_or(""),
        c.rank.choice,
        g.physical,
        g.now.intercept,
        c.rank.uncertainty,
        a.evidence.latch,
        b.evidence.latch
    )?;
    if let Some(v) = g.risk {
        writeln!(
            out,
            ",{},{},{},{},{},{},{}",
            v.now.loss,
            v.now.lower,
            v.now.upper,
            v.wait.loss,
            v.wait.lower,
            v.wait.upper,
            v.wait.unspent
        )?;
    } else {
        writeln!(out, ",,,,,,,")?;
    }
    Ok(())
}

// Isolate the action-dependent marks for a separate, synthetic test of
// the first executable press. Preserve the measured lamp and clocks.
pub(super) fn unshot(scene: &Scene, key: &Scene, face: f64, feet: f64) -> Scene {
    let mut marks = scene
        .objects()
        .iter()
        .copied()
        .filter(|m| m.kind != HOOK)
        .collect::<Vec<_>>();
    for mark in &mut marks {
        let y = match mark.kind {
            PLAYER => face,
            FEET => feet,
            _ => continue,
        };
        *mark = key.find(mark.kind).unwrap();
        let dy = y.round() as i32 - mark.center().1;
        mark.top += dy;
        mark.bottom += dy;
    }
    let mut out = Scene::fixture(&marks);
    out.hp = scene.hp;
    out.rush = scene.rush;
    out.fragments = scene.fragments;
    out.metres = scene.metres;
    out.gold = scene.gold;
    out.silver = scene.silver;
    out.edge = scene.edge;
    out
}

#[test]
#[ignore = "Set RUSH_TRANSFER_MANIFEST and RUSH_TRANSFER_OUT for live-23..47"]
fn history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_TRANSFER_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 87
            && manifest.archives.iter().map(|v| v.frames).sum::<usize>() == 821303
    );
    let dest =
        std::path::PathBuf::from(std::env::var_os("RUSH_TRANSFER_OUT").expect("output path"));
    std::fs::create_dir_all(&dest)?;
    let mut models = Vec::new();
    for (name, study) in VARIANTS {
        let mut m = ModelSnapshot::builtin()?;
        m.schema = 17;
        if name == "base" {
            m.schema = 16;
        } else if name != "all" {
            m.shots.as_mut().unwrap().transfer_study = Some(study);
        }
        m.validate()?;
        models.push(Arc::new(m));
    }
    let mode = if std::env::var_os("RUSH_TRANSFER_FROZEN").is_some() {
        Mode::Frozen
    } else {
        Mode::Online
    };
    let mut totals = [[0usize; 9]; VARIANTS.len()];
    std::thread::scope(|scope| -> Result<()> {
        let mut handles = vec![];
        let dest = &dest;
        let models = &models;
        let archives = &manifest.archives;
        for thread in 0..5 {
            let worker = move || -> Result<_> {
                let mut counts = [[0usize; 9]; VARIANTS.len()];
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
                        "stage,frame,before,after,old_reason,reason,x,y,feet,progress,prior,rank,physical,intercept,error,old_latch,latch,shot,lo,hi,wait,wlo,whi,expired"
                    )?;
                    let key = match (id.session, id.run) {
                        (47, 2) => Some(8553),
                        (47, 3) => Some(6984),
                        (25, 2) => Some(8191),
                        (33, 1) => Some(8553),
                        _ => None,
                    };
                    for (i, v) in data.inputs.iter().enumerate() {
                        let mut original = None;
                        for (j, player) in players.iter_mut().enumerate() {
                            let stage = VARIANTS[j].0;
                            let probe = stage == "all" && key == Some(i) && id.session == 47;
                            if probe {
                                window::begin_window();
                            }
                            let b = player.step(&v.scene, v.capture, v.observed, v.focus);
                            let a = *original.get_or_insert(b);
                            if probe {
                                ensure!(
                                    a.action == Action::Transfer
                                        && b.action == Action::Wait
                                        && b.comparison.rank.choice == "risk-wait"
                                );
                                let speed = b.evidence.learned.unwrap().speed;
                                let future = &data.inputs[i..=i + 5];
                                let steps: Vec<_> = future
                                    .iter()
                                    .map(|u| {
                                        let lamp = u.scene.find(ANCHOR).unwrap().center().0;
                                        (f64::from(b.anchor.unwrap() - lamp) * 60. / speed).round()
                                            as usize
                                    })
                                    .collect();
                                let projected = window::take_window(&steps)?;
                                let mut trace = BufWriter::new(crate::recording::create_output(
                                    &dest.join(format!("projection-{}.csv", id.run)),
                                )?);
                                writeln!(
                                    trace,
                                    "frame,ticks,face,feet,shot,lo,hi,wait,wlo,whi,expired,first_action,rank"
                                )?;
                                // Three no-shot pose trajectories share the lamp clock.
                                // They never affect the independent real-scene replays.
                                let mut branches = [player.clone(), player.clone(), player.clone()];
                                let mut presses = [None; 3];
                                let mut detail = BufWriter::new(crate::recording::create_output(
                                    &dest.join(format!("replanned-{}.csv", id.run)),
                                )?);
                                writeln!(
                                    detail,
                                    "frame,residual,face,feet,action,reason,shot,lo,hi,wait,wlo,whi"
                                )?;
                                let mut spent = false;
                                for (k, (face, feet, p)) in projected.into_iter().enumerate() {
                                    let o = &future[k];
                                    let mut next = b;
                                    for (index, branch) in branches.iter_mut().enumerate() {
                                        if presses[index].is_some() {
                                            continue;
                                        }
                                        let residual = index as f64 - 1.;
                                        let pose = crate::physics::descent::released(
                                            0,
                                            b.frame.face.unwrap().1.into(),
                                            b.frame.feet.unwrap().1.into(),
                                            steps[k],
                                            residual,
                                        );
                                        let variant = if k == 0 {
                                            b
                                        } else {
                                            branch.step(
                                                &unshot(&o.scene, &v.scene, pose.face, pose.feet),
                                                o.capture,
                                                o.observed,
                                                o.focus,
                                            )
                                        };
                                        if index == 1 {
                                            ensure!(face == pose.face && feet == pose.feet);
                                            next = variant;
                                        }
                                        if variant.action == Action::Transfer {
                                            presses[index] = Some(i + k);
                                        }
                                        write!(
                                            detail,
                                            "{},{residual},{},{},{:?},{}",
                                            i + k,
                                            pose.face,
                                            pose.feet,
                                            variant.action,
                                            variant.reason
                                        )?;
                                        if let Some(pair) = variant.comparison.gap.risk {
                                            writeln!(
                                                detail,
                                                ",{},{},{},{},{},{}",
                                                pair.now.loss,
                                                pair.now.lower,
                                                pair.now.upper,
                                                pair.wait.loss,
                                                pair.wait.lower,
                                                pair.wait.upper
                                            )?;
                                        } else {
                                            writeln!(detail, ",,,,,,")?;
                                        }
                                    }
                                    for estimate in [p.now, p.wait] {
                                        ensure!(
                                            0. <= estimate.lower
                                                && estimate.lower <= estimate.loss
                                                && estimate.loss <= estimate.upper
                                                && estimate.upper <= 1.
                                        );
                                    }
                                    let action = if spent {
                                        String::new()
                                    } else {
                                        format!("{:?}", next.action)
                                    };
                                    let reason = if spent {
                                        ""
                                    } else {
                                        next.comparison.rank.choice
                                    };
                                    spent |= next.action == Action::Transfer;
                                    writeln!(
                                        trace,
                                        "{},{},{face},{feet},{},{},{},{},{},{},{},{action},{reason}",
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
                                }
                                trace.flush()?;
                                detail.flush()?;
                                eprintln!("live-47/{} projected presses {presses:?}", id.run);
                                ensure!(
                                    presses[1] == Some(if id.run == 2 { 8554 } else { 6986 }),
                                    "missing projected rescue"
                                );
                            }
                            if stage == "all" && a.action != b.action {
                                ensure!(
                                    matches!((id.session, id.run), (25, 2) | (29, 4) | (47, 2 | 3)),
                                    "unexpected action change {} at {i}",
                                    id.name()
                                );
                                if a.action.press() || b.action.press() {
                                    ensure!(
                                        matches!(
                                            (id.session, id.run, i, a.action, b.action),
                                            (25, 2, 8191, Action::Transfer, Action::Wait)
                                                | (29, 4, 6178, Action::Transfer, Action::Wait)
                                                | (29, 4, 6180, Action::Hold, Action::Transfer)
                                                | (47, 2, 8553, Action::Transfer, Action::Wait)
                                                | (47, 3, 6984, Action::Transfer, Action::Wait)
                                        ),
                                        "unexpected press change {} at {i}",
                                        id.name()
                                    );
                                }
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
                            c[8] += usize::from(b.comparison.gap.physical);
                            if a.action != b.action
                                || key == Some(i)
                                || (stage == "all"
                                    && (a.action.press()
                                        || b.comparison.gap.physical
                                        || a.evidence.latch != b.evidence.latch
                                        || key.is_some_and(|k| i.abs_diff(k) <= 6)))
                            {
                                row(&mut out, stage, i, &a, &b)?;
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
    let last = totals.last().unwrap();
    ensure!(last[1..3] == totals[0][1..3] && last[4..7] == [4, 1, 0]);
    for ((name, _), c) in VARIANTS.into_iter().zip(totals) {
        eprintln!(
            "{name} frames jumps grapples transfers displaced added lost_latches changed supported {c:?}"
        );
    }
    Ok(())
}
