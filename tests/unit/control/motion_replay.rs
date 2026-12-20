//! Inspect both independent policies before labeling their decisions.
//! The action in a recording never becomes an input to either policy.
use super::{Action, Decision, Policy, learning::Player};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot},
    vision::kind::HEALING,
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

#[test]
#[ignore = "set RUSH_MOTION_MANIFEST to the 81-attempt import through live-45"]
fn motion_history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_MOTION_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 81
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 757291,
        "expected the retained history through live-45"
    );
    let mut motion = ModelSnapshot::builtin()?;
    motion.schema = 15;
    motion.validate()?;
    let after = Arc::new(motion);
    let mut before = (*after).clone();
    before.schema = 14;
    before.validate()?;
    let before = Arc::new(before);
    let mut output = if let Some(file) = std::env::var_os("RUSH_MOTION_OUTPUT") {
        let mut w = BufWriter::new(crate::recording::create_output(Path::new(&file))?);
        writeln!(
            w,
            "session,run,frame,observed_us,baseline,reason14,candidate,reason15,heal,near_heal,old_launch,new_launch,old_latch,new_latch,contact,ascent,reliable_feet,ground,face,feet,lip,progress,old_state,new_state"
        )?;
        Some(w)
    } else {
        None
    };
    let mut changes = Vec::new();
    let mut jumps = 0;
    let mut shots = 0;
    let mut heals = 0;
    let mut restored = false;
    let mut lost_latches = 0;
    let mut checks = 0;
    let mut extra = Vec::new();
    for archive in &manifest.archives {
        let id = archive.id;
        let data = load(archive)?;
        let player =
            |base| Player::new(Policy::predictive(true), Some((base, Mode::Online))).active;
        let mut old = player(Arc::clone(&before));
        let mut new = player(Arc::clone(&after));
        let mut heal_time = None;
        let mut first = None;
        for (i, v) in data.inputs.iter().enumerate() {
            let a = old.step(&v.scene, v.capture, v.observed, v.focus);
            let b = new.step(&v.scene, v.capture, v.observed, v.focus);
            let heal = v.scene.find(HEALING).is_some();
            if heal {
                heal_time = Some(v.observed);
            }
            let near = heal_time.is_some_and(|t| v.observed - t <= 200_000);
            if a.action == Action::Jump {
                jumps += 1;
                heals += usize::from(heal);
            }
            if matches!(a.action, Action::Transfer | Action::Grapple) {
                shots += 1;
            }
            if a.action != b.action && first.is_none() {
                first = Some(i);
                eprintln!(
                    "{} frame {i} {:?} {} -> {:?} {} heal {heal} face {:?} feet {:?}",
                    id.name(),
                    a.action,
                    a.reason,
                    b.action,
                    b.reason,
                    b.frame.face,
                    b.frame.feet
                );
            }
            if a.action.press() && a.action != b.action {
                changes.push((id.name(), i, a.action, b.action));
            }
            if a.evidence.latch && !b.evidence.latch {
                lost_latches += 1;
            }
            if b.action.press() && a.action != b.action {
                extra.push((id.session, id.run, i, b.action));
            }
            if (id.session, id.run) == (45, 1) && i == 4024 {
                restored = a.action == Action::Wait
                    && b.action == Action::Jump
                    && b.reason == "gap-route"
                    && heal
                    && !b.frame.grounded()
                    && b.evidence
                        .motion
                        .is_some_and(|state| state.retained() && !state.ascent);
            }
            match (id.session, id.run, i) {
                (45, 1, 4027) => {
                    ensure!(
                        b.flight.launch == Some(data.inputs[4024].observed as f64 * 1e-6)
                            && b.evidence.motion.is_some_and(|state| !state.ascent),
                        "unexpected inferred launch"
                    );
                    checks += 1;
                }
                (45, 2, 2860 | 2874) => {
                    ensure!(
                        heal && a.flight.launch.is_some()
                            && b.flight.launch.is_none()
                            && b.action == Action::Wait,
                        "false healing launch at {i}"
                    );
                    checks += 1;
                }
                (45, 2, 5316) | (45, 3, 2209) => {
                    ensure!(
                        heal && b.action == Action::Jump && a.action == b.action,
                        "displaced genuine healing jump at {i}"
                    );
                    checks += 1;
                }
                (45, 2, 5317) | (45, 3, 2213) => {
                    ensure!(
                        b.evidence.motion.is_some_and(|state| state.ascent)
                            && b.action == Action::Hold,
                        "lost takeoff after healing jump at {i}"
                    );
                    checks += 1;
                }
                _ => {}
            }
            if let Some(w) = &mut output
                && (a.action != b.action
                    || a.action.press()
                    || a.action == Action::Release
                    || a.evidence.latch
                    || b.evidence.latch
                    || heal
                    || near
                    || id.session == 45)
            {
                let f = b.frame;
                let sample = b.evidence.motion.unwrap_or_default();
                let launch = |d: Decision| d.flight.launch.map_or(0, |s| (s * 1e6).round() as u64);
                writeln!(
                    w,
                    "{},{},{i},{},{:?},{},{:?},{},{heal},{near},{},{},{},{},{:?},{},{},{:.6},{},{},{},{:?},{:?},{:?}",
                    id.session,
                    id.run,
                    v.observed,
                    a.action,
                    a.reason,
                    b.action,
                    b.reason,
                    launch(a),
                    launch(b),
                    a.evidence.latch,
                    b.evidence.latch,
                    sample.contact,
                    sample.ascent,
                    sample.reliable_feet,
                    b.evidence.modes[0],
                    f.face.map_or(0, |p| p.1),
                    f.feet.map_or(0, |p| p.1),
                    f.support.map_or(0, |p| p.1),
                    b.evidence.progress,
                    a.state,
                    b.state
                )?;
            }
        }
    }
    if let Some(w) = &mut output {
        w.flush()?;
    }
    eprintln!(
        "81 attempts, {jumps} original jumps, {heals} with a visible healing marker, {shots} original shots, {} displaced presses",
        changes.len()
    );
    ensure!(restored, "no jump at the live-45 gap");
    ensure!(
        checks == 7 && heals == 21 && lost_latches == 0,
        "missing healing cases or latch"
    );
    ensure!(
        extra == [(45, 1, 4024, Action::Jump)],
        "new presses: {extra:?}"
    );
    ensure!(
        changes.is_empty(),
        "displaced presses: {:?}",
        &changes[..changes.len().min(15)]
    );
    Ok(())
}
