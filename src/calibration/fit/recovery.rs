//! Offline-only labels. These checks can examine later images in a recorded
//! hold. Neither a learned motion profile nor a replayed press supplies a
//! candidate. The frozen controller's choice and latch are separate labels.
use super::{Attempt, Decision, ROOT_X, error, median, quantile};
use crate::{
    control::STALE_US,
    model::Recovery,
    vision::{
        Scene,
        kind::{ANCHOR, HEALING, HOOK},
    },
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub(super) const METHOD: &str = "raw-flight-v2";
pub(super) const GEOMETRY: &str = include_str!("hook_geometry.csv");
pub(super) const FIRST: &str = include_str!("first_hooks.csv");

#[cfg(test)]
#[path = "../../../tests/unit/calibration/recovery.rs"]
mod tests;

// The mask widths were measured on the original RGBA samples at flight_a
// and settled_a in contact_labels.csv. The four crop-edge examples are
// controls. Never learn physical dimensions from display box extents.
pub(super) fn widths(train_through: u32) -> Result<Vec<f64>> {
    let mut widths = Vec::new();
    for line in GEOMETRY.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        ensure!(row.len() == 10, "invalid hook geometry label");
        if row[0].parse::<u32>()? <= train_through && !row[9].parse::<bool>()? {
            ensure!(
                matches!(row[3], "outbound" | "settled"),
                "invalid interior label"
            );
            let w = row[6].parse::<u32>()?;
            let h = row[7].parse::<u32>()?;
            let n = row[8].parse::<u32>()?;
            ensure!(
                w > 0 && h > 0 && n > 0 && n <= w * h,
                "invalid hook mask extent"
            );
            widths.push(f64::from(w));
        }
    }
    ensure!(!widths.is_empty(), "missing independent hook geometry");
    Ok(widths)
}

fn one(scene: &Scene, kind: i32) -> Option<(i32, i32)> {
    let mut marks = scene
        .objects()
        .iter()
        .filter(|m| m.kind == kind && m.quality > 0)
        .map(|m| m.center())
        .filter(|p| kind != ANCHOR || p.0 > ROOT_X);
    let first = marks.next()?;
    marks.next().is_none().then_some(first)
}
pub(super) fn hook(scene: &Scene) -> Option<(i32, i32)> {
    one(scene, HOOK)
}
pub(super) fn lamp(scene: &Scene) -> Option<i32> {
    one(scene, ANCHOR).map(|p| p.0)
}

#[derive(Default, Clone, Copy)]
pub(super) struct Stages {
    pub raw: Option<usize>,
    pub associated: Option<usize>,
    pub outbound: Option<usize>,
    pub selected: Option<usize>,
    pub settling: Option<usize>,
    pub confirmation: Option<usize>,
    healing: bool,
}

impl Stages {
    pub fn labels(self) -> [(Option<usize>, &'static str, &'static str); 5] {
        [
            (self.raw, "first-raw-hook", "cuda"),
            (self.selected, "first-controller-hook", "phase55"),
            (self.associated, "first-hook", "associated"),
            (self.outbound, "first-outbound", "launch-motion"),
            (self.settling, "settling", "relative-motion"),
        ]
    }
}

// A missing lamp can be occluded by the outgoing projectile. Require
// measured movement consistent with the launch on its next appearance.
// One presentation tick at either endpoint accounts for repeated images.
// This check associates an offline observation only, never a latch.
fn advancing(origin: i32, lamp: i32, dt: u64, speed: f64) -> bool {
    // The first acquisition is bounded by STALE_US in candidate().
    // Settlement can come later, after several individually fresh frames.
    if dt == 0 || !speed.is_finite() || speed <= 0. || origin <= lamp {
        return false;
    }
    let error = (f64::from(origin - lamp) - speed * dt as f64 * 1e-6).abs();
    error <= 2. * speed / 60.
}

fn candidate(run: &Attempt, ds: &[Decision], press: usize, k: usize, stop: usize) -> bool {
    let launch = ds[press].frame;
    let Some((x, y)) = hook(&run.inputs[k].scene) else {
        return false;
    };
    let Some(target) = lamp(&run.inputs[press].scene) else {
        return false;
    };
    let Some(speed) = launch.motion.speed else {
        return false;
    };
    let origin = launch
        .face
        .or(launch.feet)
        .map(|p| p.1)
        .or(launch.healing_y);
    if x <= ROOT_X
        // In a skipped observation the first projectile can already
        // have crossed a near lamp. Allow one tick of lamp travel.
        || f64::from(x-target)>speed/60.
        || origin.is_none_or(|v| y >= v)
        || run.inputs[press].scene.find(HOOK).is_some()
    {
        return false;
    }
    let t0 = run.inputs[press].observed;
    for sample in &run.inputs[k..stop] {
        let dt = sample.observed - t0;
        if dt > STALE_US {
            return false;
        }
        if let Some(x) = lamp(&sample.scene) {
            return advancing(target, x, dt, speed);
        }
        if sample
            .scene
            .objects()
            .iter()
            .any(|m| m.kind == ANCHOR && m.center().0 > ROOT_X)
        {
            return false; // a conflict is not a dropout
        }
    }
    false
}

// Screen for co-motion instead of declaring the first row crossing
// settled. Two distinct observations must follow the lamp to the left.
// The reviewed contact pairs have <=sqrt(5) px of relative error.
// Rush centers can move as much as 4 px vertically during a wipe.
fn contact(
    run: &Attempt,
    launch: &Decision,
    press: usize,
    start: usize,
    stop: usize,
) -> Option<usize> {
    // Freeze the schema 6 training envelope as an independent guard on
    // labels. This is the outer, center-to-center approach range recorded
    // in the live-38 fit, before subtracting the nominal display extent.
    const REVIEWED_APPROACH_PX: u32 = 84;
    let target = lamp(&run.inputs[press].scene)?;
    let speed = launch.frame.motion.speed?;
    let origin = run.inputs[press].observed;
    let mut previous: Option<(usize, i32, i32, i32)> = None;
    for j in start..stop {
        let scene = &run.inputs[j].scene;
        let Some(((x, y), l)) = hook(scene).zip(lamp(scene)) else {
            previous = None;
            continue;
        };
        let row_slack = if scene.rush > 0 { 4 } else { 2 };
        if y.abs_diff(288) > row_slack
            || x.abs_diff(l) > REVIEWED_APPROACH_PX
            || !advancing(target, l, run.inputs[j].observed - origin, speed)
        {
            previous = None;
            continue;
        }
        if let Some((i, u, v, b)) = previous {
            if (u, v, b) == (x, y, l) {
                continue;
            }
            if u > x
                && b > l
                && y.abs_diff(v) <= row_slack
                && ((b - u) - (l - x)).abs() <= 2
                && run.inputs[j].observed - run.inputs[i].observed <= STALE_US
            {
                return Some(i);
            }
        }
        previous = Some((j, x, y, l));
    }
    None
}

pub(super) fn stages(run: &Attempt, ds: &[Decision], press: usize, end: usize, at: u64) -> Stages {
    let start = press + 1;
    // The actual key-up and an interrupted stream right-censor all
    // stages. A Rush transition additionally censors the fitted approach,
    // but pre-release raw observations and controller labels still exist.
    let stop = (start..end)
        .find(|&k| {
            let p = &run.inputs[k];
            !p.focus
                || !run.armed[k]
                || p.observed <= at
                || p.observed - run.inputs[k - 1].observed > STALE_US
                || !ds[k].frame.active
        })
        .unwrap_or(end);
    let confirmation = (start..stop).find(|&k| ds[k].evidence.latch);
    let until = confirmation.map_or(stop, |k| k + 1);
    let raw = (start..until).find(|&k| run.inputs[k].scene.find(HOOK).is_some());
    let selected = (start..until).find(|&k| ds[k].frame.hook.is_some());
    let healing = run.inputs[press..until]
        .iter()
        .any(|f| f.scene.find(HEALING).is_some());
    let until = (start..until)
        .find(|&k| ds[k].rush != ds[press].rush)
        .unwrap_or(until);
    let associated = raw.and_then(|j| (j..until).find(|&k| candidate(run, ds, press, k, until)));
    let settling = associated.and_then(|j| contact(run, &ds[press], press, j, until));
    let outbound = associated.filter(|&j| settling.is_none_or(|k| j < k));
    Stages {
        raw,
        selected,
        associated,
        outbound,
        settling,
        confirmation,
        healing,
    }
}

// Policy time starts at the observation that proposed the shot. The
// actual later gate timestamp belongs to the dispatch diagnostics only.
#[derive(Default)]
struct DecisionAges {
    first: Vec<f64>,
    settling: Vec<f64>,
    confirmed: Vec<f64>,
}

#[derive(Default)]
struct Timing {
    decision: DecisionAges,
    raw: Vec<f64>,
    associated: Vec<f64>,
    selected: Vec<f64>,
    outbound: Vec<f64>,
    advance: Vec<f64>,
    settling: Vec<f64>,
    confirmed: Vec<f64>,
    release_tail: Vec<f64>,
    launch_to_confirmation: Vec<f64>,
    offset: Vec<f64>,
    shots: usize,
}
#[derive(Default)]
pub(super) struct Samples {
    timing: [Timing; 2],
    // Report-only stratification. Sparse healing subsets never set policy.
    visibility: [[Timing; 2]; 2],
    // Marker observations by motion direction and visibility of the body.
    velocities: [[Vec<f64>; 3]; 2],
    offsets: [Vec<f64>; 2],
    lamps: Vec<f64>,
    reviewed: Vec<Value>,
    pub grapples: Vec<(f64, f64)>,
}

fn distribution(xs: &[f64]) -> Value {
    if xs.is_empty() {
        return json!({"n":0});
    }
    json!({"n":xs.len(),"p50":median(xs),"p95":quantile(xs,0.95),"p99":quantile(xs,0.99)})
}

impl Samples {
    pub fn observe(&mut self, r: &Attempt, ds: &[Decision]) {
        let mut last_cross: Option<(i32, u64)> = None;
        let mut last_lamp: Option<(i32, u64)> = None;
        for (p, d) in r.inputs.iter().zip(ds) {
            let f = d.frame;
            if !p.focus || !f.active {
                last_cross = None;
                last_lamp = None;
                continue;
            }
            if let Some(y) = f.healing_y {
                if let Some((prev, t)) = last_cross {
                    let dt = p.observed - t;
                    if prev != y && (1..=STALE_US).contains(&dt) {
                        let phase = usize::from(y > prev);
                        let visible = usize::from(f.feet.is_some()) + usize::from(f.face.is_some());
                        self.velocities[phase][visible]
                            .push(1e6 * f64::from(y.abs_diff(prev)) / dt as f64);
                        if let Some((_, foot)) = f.feet
                            && f.face.is_some()
                        {
                            self.offsets[phase].push(f64::from(foot - y));
                        }
                    }
                }
                if last_cross.is_none_or(|(v, _)| v != y) {
                    last_cross = Some((y, p.observed))
                }
            } else {
                last_cross = None
            }
            if let Some(x) = lamp(&p.scene) {
                if let Some((u, t)) = last_lamp
                    && u > x
                    && (1..=STALE_US).contains(&(p.observed - t))
                    && let Some(v) = f.motion.speed
                {
                    self.lamps
                        .push((f64::from(u - x) - v * (p.observed - t) as f64 * 1e-6).abs());
                }
                if last_lamp.is_none_or(|(u, _)| u != x) {
                    last_lamp = Some((x, p.observed))
                }
            } else {
                last_lamp = None
            }
        }
    }

    pub fn shot(&mut self, r: &Attempt, i: usize, at: u64, kind: usize, s: Stages, rush: bool) {
        Self::record(&mut self.timing[kind - 1], r, i, at, s, rush);
        Self::record(
            &mut self.visibility[kind - 1][usize::from(s.healing)],
            r,
            i,
            at,
            s,
            rush,
        );
    }

    fn record(t: &mut Timing, r: &Attempt, i: usize, at: u64, s: Stages, rush: bool) {
        let delta = |j: usize| (r.inputs[j].observed - at) as f64;
        t.shots += 1;
        for (j, v) in [
            (s.raw, &mut t.raw),
            (s.associated, &mut t.associated),
            (s.selected, &mut t.selected),
            (s.outbound, &mut t.outbound),
            (s.settling, &mut t.settling),
            (s.confirmation, &mut t.confirmed),
        ] {
            if let Some(k) = j {
                v.push(delta(k))
            }
        }
        for (j, samples) in [
            (s.associated, &mut t.decision.first),
            (s.settling, &mut t.decision.settling),
            (s.confirmation, &mut t.decision.confirmed),
        ] {
            if let Some(k) = j {
                samples.push((r.inputs[k].observed - r.inputs[i].observed) as f64);
            }
        }
        if let Some(k) = s.confirmation
            && !rush
        {
            t.launch_to_confirmation
                .push((r.inputs[k].observed - r.inputs[i].observed) as f64);
            let scene = &r.inputs[k].scene;
            if let Some(((x, _), lamp)) = hook(scene).zip(lamp(scene)) {
                t.offset.push(f64::from(lamp - x));
            }
        }
        if let Some(k) = s.outbound
            && let Some(end) = s.settling.or(s.confirmation)
        {
            let mut previous = k;
            for j in k + 1..=end {
                let Some(point) = hook(&r.inputs[j].scene) else {
                    continue;
                };
                if Some(point) == hook(&r.inputs[previous].scene) {
                    continue;
                }
                let elapsed = r.inputs[j].observed - r.inputs[previous].observed;
                if elapsed <= STALE_US {
                    t.advance.push(elapsed as f64)
                }
                previous = j;
            }
        }
    }

    // Audit the independent labels after extracting the stages. Their
    // coordinates never participate in the association or the fit.
    pub fn check_labels(&mut self, run: &Attempt, ds: &[Decision]) -> Result<()> {
        let prefix = format!("{},{},", run.id.session, run.id.run);
        for row in FIRST.lines().filter_map(|l| l.strip_prefix(&prefix)) {
            let nums = row
                .split(',')
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>()?;
            let &[press, j, x, y, legacy] = nums.as_slice() else {
                anyhow::bail!("invalid visual label")
            };
            let Some(super::Edge::Down(at)) = run.edges.get(press).copied().flatten() else {
                anyhow::bail!("missing reviewed dispatch")
            };
            let end = (press + 1..run.edges.len())
                .find(|&k| run.edges[k].is_some())
                .context("missing reviewed key-up")?;
            let evidence = stages(run, ds, press, end, at);
            ensure!(
                evidence.raw == Some(j)
                    && evidence.outbound == Some(j)
                    && hook(&run.inputs[j].scene) == Some((x as i32, y as i32)),
                "first hook disagrees with independent label at {press}"
            );
            self.reviewed.push(json!({"id":run.id,"dispatch":press,"first":j,"legacy":legacy,"first_us":run.inputs[j].observed-at}));
        }
        Ok(())
    }
    pub fn landed(&mut self, kind: usize, tail_us: u64) {
        self.timing[kind - 1].release_tail.push(tail_us as f64);
    }

    pub fn fit(&self, dx: f64, travel_error: f64) -> Result<Recovery> {
        let mut m = Recovery {
            first_us: [0.; 2],
            progress_us: [0.; 2],
            settling_us: [0.; 2],
            confirmation_us: [0.; 2],
            confirmation_median_us: [0.; 2],
            contact_offset: [0.; 2],
            lamp_error: 0.,
            initial_rise: 0.,
            rise_error: 0.,
            cross_offset: [0.; 2],
            cross_spread: [0.; 2],
            cross_speed: [0.; 2],
        };
        let rises = self
            .grapples
            .iter()
            .filter_map(|&(x, y)| ((x - dx).abs() <= travel_error).then_some(y))
            .collect::<Vec<_>>();
        ensure!(
            !self.lamps.is_empty() && !rises.is_empty(),
            "missing lamp or initial grapple samples"
        );
        m.lamp_error = quantile(&self.lamps, 0.99);
        m.initial_rise = median(&rises);
        m.rise_error = error(&rises, m.initial_rise, 0.99);
        for (i, t) in self.timing.iter().enumerate() {
            let speed = self.velocities[i]
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            ensure!(
                [
                    &t.decision.first,
                    &t.advance,
                    &t.decision.settling,
                    &t.decision.confirmed,
                    &t.launch_to_confirmation,
                    &t.offset,
                    &self.offsets[i],
                    &speed
                ]
                .iter()
                .all(|xs| !xs.is_empty()),
                "missing calibration context {i}"
            );
            m.first_us[i] = quantile(&t.decision.first, 0.99);
            m.progress_us[i] = quantile(&t.advance, 0.99);
            m.settling_us[i] = quantile(&t.decision.settling, 0.99);
            m.confirmation_us[i] = quantile(&t.decision.confirmed, 0.99);
            m.confirmation_median_us[i] = median(&t.launch_to_confirmation);
            m.contact_offset[i] = median(&t.offset);
            m.cross_offset[i] = median(&self.offsets[i]);
            m.cross_spread[i] = error(&self.offsets[i], m.cross_offset[i], 0.975);
            m.cross_speed[i] = quantile(&speed, 0.99);
        }
        Ok(m)
    }

    pub fn report(&self, fit: Recovery) -> Value {
        let timing = |i: usize| {
            // Denominators include only observed events. No-label cases
            // contribute to the shot count, never as zero-duration events.
            let coverage = |sample: &Timing| {
                let covered = |xs: &[f64], bound: f64| json!({"observed":xs.len(),"within":xs.iter().filter(|&&x|x<=bound).count()});
                json!({
                    "shots":sample.shots,
                    "associated":covered(&sample.decision.first,fit.first_us[i]),
                    "distinct_legs":covered(&sample.advance,fit.progress_us[i]),
                    "settling":covered(&sample.decision.settling,fit.settling_us[i]),
                    "confirmation":covered(&sample.decision.confirmed,fit.confirmation_us[i])
                })
            };
            let s = &self.timing[i];
            json!({
                "classified":s.shots,
                "raw_us":distribution(&s.raw),
                "labeling_policy_us":distribution(&s.selected),
                "associated_us":distribution(&s.associated),
                "outbound_us":distribution(&s.outbound),
                "next_distinct_us":distribution(&s.advance),
                "settling_us":distribution(&s.settling),
                "confirmation_us":distribution(&s.confirmed),
                "decision_clock_us":{
                    "first_associated":distribution(&s.decision.first),
                    "settling":distribution(&s.decision.settling),
                    "confirmation":distribution(&s.decision.confirmed)
                },
                "nonrush_launch_to_latch_us":distribution(&s.launch_to_confirmation),
                "lamp_minus_hook_px":distribution(&s.offset),
                "release_to_landing_us":distribution(&s.release_tail),
                "training_q99_coverage":{
                    "no_healing_marker":coverage(&self.visibility[i][0]),
                    "healing_marker":coverage(&self.visibility[i][1])
                }
            })
        };
        json!({
            "timing_basis":{
                "raw_labeling_associated_outbound_settling_confirmation":"observed_us minus actual dispatch_us",
                "decision_clock_us_and_training_q99_coverage":"observed_us minus launch observed_us",
                "next_distinct_us":"observed_us minus last distinct measured hook observed_us"
            },
            "grapple":timing(0),"transfer":timing(1),
            "lamp_residual_px":distribution(&self.lamps),
            "foot_minus_marker_px":self.offsets.each_ref().map(|s|distribution(s)),
            "marker_px_s":self.velocities.each_ref().map(|v|v.each_ref().map(|s|distribution(s))),
            "reviewed":self.reviewed
        })
    }
}
