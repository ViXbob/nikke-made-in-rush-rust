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
    "now_risk,wait_risk,now_loss,wait_loss,now_value,wait_value,recovery,shot_age_us,support_age_us,remaining_us,descent_evidence,continuation_support,forecast_choice"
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
    write!(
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
    let r = d.recovery;
    let us = |s: Option<f64>| num(s.map(|t| (t * 1e6).round() as i64));
    let forecast = c.forecast;
    write!(
        out,
        ",{},{},{},{},{},{},",
        r.reason,
        us(r.age),
        us(r.support_age),
        us(r.remaining),
        forecast.descent,
        forecast.support
    )?;
    if let Some(a) = forecast.alternative {
        write!(out, "{a:?}")?;
    }
    writeln!(out)?;
    Ok(())
}

// Kept separate so the Phase 5.5 schema and existing exports stay stable.
pub(super) const LEARNING: &str = "frame,capture_us,observed_us,action,reason,deadline_us,context,progress,dt_us,brier,p_repeat,p_one,p_two,p_many,repeat_budget_us,corrected_speed,noise,cross_offset,reference,ranking,ranked,fire_value,wait_value,uncertainty,short_coast,now_unknown,wait_unknown,coast_value,visible_points_at_risk,immediate,now_fatal,now_damage,now_unresolved,now_points,delay_fatal,delay_damage,delay_unresolved,delay_points,coast_fatal,coast_damage,coast_unresolved,coast_points,hook_view,hook_age_ms,hook_x,hook_y,hook_candidates,grapple_floor_ticks,grapple_hit,grapple_timely,grapple_late,grapple_miss,grapple_contact_ticks,grapple_wait_expired,collect_gold,collect_silver,collect_coin_points,collect_prop_value,collect_reward,collect_next,collect_fire,collect_heal_value,collect_shield_value,collect_magnet_value,collect_fragment_value,collect_magnet_coins,collect_hp_value,collect_shield_effect,collect_extra_rush,collect_wait_one,collect_wait_probability,collect_earliest_ms,collect_hold_ticks,collect_wait_expected,rush_face";

pub(super) fn write_learning(
    out: &mut impl Write,
    index: usize,
    capture: u64,
    observed: u64,
    d: &crate::control::Decision,
    scene: &crate::vision::Scene,
) -> Result<()> {
    let m = d.evidence.learned;
    let e = m.and_then(|p| p.event);
    let r = d.comparison.rank;
    let g = d.comparison.gap;
    write!(
        out,
        "{index},{capture},{observed},{:?},{},{},",
        d.action,
        d.reason,
        d.deadline
            .map(|t| ((t * 1e6).round() as u64).to_string())
            .unwrap_or_default()
    )?;
    if let Some(e) = e {
        write!(out, "{},{},{},", e.row, e.step, e.dt_us)?;
    } else {
        write!(out, ",,,")?;
    }
    if let Some(m) = m {
        write!(
            out,
            "{},",
            m.brier.map(|v| v.to_string()).unwrap_or_default()
        )?;
        for p in m.cadence {
            write!(out, "{p:.8},")?;
        }
        write!(
            out,
            "{},{:.4},{:.4},{:.4},",
            m.repeat_us, m.speed, m.noise, m.cross_offset
        )?;
    } else {
        write!(out, ",,,,,,,,,")?;
    }
    write!(
        out,
        "{},{},{},{:.6},{:.6},{:.6},{},{:.6},{:.6},{:.6},{:.4}",
        r.reference.unwrap_or(""),
        r.choice,
        r.ranked,
        r.now,
        r.wait,
        r.uncertainty,
        g.short,
        g.risk.map_or(g.now.unknown, |r| r.now.unknown),
        g.risk.map_or(g.wait.unknown, |r| r.wait.unknown),
        r.coast,
        r.points_at_risk
    )?;
    if r.evaluated
        && let Some(action) = r.immediate
    {
        write!(out, ",{action:?}")?;
        for v in r.options {
            write!(
                out,
                ",{:.6},{:.6},{:.6},{:.4}",
                v.fatal, v.damage, v.unresolved, v.reward
            )?;
        }
    } else {
        write!(out, ",,,,,,,,,,,,,")?;
    }
    let support = d.evidence.support;
    write!(out, ",{:?},", support.hook)?;
    if support.observed && support.hook_age.is_finite() {
        write!(out, "{:.3}", support.hook_age * 1000.)?;
    }
    let candidates = scene
        .objects()
        .iter()
        .filter(|m| m.kind == kind::HOOK)
        .count();
    if let Some((x, y)) = d.frame.hook {
        write!(out, ",{x},{y},{candidates}")?;
    } else {
        write!(out, ",,,{candidates}")?;
    }
    if let Some(v) = d.comparison.grapple {
        write!(
            out,
            ",{},{:.8},{:.8},{:.8},{:.8},{:.5},{:.8}",
            v.floor,
            v.hit,
            v.timely,
            (v.hit - v.timely).max(0.),
            1. - v.hit,
            v.contact,
            v.pair.wait.unspent
        )?;
    } else {
        write!(out, ",,,,,,,")?;
    }
    if let Some(r) = d.comparison.collection {
        writeln!(
            out,
            ",{:.5},{:.5},{:.3},{:.3},{:.3},{:.3},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.6},{:.6},{:.3},{:.6},{:.3},{},{:.3},{}",
            r.gold,
            r.silver,
            r.coins,
            r.props,
            r.total(),
            r.wait,
            r.fire,
            r.heal,
            r.shield,
            r.magnet,
            r.fragment,
            r.magnet_coins,
            r.hp_value,
            r.shield_effect,
            r.extra_rush,
            r.wait_one,
            r.wait_probability,
            r.earliest * 1000.,
            r.ticks,
            r.wait_expected,
            d.rush_face
        )?;
    } else {
        writeln!(out, ",,,,,,,,,,,,,,,,,,,,,{}", d.rush_face)?;
    }
    Ok(())
}
