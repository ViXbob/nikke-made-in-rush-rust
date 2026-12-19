//! Object annotations use the same names, bounds and track IDs in live play and replay.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::Result;

use crate::{recording, tracking::Tracker, vision::kind};

pub(super) const PLAN: &str =
    "plan_next,plan_delay_ms,plan_nodes,plan_depth,plan_utility,plan_risk";

pub(super) fn write_plan(out: &mut impl Write, d: &crate::control::Decision) -> Result<()> {
    if let Some(p) = d.plan {
        write!(
            out,
            "{:?},{},{},{},{},{}",
            p.next, p.delay_ms, p.expanded, p.depth, p.utility, p.risk
        )?;
    } else {
        write!(out, ",,,,,")?;
    }
    Ok(())
}

pub(super) fn create(path: &Path, header: &str) -> Result<BufWriter<File>> {
    let mut out = BufWriter::new(recording::create_output(path)?);
    writeln!(out, "{header}")?;
    Ok(out)
}

pub(super) fn objects(path: &Path) -> Result<BufWriter<File>> {
    create(
        path,
        "frame,capture_us,track_id,kind,left,top,right,bottom,confidence,vx_px_s,vy_px_s",
    )
}

pub(super) fn write_objects(
    out: &mut impl Write,
    index: usize,
    capture_us: u64,
    tracker: &Tracker,
) -> Result<()> {
    for t in &tracker.tracks {
        let m = t.mark;
        write!(
            out,
            "{index},{capture_us},{},{},{},{},{},{},{},",
            t.id,
            kind::name(m.kind),
            m.left,
            m.top,
            m.right,
            m.bottom,
            m.quality
        )?;
        match t.velocity {
            Some((vx, vy)) => writeln!(out, "{vx},{vy}")?,
            None => writeln!(out, ",")?,
        }
    }
    Ok(())
}

pub(super) const DIAGNOSTICS: &str = concat!(
    "frame,capture_us,observed_us,capture_age_us,detect_sync_us,policy_us,gate_us,action,reason,old_action,old_reason,deadline_us,",
    "progress,p_repeat,p_one,p_two,p_many,scroll_sigma,ground,jump,swing,released,descending,estimated_feet,age_ms,spread,",
    "hook,latch,edge_exit,hp_lower,blink,matched,missing,lamp_id,ambiguous,projectile,choice,scenarios,supported,advance,",
    "now_risk,wait_risk,now_loss,wait_loss,now_value,wait_value"
);

pub(super) fn write_diagnostics(
    out: &mut impl Write,
    index: usize,
    capture: u64,
    observed: u64,
    d: &crate::control::Decision,
    old: Option<&crate::control::Decision>,
) -> Result<()> {
    let [gpu, policy, gate] = d.timing_us;
    let age = i128::from(observed) - i128::from(capture);
    write!(
        out,
        "{index},{capture},{observed},{age},{gpu},{policy},{gate},{:?},{},",
        d.action, d.reason
    )?;
    if let Some(p) = old {
        write!(out, "{:?},{},", p.action, p.reason)?;
    } else {
        write!(out, ",,")?;
    }
    let e = d.evidence;
    let num = |v: Option<i64>| v.map(|x| x.to_string()).unwrap_or_default();
    write!(
        out,
        "{},{},",
        num(d.deadline.map(|v| (v * 1e6).round() as i64)),
        num(e.progress.map(i64::from))
    )?;
    for x in e.cadence.into_iter().chain([e.sigma]).chain(e.modes) {
        write!(out, "{x:.6},")?;
    }
    write!(
        out,
        "{},{},{:.2},{:.2},{:?},{},{},{},{},{},{},{},{},{},",
        e.descending,
        num(e.height.map(|y| y.round() as i64)),
        e.age * 1e3,
        e.spread,
        e.hook,
        e.latch,
        e.exit,
        num(e.hp.map(i64::from)),
        e.blink,
        e.matches,
        e.missing,
        num(e.target.map(i64::from)),
        e.ambiguous,
        e.projectile
    )?;
    let c = d.comparison;
    writeln!(
        out,
        "{},{},{},{},{:.6},{:.6},{:.6},{:.6},{:.4},{:.4}",
        c.reason,
        c.scenarios,
        c.supported,
        c.advance,
        c.now.fatal,
        c.wait.fatal,
        c.now.lost,
        c.wait.lost,
        c.now.value,
        c.wait.value
    )?;
    Ok(())
}
