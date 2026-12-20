//! Compare each transfer decision from the same schema 8 history. Later
//! observations can label an unchanged shot, never an alternative launch.
use super::{Action, Controller, Decision, Policy, learning::Player, visibility};
use crate::{
    calibration,
    model::{Mode, ModelSnapshot},
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::{Component, Path},
    sync::Arc,
};

// Frame numbers are zero-based. A missing confirmation denotes a measured
// miss. Each successful press must still be held at the original latch.
fn cases(session: u32, run: u32) -> &'static [(usize, Option<usize>)] {
    match (session, run) {
        (41, 2) => &[(12094, Some(12103)), (12271, Some(12280)), (12329, None)],
        (42, 6) => &[(13018, Some(13028)), (13253, Some(13261))],
        (42, 8) => &[
            (9073, Some(9081)),
            (9132, Some(9141)),
            (9191, Some(9199)),
            (9248, None),
        ],
        _ => &[],
    }
}

fn header(out: &mut impl Write) -> Result<()> {
    write!(
        out,
        "session,run,frame,capture_us,observed_us,anchor_x,face_y,feet_y,speed_px_s,progress,lamp_id,reference_latch"
    )?;
    let fields = concat!(
        "action,reason,window,supported,advance,now_risk,wait_risk,",
        "descent,continuation_support,forecast_choice,coast,gap,",
        "now_core,now_possible,now_unknown,wait_core,wait_possible,wait_unknown,",
        "delay_ticks,ranking,ranked,now,wait,uncertainty,evaluated"
    );
    for name in ["reference", "candidate"] {
        for field in fields.split(',') {
            write!(out, ",{name}_{field}")?;
        }
        for option in ["now", "delay", "coast"] {
            write!(
                out,
                ",{name}_{option}_fatal,{name}_{option}_damage,{name}_{option}_unresolved,{name}_{option}_points"
            )?;
        }
    }
    writeln!(out)?;
    Ok(())
}

fn evidence(out: &mut impl Write, d: &Decision) -> Result<()> {
    let c = d.comparison;
    let g = c.gap;
    let r = c.rank;
    write!(
        out,
        ",{:?},{},{},{},{},{:.6},{:.6},{},{},{},{:?},{}",
        d.action,
        d.reason,
        c.reason,
        c.supported,
        c.advance,
        c.now.fatal,
        c.wait.fatal,
        c.forecast.descent,
        c.forecast.support,
        field(c.forecast.alternative.map(|a| format!("{a:?}"))),
        g.coast,
        g.reason
    )?;
    for p in [g.now, g.wait] {
        write!(out, ",{:.6},{:.6},{:.6}", p.core, p.possible, p.unknown)?;
    }
    write!(
        out,
        ",{},{},{},{:.6},{:.6},{:.6},{}",
        g.delay, r.choice, r.ranked, r.now, r.wait, r.uncertainty, r.evaluated
    )?;
    for risk in r.options {
        write!(
            out,
            ",{:.6},{:.6},{:.6},{:.4}",
            risk.fatal, risk.damage, risk.unresolved, risk.reward
        )?;
    }
    Ok(())
}

fn field(v: Option<impl ToString>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

#[test]
#[ignore = "set RUSH_STRESS_MANIFEST to the complete import through live-42"]
fn paired_transfers() -> Result<()> {
    let output = std::env::var_os("RUSH_RISK_OUTPUT");
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        ensure!(
            output.is_none(),
            "RUSH_RISK_OUTPUT requires RUSH_STRESS_MANIFEST"
        );
        return Ok(());
    };
    let manifest = calibration::Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 78
            && manifest
                .archives
                .last()
                .is_some_and(|a| a.id.session == 42 && a.id.run == 10),
        "expected all 78 attempts through live-42"
    );
    let candidate = visibility::online().online.unwrap().base;
    ensure!(candidate.schema >= 9, "expected schema 9 or newer");
    let mut audit = if let Some(file) = output {
        let path = Path::new(&file);
        ensure!(
            path.strip_prefix("recordings")?
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "expected a local output under recordings/"
        );
        let mut out = BufWriter::new(crate::recording::create_output(path)?);
        header(&mut out)?;
        Some(out)
    } else {
        None
    };

    let mut checked = 0;
    let mut prefix_errors = Vec::new();
    for archive in &manifest.archives {
        let id = archive.id;
        let checks = cases(id.session, id.run);
        if checks.is_empty() && audit.is_none() {
            continue;
        }
        let snapshot = if id.session >= 41 {
            id.path().join("snapshot.json")
        } else {
            "recordings/live-41/run-01/snapshot.json".into()
        };
        let model = ModelSnapshot::parse(&std::fs::read(snapshot)?)?;
        ensure!(model.schema == 8, "expected schema 8 for {}", id.name());
        let mut reference = Player::new(
            Policy::predictive(true),
            Some((Arc::new(model), Mode::Batch)),
        )
        .active;
        // A one-frame fork can still propose the right shot even when the
        // candidate would already have spent it. Run a separate candidate
        // from frame zero and track the first press on each reference lamp.
        let mut independent = (!checks.is_empty()).then(|| {
            Player::new(
                Policy::predictive(true),
                Some((Arc::clone(&candidate), Mode::Batch)),
            )
            .active
        });
        let mut lamp = None;
        let mut first_press = None;
        let run = calibration::load(archive)?;
        for (i, v) in run.inputs.iter().enumerate() {
            // Earlier proposals may differ. Always branch before stepping
            // this observation, retaining the entire original online state.
            let case = checks.iter().find(|(frame, _)| *frame == i);
            let before = (case.is_some() || audit.is_some()).then(|| reference.clone());
            let original = reference.step(&v.scene, v.capture, v.observed, v.focus);
            let actual = independent.as_mut().map(|ctrl| {
                let d = ctrl.step(&v.scene, v.capture, v.observed, v.focus);
                if lamp != original.evidence.target {
                    lamp = original.evidence.target;
                    first_press = None;
                }
                if d.action.press() {
                    first_press.get_or_insert(i);
                }
                d.action
            });
            let Some(mut fork) = before else { continue };
            let c = &original.comparison;
            let opportunity = original.action == Action::Transfer
                || !c.gap.reason.is_empty()
                || !matches!(c.forecast.descent, "" | "jump");
            if case.is_none() && !opportunity {
                continue;
            }
            fork.online.as_mut().unwrap().base = Arc::clone(&candidate);
            let revised = fork.step(&v.scene, v.capture, v.observed, v.focus);
            let confirmation = |mut ctrl: Controller| {
                for (j, next) in run.inputs.iter().enumerate().skip(i + 1) {
                    let d = ctrl.step(&next.scene, next.capture, next.observed, next.focus);
                    if d.action != Action::Hold {
                        break;
                    }
                    if d.evidence.latch {
                        return Some(j);
                    }
                }
                None
            };
            let latch = if original.action == Action::Transfer {
                confirmation(reference.clone())
            } else {
                None
            };
            if let Some(out) = &mut audit {
                write!(
                    out,
                    "{},{},{i},{},{},{},{},{},{},{},{},{}",
                    id.session,
                    id.run,
                    v.capture,
                    v.observed,
                    field(original.anchor),
                    field(original.frame.face.map(|p| p.1)),
                    field(original.frame.feet.map(|p| p.1)),
                    field(original.frame.motion.speed),
                    field(original.evidence.progress),
                    field(original.evidence.target),
                    field(latch)
                )?;
                evidence(out, &original)?;
                evidence(out, &revised)?;
                writeln!(out)?;
            }
            if let Some(&(_, expected)) = case {
                let label = format!("{} frame {i}", id.name());
                assert_eq!(original.action, Action::Transfer, "{label}");
                assert_eq!(latch, expected, "{label}");
                if expected.is_some() {
                    assert_eq!(revised.action, Action::Transfer, "{label}");
                    assert_eq!(confirmation(fork), expected, "{label}");
                } else {
                    assert_eq!(original.reason, "window-transfer", "{label}");
                    assert_eq!(revised.action, Action::Wait, "{label}");
                }
                let actual = actual.unwrap();
                let held = if actual == Action::Transfer {
                    confirmation(independent.as_ref().unwrap().clone())
                } else {
                    None
                };
                if lamp.is_none()
                    || first_press != expected.map(|_| i)
                    || actual != revised.action
                    || held != expected
                {
                    prefix_errors.push(format!(
                        "{label} independent replay {actual:?}, first press {first_press:?}, latch {held:?}, expected {:?} and latch {expected:?}",
                        revised.action
                    ));
                }
                checked += 1;
            }
        }
    }
    if let Some(mut out) = audit {
        out.flush()?;
    }
    ensure!(checked == 9, "expected nine transfer decisions");
    ensure!(prefix_errors.is_empty(), "{}", prefix_errors.join("\n"));
    Ok(())
}
