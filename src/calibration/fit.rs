//! The historical fit uses whole, earlier sessions. Opt-in launch geometry
//! uses the complete manifest with leave-one-session-out estimates.
//! Gate timestamps belong exclusively to offline labeling.
use super::corpus::{self, Attempt, Edge, Manifest};
use crate::{
    control::{Action, Controller, Decision, Policy},
    model::{
        self, Counts, Distribution, Evidence, ModelSnapshot, Profile, ROWS,
        batch::{loss, totals},
    },
    physics::{self, ROOT_X},
    vision::kind::*,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::Serialize;
mod launch;
mod recovery;
mod transfer;
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct Fit {
    /// Immutable manifest created by import-auto.
    #[arg(long)]
    manifest: PathBuf,
    /// New directory for the calibrated artifact, labels and reports.
    #[arg(long)]
    output: PathBuf,
    /// Last training session. The following session tunes the prior.
    #[arg(long,default_value_t=29,value_parser=clap::value_parser!(u32).range(28..=30))]
    train_through: u32,
    /// Refit only the transfer launch trajectory across every session in the manifest.
    #[arg(long)]
    launch_geometry: bool,
}

pub(super) fn quantile(v: &[f64], q: f64) -> f64 {
    assert!(!v.is_empty());
    let mut copy = v.to_vec();
    let i = ((copy.len() - 1) as f64 * q).round() as usize;
    *copy.select_nth_unstable_by(i, f64::total_cmp).1
}
fn median(v: &[f64]) -> f64 {
    quantile(v, 0.5)
}
fn error(v: &[f64], center: f64, q: f64) -> f64 {
    quantile(&v.iter().map(|x| (x - center).abs()).collect::<Vec<_>>(), q)
}

/// A running collection total cannot go backwards. Compare the same
/// readable pairs, never bridge an unknown sample or repair a label with
/// future data. A monotone sequence alone does not prove recognition.
#[derive(Default, Serialize)]
struct CounterCheck {
    readable_pairs: usize,
    changed_frames: usize,
    prior_missing: usize,
    revised_missing: usize,
    changed_visibility: usize,
    prior_decreases: usize,
    revised_decreases: usize,
    #[serde(skip)]
    previous: Option<(i32, i32)>,
}
impl CounterCheck {
    fn observe(&mut self, recorded: i32, revised: i32) {
        self.prior_missing += usize::from(recorded < 0);
        self.revised_missing += usize::from(revised < 0);
        self.changed_visibility += usize::from((recorded < 0) != (revised < 0));
        if recorded < 0 || revised < 0 {
            self.previous = None;
            return;
        }
        self.changed_frames += usize::from(recorded != revised);
        if let Some((old, new)) = self.previous.replace((recorded, revised)) {
            self.readable_pairs += 1;
            self.prior_decreases += usize::from(recorded < old);
            self.revised_decreases += usize::from(revised < new);
        }
    }
}

#[derive(Default)]
struct Pool {
    review: super::reviewed::Review,
    recovery: recovery::Samples,
    transfer: transfer::Samples,
    pickup_y: Vec<f64>,
    // Counter changes during one magnet passage or a full Rush.
    magnet: Vec<(i32, i32)>,
    rush_yield: Vec<(i32, i32)>,
    attempts: u32,
    speeds: Vec<f64>,
    intervals: Vec<(f64, bool, u64, bool)>,
    scroll: Vec<f64>,
    cross: Vec<f64>,
    steps: Vec<f64>,
    dx: Vec<f64>,
    transfers: Vec<(f64, f64)>,
    offset: Vec<f64>,
    drift: Vec<f64>,
    row: Vec<f64>,
    transfer_x: Vec<f64>,
    launch_x: Vec<f64>,
    launch_y: Vec<f64>,
    first: [u32; 3],
    response: [Vec<f64>; 4],
    settle: Vec<f64>,
    jump: Vec<f64>,
    swing: Vec<f64>,
    damage: Vec<f64>,
    heal: Vec<f64>,
    drain: Vec<f64>,
    scores: Vec<ResultCard>,
    radius: Vec<f64>,
    margin: Vec<f64>,
    descent: Vec<Contact>,
}
#[derive(Clone, Copy, Serialize)]
struct Contact {
    session: u32,
    run: u32,
    frame: usize,
    landing: usize,
    fast: bool,
    feet: i32,
    ticks: f64,
    speed: f64,
}

fn label_landings() -> Result<Vec<[usize; 5]>> {
    include_str!("landings.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let row = line
                .split(',')
                .take(5)
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>()?;
            row.try_into()
                .map_err(|_| anyhow::anyhow!("bad contact label"))
        })
        .collect()
}

fn events(run: &Attempt, ds: &[Decision], pool: &mut Pool, out: &mut impl Write) -> Result<()> {
    pool.review.add(run)?;
    pool.recovery.observe(run, ds);
    pool.recovery.check_labels(run, ds)?;
    let labels = super::transition::labels(run, ds);
    let mut rush_start = None;
    let mut magnet_start = None;
    let mut drain_time = 0.;
    let mut drains = 0;
    let mut last: Option<usize> = None;
    for (i, input) in run.inputs.iter().enumerate() {
        let f = ds[i].frame;
        let s = &input.scene;
        let event = |event: &str, quality: &str| {
            format!(
                "{},{},{i},{},{},{event},{quality}",
                run.id.session, run.id.run, input.capture, input.observed
            )
        };
        if !labels[i].active {
            last = None;
            rush_start = None;
            magnet_start = None;
            continue;
        }
        if s.hp >= 0 && labels[i].hp.is_none() {
            writeln!(out, "{},,", event("gauge-recovery", "excluded"))?;
        }
        if ds[i].rush && s.silver >= 0 && s.gold >= 0 {
            rush_start.get_or_insert((s.gold, s.silver));
        } else if let Some((gold, silver)) = rush_start.take()
            && s.gold >= gold
            && s.silver >= silver
        {
            pool.rush_yield.push((s.gold - gold, s.silver - silver));
        }
        if !ds[i].rush && s.silver >= 0 && s.gold >= 0 {
            // Sample one screen after the visible pickups leave the
            // viewport. Keep the potential bonus separate from direct coins.
            if let Some((first, begin)) = magnet_start
                && f.t >= first
            {
                if let Some((gold, silver)) = begin {
                    if s.silver >= silver && s.gold >= gold {
                        pool.magnet.push((s.gold - gold, s.silver - silver));
                    }
                    magnet_start = None;
                } else if let Some(v) = f.motion.speed.filter(|v| *v > 0.) {
                    magnet_start =
                        Some((f.t + f64::from(751 - ROOT_X) / v, Some((s.gold, s.silver))));
                }
            }
            if let Some(m) = s.find(MAGNET)
                && m.left <= ROOT_X
                && ROOT_X < m.right
                && let Some(v) = f.motion.speed.filter(|v| *v > 0.)
            {
                magnet_start.get_or_insert((f.t + f64::from(751 - ROOT_X) / v, None));
            }
        } else {
            magnet_start = None;
        }
        if let Some(v) = f.motion.speed {
            pool.speeds.push(v);
        }
        if let Some(p) = last {
            let prev: &Decision = &ds[p];
            let b = prev.frame;
            let before = &run.inputs[p].scene;
            let dt = input.observed - run.inputs[p].observed;
            if (1..=crate::control::STALE_US).contains(&dt)
                && let Some(v) = b.motion.speed
            {
                if let Some(ticks) = ds[i].evidence.progress {
                    pool.intervals.push((v, prev.rush, dt, ticks == 0));
                    if ticks > 0
                        && let Some(dx) = f.motion.step
                    {
                        pool.scroll
                            .push((f64::from(dx) - f64::from(ticks) * v / 60.).abs());
                    }
                }
                if f.healing_y != b.healing_y
                    && let (Some(y), Some(z)) = (f.healing_y, b.healing_y)
                {
                    pool.steps.push(f64::from(y.abs_diff(z)));
                }
                if let (Some((_, foot)), Some(c)) = (f.feet, f.healing_y)
                    && f.face.is_some()
                    && b.healing_y != Some(c)
                {
                    pool.cross.push(f64::from(foot - c));
                }
                if prev.rush != ds[i].rush {
                    writeln!(
                        out,
                        "{},,",
                        event(
                            if ds[i].rush {
                                "rush-enter"
                            } else {
                                "rush-exit"
                            },
                            "observed"
                        )
                    )?;
                }
                if b.hook.is_some() && f.hook.is_none() && ds[i].evidence.exit {
                    writeln!(out, "{},,", event("hook-exit", "track"))?;
                }
                if prev.shield && !ds[i].shield {
                    writeln!(out, "{},,", event("shield-loss", "candidate"))?;
                }
                if labels[i].hp.is_some() && labels[p].hp.is_some_and(|v| v > 0) {
                    drain_time += dt as f64 / 1e6;
                    drains += usize::from(before.hp - s.hp == 1 && s.hp > 0);
                    let delta = s.hp - before.hp;
                    if s.hp == 0 {
                        // At the bottom of the gauge a single point of
                        // passive drain can round to zero long before
                        // the end screen. Do not mark it as a fall.
                        let kind = if before.hp == 1 && !labels[i].ending {
                            "gauge-empty"
                        } else if f.support.is_none() {
                            "fall"
                        } else {
                            "end"
                        };
                        writeln!(out, "{},,{delta}", event(kind, "candidate"))?;
                    } else if delta.abs() >= 5 {
                        if delta > 0 {
                            // Gauge wipes and unreadable HP transitions can mimic
                            // pickups. Require a nearby measured healing sprite.
                            let nearby =
                                &run.inputs[i.saturating_sub(2)..(i + 8).min(run.inputs.len())];
                            if nearby.iter().any(|p| p.scene.find(HEALING).is_some())
                                && nearby.iter().all(|p| p.scene.rush < 0)
                            {
                                pool.heal.push(delta as f64);
                            }
                        } else {
                            pool.damage.push(f64::from(-delta));
                            if let Some(distance) = s
                                .objects()
                                .iter()
                                .filter(|m| matches!(m.kind, LASER | OBSTACLE))
                                .map(|m| (m.left - ROOT_X).max(ROOT_X - m.right).max(0))
                                .min()
                            {
                                pool.margin.push(f64::from(distance));
                            }
                        }
                        writeln!(
                            out,
                            "{},,{delta}",
                            event(if delta > 0 { "heal" } else { "damage" }, "gauge")
                        )?;
                    }
                }
                if !ds[i].rush
                    && !ds[i].magnet_visible
                    && s.silver > before.silver
                    && before.silver >= 0
                    && let Some(h) = f.feet
                    && let Some((dist, dy)) = before
                        .objects()
                        .iter()
                        .filter(|m| m.kind == SILVER)
                        .map(|m| {
                            let (x, y) = m.center();
                            ((x - ROOT_X).abs().max((y - h.1).abs()), h.1 - y)
                        })
                        .min()
                {
                    pool.radius.push(f64::from(dist));
                    pool.pickup_y.push(f64::from(dy));
                }
            }
        }
        last = Some(i);
    }
    if drain_time > 0. {
        pool.drain.push(drains as f64 / drain_time);
    }
    if let Some(score) = run.score
        && let Some(input) = run
            .inputs
            .iter()
            .rev()
            .find(|p| p.scene.metres > 0 && p.scene.gold >= 0 && p.scene.silver >= 0)
    {
        let f = &input.scene;
        pool.scores.push(ResultCard {
            session: run.id.session,
            run: run.id.run,
            features: [f.metres as f64, f.gold as f64, f.silver as f64],
            score: f64::from(score),
        });
    }
    for (i, edge) in run.edges.iter().enumerate() {
        let input = &run.inputs[i];
        let mut log = |frame: usize, kind: &str, quality: &str, key: u64| -> Result<()> {
            let f = &run.inputs[frame];
            writeln!(
                out,
                "{},{},{frame},{},{},{kind},{quality},{key},",
                run.id.session, run.id.run, f.capture, f.observed
            )?;
            Ok(())
        };
        let Some(Edge::Down(at)) = *edge else {
            if let Some(Edge::Up(up)) = *edge {
                let context = if labels[i].ending {
                    "verified-end"
                } else if labels[i].rush_entry {
                    "rush-transition"
                } else {
                    "gate"
                };
                log(i, "release", context, up)?;
            }
            if *edge == Some(Edge::Censored) {
                log(i, "edge", "censored", 0)?;
            }
            continue;
        };
        let Some(end) = (i + 1..ds.len()).find(|&k| run.edges[k].is_some()) else {
            log(i, "press", "censored", at)?;
            continue;
        };
        let Some(Edge::Up(up)) = run.edges[end] else {
            log(i, "press", "censored", at)?;
            continue;
        };
        let d = ds[i];
        let f = d.frame;
        // Require the observed dispatch to agree with the frozen labeling
        // policy before using that policy's action type as a weak label.
        if !d.action.press() || !input.focus {
            log(i, "press", "unclassified", at)?;
            continue;
        }
        let stop = (end + 1..ds.len())
            .find(|&k| run.edges[k].is_some() || ds[k].rush != d.rush)
            .unwrap_or(ds.len());
        let landing = (end..stop.saturating_sub(2))
            .find(|&j| ds[j..j + 3].iter().all(|v| v.frame.grounded()));
        let kind = match d.action {
            Action::Jump => 0,
            Action::Grapple => 1,
            _ => 2,
        };
        log(i, ["jump", "grapple", "transfer"][kind], "gate", at)?;
        if let Some(k) =
            (end + 1..stop).find(|&k| ds[k].frame.hook.is_none() && ds[end].frame.hook.is_some())
        {
            pool.response[3].push((run.inputs[k].observed - up) as f64);
        }
        if kind == 0 {
            let first = (i + 1..end).find(|&k| ds[k].frame.feet.is_some_and(|p| p.1 < 565));
            if let Some(k) = first {
                log(k, "takeoff", "measured", at)?;
                pool.response[0].push((run.inputs[k].observed - at) as f64);
            }
            if let Some(k) = landing
                && first.is_some()
                && !d.rush
            {
                pool.jump.push((run.inputs[k].observed - at) as f64 / 1e6);
                log(k, "jump-landing", "three-grounded", at)?;
            }
            continue;
        }
        // Raw CUDA, offline association and weak controller labels must
        // stay separate. Never learn first visibility from a policy veto.
        let stages = recovery::stages(run, ds, i, end, at);
        for (index, label, source) in stages.labels() {
            if let Some(index) = index {
                log(index, label, source, at)?;
            }
        }
        if let Some(k) = stages.associated {
            pool.response[kind].push((run.inputs[k].observed - at) as f64);
        }
        pool.recovery.shot(run, i, at, kind, stages, d.rush);
        if kind == 2 && !d.rush {
            pool.transfer.observe(run, ds, i, end, stages);
        }
        let Some(k) = stages.confirmation else {
            if labels[end].ending {
                log(end, "shot-censored", "verified-end", at)?;
            } else if labels[end].rush_entry {
                log(end, "shot-censored", "rush-transition", at)?;
            } else {
                log(end, "unconfirmed", "ambiguous", at)?;
            }
            continue;
        };
        log(k, "latch", "controller", at)?;
        if d.rush {
            continue;
        }
        if kind == 2
            && let Some(x) = d.anchor
        {
            pool.transfer_x.push(f64::from(x));
        }
        let contact = stages.settling.unwrap_or(k);
        // The outer acquisition envelope covers the approach onto the
        // lamp row, including the snap. Fit it from center distances on
        // the entire contiguous row segment leading to confirmation.
        // Stable contact alone underestimates that envelope. It still
        // determines the separate drift and signed-offset measurements.
        for n in (i + 1..=k).rev() {
            let scene = &run.inputs[n].scene;
            let Some((x, y)) = recovery::hook(scene) else {
                break;
            };
            if y.abs_diff(288) > 2 {
                break;
            }
            if let Some(l) = recovery::lamp(scene) {
                pool.offset.push(f64::from(x.abs_diff(l)));
            }
        }
        pool.settle.push((run.inputs[k].observed - at) as f64);
        if let Some(j) = stages.outbound
            && j < contact
        {
            if let Some(last) =
                (j..contact).rfind(|&v| recovery::hook(&run.inputs[v].scene).is_some())
            {
                log(last, "outbound-end", "candidate", at)?;
            }
            if kind == 2
                && let (Some((x, y)), Some((_, face))) =
                    (recovery::hook(&run.inputs[j].scene), f.face)
            {
                let dt = (run.inputs[j].observed - input.observed) as f64;
                if dt > 0. {
                    let ticks = (dt * 60. / 1e6).round().clamp(1., 3.) as usize;
                    pool.first[ticks - 1] += 1;
                }
                pool.launch_x.push(f64::from(x - ROOT_X));
                pool.launch_y.push(f64::from(y - face));
            }
            for (n, decision) in ds.iter().enumerate().take(contact).skip(j + 1) {
                if let (Some((x, y)), Some((u, w))) = (
                    recovery::hook(&run.inputs[n - 1].scene),
                    recovery::hook(&run.inputs[n].scene),
                ) && u > x
                    && w < y
                    && let Some(step @ 1..) = decision.evidence.progress
                {
                    let leg = (
                        f64::from(u - x) / f64::from(step),
                        f64::from(y - w) / f64::from(step),
                    );
                    pool.dx.push(leg.0);
                    if kind == 2 {
                        pool.transfers.push(leg);
                    } else {
                        pool.recovery.grapples.push(leg);
                    }
                }
            }
        }
        for j in contact..=k {
            let scene = &run.inputs[j].scene;
            if let (Some((x, y)), Some(lamp)) = (recovery::hook(scene), recovery::lamp(scene)) {
                pool.row.push(y as f64);
                if j > contact
                    && let (Some((px, _)), Some(pl)) = (
                        recovery::hook(&run.inputs[j - 1].scene),
                        recovery::lamp(&run.inputs[j - 1].scene),
                    )
                    && px > x
                    && pl > lamp
                {
                    pool.drift.push(f64::from((px - pl).abs_diff(x - lamp)));
                }
            }
        }
        let Some(j) = landing else {
            log(end, "swing-landing", "censored", at)?;
            continue;
        };
        if ds[k..=j].iter().any(|v| v.rush) {
            continue;
        }
        if run.verified && run.inputs[j].observed > up {
            pool.recovery.landed(kind, run.inputs[j].observed - up);
        }
        let (Some((x, _)), Some(v)) = (ds[k].frame.hook, ds[k].frame.motion.speed) else {
            continue;
        };
        let fast = v > 977.;
        if fast
            && !label_landings()?.contains(&[
                run.id.session as usize,
                run.id.run as usize,
                k,
                end,
                j,
            ])
        {
            log(j, "fast-landing", "unreviewed", at)?;
            continue;
        }
        log(
            j,
            "swing-landing",
            if fast {
                "pixel-contact"
            } else {
                "three-grounded"
            },
            at,
        )?;
        if let Some((p, _)) = physics::trajectory(v, Some(x)) {
            pool.swing.push(ds[j].frame.t - ds[k].frame.t - p.seconds);
        }
        for idx in end + 2..j {
            let current = ds[idx].frame;
            if let (Some((_, y)), Some((_, prev)), Some(speed)) =
                (current.feet, ds[idx - 1].frame.feet, current.motion.speed)
                && y > prev
                && current.face.is_some()
                && (356..580).contains(&y)
                && prev > 0
                && ds[idx - 2].frame.feet.is_some_and(|(_, foot)| foot <= prev)
            {
                pool.descent.push(Contact {
                    session: run.id.session,
                    run: run.id.run,
                    frame: idx,
                    landing: j,
                    fast,
                    feet: y,
                    ticks: (ds[j].frame.t - current.t) * 60.,
                    speed,
                });
            }
        }
    }
    pool.attempts += 1;
    Ok(())
}

// Bin medians are a robust short-horizon approximation to foot contact.
// The independent, reviewed high-speed landings are scored by flight.
fn fit_descent(pool: &Pool) -> ([f64; 4], f64) {
    let mut knots = [0.; 4];
    for i in 0..4 {
        let v: Vec<_> = pool
            .descent
            .iter()
            .filter(|p| model::descent_bin(p.feet) == i)
            .map(|p| p.ticks)
            .collect();
        knots[i] = if i == 0 {
            median(&v)
        } else {
            median(&v).min(knots[i - 1])
        };
    }
    // Each landing gets one vote. The error interval must cover the
    // most difficult supported observation of a flight, not the median
    // of its many correlated frames. Include half a sampled step.
    let mut worst = std::collections::BTreeMap::<_, f64>::new();
    for p in &pool.descent {
        let e = worst.entry((p.session, p.run, p.landing)).or_default();
        *e = e.max((knots[model::descent_bin(p.feet)] - p.ticks).abs());
    }
    (
        knots,
        quantile(&worst.into_values().collect::<Vec<_>>(), 0.975) + 0.5,
    )
}

fn flights(rows: &[Contact], knots: [f64; 4], bound: f64, fast: bool) -> (u32, u32) {
    let mut errors = std::collections::BTreeMap::<_, f64>::new();
    for p in rows.iter().filter(|p| p.fast == fast) {
        let miss = (p.ticks - knots[model::descent_bin(p.feet)]).abs();
        let worst = errors.entry((p.session, p.run, p.landing)).or_default();
        *worst = worst.max(miss);
    }
    (
        errors.len() as u32,
        errors.values().filter(|&&e| e <= bound).count() as u32,
    )
}

type Step = (f64, bool, usize, usize, f64);
type Steps = Vec<Step>;
fn transitions(ds: &[Decision]) -> Steps {
    let mut steps = Vec::new();
    for w in ds.windows(2) {
        if let (Some(v), Some(p), Some(n)) = (
            w[0].frame.motion.speed,
            w[0].evidence.progress,
            w[1].evidence.progress,
        ) && w[0].rush == w[1].rush
            && w.iter().all(|d| d.frame.active && !d.evidence.ambiguous)
        {
            steps.push((
                v,
                w[0].rush,
                p.min(2) as usize,
                n as usize,
                w[1].frame.t - w[0].frame.t,
            ));
        }
    }
    steps
}
fn hist(seq: &[Step], split: f64) -> Counts {
    let mut c = [[0; 4]; ROWS];
    for &(v, r, p, n, _) in seq {
        c[model::context(v, r, split) * 3 + p][n] += 1;
    }
    c
}

pub(super) fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut f = crate::recording::create_output(path)?;
    f.write_all(&serde_json::to_vec_pretty(value)?)?;
    f.flush()?;
    Ok(())
}

fn tune(base: &Distribution, dev: &[Steps], split: f64) -> (f64, f64, f64, f64) {
    let mut best = (f64::INFINITY, 0., 0.);
    // Search prior effective sample sizes on a subsequent session only.
    // Jointly fit the time constant and prior mass. A tuning run
    // replays the same score-before-update order as the online filter.
    for horizon in [0.125, 0.25, 0.5, 1., 2., 4., 6., 12.] {
        for strength in [1., 2., 4., 8., 32., 128.] {
            let mut risk = 0.;
            for run in dev {
                let mut c = [[0.; 4]; ROWS];
                let mut sum = 0.;
                let mut prev = None;
                for &(v, r, p, n, dt) in run {
                    if prev.is_some_and(|b| b != r) {
                        c = [[0.; 4]; ROWS];
                    }
                    prev = Some(r);
                    let row = model::context(v, r, split) * 3 + p;
                    let den = strength + c[row].iter().sum::<f64>();
                    for i in 0..4 {
                        let q = (base[row][i] * strength + c[row][i]) / den;
                        sum += (q - f64::from(i == n)).powi(2);
                    }
                    let decay = (-dt / horizon).exp();
                    for value in c.iter_mut().flatten() {
                        *value *= decay;
                    }
                    c[row][n] += 1.;
                }
                risk += sum / run.len().max(1) as f64;
            }
            if risk < best.0 {
                best = (risk, strength, horizon);
            }
        }
    }
    let mut variations = vec![];
    let mut losses = vec![];
    for run in dev {
        let counts = hist(run, split);
        losses.push(loss(base, &counts));
        for (j, &r) in counts.iter().enumerate() {
            if r.iter().sum::<u32>() as f64 >= best.1 {
                let q = model::probabilities(r);
                variations.extend((0..4).map(|k| (q[k] - base[j][k]).abs()));
            }
        }
    }
    let shift = if variations.is_empty() {
        0.
    } else {
        quantile(&variations, 0.9)
    };
    (best.1, best.2, shift, error(&losses, median(&losses), 0.5))
}

// Estimate the through-origin score equation by maximum consensus
// over independent training attempts. This tolerates bad HUD digits
// without changing, imputing or discarding the published score.
#[derive(Serialize)]
struct ResultCard {
    session: u32,
    run: u32,
    features: [f64; 3],
    score: f64,
}
impl ResultCard {
    fn error(&self, w: [f64; 3]) -> f64 {
        (self.score - self.features.iter().zip(w).map(|(x, c)| x * c).sum::<f64>()).abs()
    }
}
fn det(m: [[f64; 3]; 3]) -> f64 {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
}
fn payouts(rows: &[ResultCard]) -> Result<[f64; 3]> {
    let mut best = None;
    let mut correct = 0;
    for i in 0..rows.len() {
        for j in 0..i {
            for k in 0..j {
                let sample = [&rows[k], &rows[j], &rows[i]];
                let matrix = sample.map(|r| r.features);
                let denominator = det(matrix);
                if denominator == 0. {
                    continue;
                }
                let w = std::array::from_fn(|col| {
                    let mut m = matrix;
                    for r in 0..3 {
                        m[r][col] = sample[r].score;
                    }
                    (det(m) / denominator).round()
                });
                if w.iter().any(|v| !v.is_finite() || *v <= 0.) {
                    continue;
                }
                let hits = rows.iter().filter(|r| r.error(w) == 0.).count();
                if hits > correct {
                    correct = hits;
                    best = Some(w);
                }
            }
        }
    }
    ensure!(
        correct > rows.len() / 2,
        "score equation lacks majority support"
    );
    best.context("no independent result cards")
}

// Fit cross-attempt persistence separately from in-run adaptation.
// Weight each pair by inverse sampling variance. A single observation
// in a rare context should not outweigh thousands of supported steps.
// No cross-session pairs or validation sessions enter this fit.
fn persistence(
    history: &[Steps],
    index: &Manifest,
    split: f64,
    prior: &Distribution,
    strength: f64,
) -> f64 {
    let (mut cross, mut square) = (0., 0.);
    for (i, runs) in history.windows(2).enumerate() {
        if index.archives[i + 1].id.run == 1 {
            continue;
        }
        let a = hist(&runs[0][..runs[0].len() / 2], split);
        let b = hist(&runs[1], split);
        for r in 0..ROWS {
            let n = f64::from(a[r].iter().sum::<u32>());
            let m = f64::from(b[r].iter().sum::<u32>());
            if n == 0. || m == 0. {
                continue;
            }
            for k in 0..4 {
                let x = (f64::from(a[r][k]) - n * prior[r][k]) / (strength + n);
                let y = (f64::from(b[r][k]) - m * prior[r][k]) / (strength + m);
                let weight = n * m / (n + m);
                cross += weight * x * y;
                square += weight * x * x;
            }
        }
    }
    // A run contributes at most the mass of the offline prior.
    if square > 0. {
        (cross / square).clamp(0., 0.5)
    } else {
        0.
    }
}

// The launch table models chandelier transfers. Initial grapples have
// a steeper angle and often start below the old detector crop. Including
// them here made the transfer angle depend on which grapples were seen.
fn transfer_rise(legs: &[(f64, f64)], dx: f64, error_x: f64) -> Result<(f64, f64)> {
    let rises: Vec<_> = legs
        .iter()
        .filter_map(|&(x, y)| ((x - dx).abs() <= error_x).then_some(y))
        .collect();
    ensure!(!rises.is_empty(), "no consistent transfer legs");
    let dy = median(&rises);
    Ok((dy, error(&rises, dy, 0.975)))
}

pub fn fit(opts: Fit) -> Result<()> {
    let index = Manifest::read(&opts.manifest)?;
    ensure!(!opts.output.exists(), "choose a new output version");
    fs::create_dir_all(&opts.output)?;
    let output = &opts.output;
    super::inventory::write(output)?;
    let mut log = BufWriter::new(crate::recording::create_output(&output.join("events.csv"))?);
    writeln!(
        log,
        "session,attempt,frame,capture_us,observed_us,event,provenance,dispatch_us,hp_change"
    )?;
    let mut train = Pool::default();
    let mut develop = Pool::default();
    let mut validation = Pool::default();
    let mut history = Vec::new();
    let mut guard = Vec::new();
    let mut identity = blake3::Hasher::new();
    identity.update(recovery::METHOD.as_bytes());
    identity.update(transfer::METHOD.as_bytes());
    let mut motion = super::motion::Review::default();
    let mut hazards = super::hazards::Review::default();
    let mut launches = launch::Samples::default();
    if opts.launch_geometry {
        identity.update(launch::METHOD.as_bytes());
    }
    for labels in [
        super::motion::LANDINGS,
        super::motion::CONTACTS,
        super::motion::LAMPS,
        super::reviewed::CONTACTS,
        super::reviewed::HAZARDS,
        include_str!("landings.csv"),
        recovery::GEOMETRY,
    ] {
        // These reviewed labels belong to the historical split only.
        for (i, line) in labels.lines().enumerate() {
            if i == 0
                || line
                    .split(',')
                    .next()
                    .context("missing label session")?
                    .parse::<u32>()?
                    <= opts.train_through + 1
            {
                identity.update(line.as_bytes());
                identity.update(b"\n");
            }
        }
    }
    let mut splits = vec![];
    let mut counters = vec![];
    for archive in &index.archives {
        let s = archive.id.session;
        let run = corpus::load(archive).with_context(|| archive.id.name())?;
        let mut gold = CounterCheck::default();
        let mut silver = CounterCheck::default();
        for (input, &[old_gold, old_silver]) in run.inputs.iter().zip(&run.recorded_coins) {
            let s = &input.scene;
            gold.observe(old_gold, s.gold);
            silver.observe(old_silver, s.silver);
        }
        counters.push(serde_json::json!({"id":run.id,"gold":gold,"silver":silver}));
        hazards.add(&run)?;
        let mut c = Controller::new(Policy::predictive(true));
        let ds = run
            .inputs
            .iter()
            .map(|p| c.step(&p.scene, p.capture, p.observed, p.focus))
            .collect::<Vec<_>>();
        motion.add(&run, &ds)?;
        if opts.launch_geometry {
            launches.observe(&run, &ds);
        }
        let split = if s <= opts.train_through {
            history.push(transitions(&ds));
            events(&run, &ds, &mut train, &mut log)?;
            "training"
        } else if s == opts.train_through + 1 {
            guard.push(transitions(&ds));
            events(&run, &ds, &mut develop, &mut log)?;
            "development"
        } else {
            events(&run, &ds, &mut validation, &mut log)?;
            if s >= 33 {
                "inspected-regression"
            } else {
                "validation"
            }
        };
        if opts.launch_geometry || s <= opts.train_through + 1 {
            identity.update(archive.archive_blake3.as_bytes());
            identity.update(archive.observations_blake3.as_bytes());
            identity.update(archive.scenes_blake3.as_bytes());
        }
        splits.push((archive.id, split));
    }
    log.flush()?;
    ensure!(
        train.intervals.iter().any(|e| e.3)
            && !train.speeds.is_empty()
            && !train.damage.is_empty()
            && !train.heal.is_empty()
            && !train.drain.is_empty()
            && median(&train.drain) > 0.
            && !train.margin.is_empty()
            && !train.radius.is_empty()
            && !train.dx.is_empty()
            && !train.offset.is_empty()
            && !train.transfer_x.is_empty()
            && !train.drift.is_empty()
            && !train.cross.is_empty()
            && !train.launch_y.is_empty()
            && (0..4).all(|i| train
                .descent
                .iter()
                .any(|p| model::descent_bin(p.feet) == i))
            && !guard.is_empty()
            && !train.steps.is_empty()
            && !train.swing.is_empty()
            && !train.jump.is_empty()
            && train.response.iter().all(|a| !a.is_empty())
            && !train.first.iter().all(|&n| n == 0),
        "insufficient supported events"
    );
    let split = median(&train.speeds);
    let counts = totals(&history.iter().map(|s| hist(s, split)).collect::<Vec<_>>());
    let guards = totals(&guard.iter().map(|s| hist(s, split)).collect::<Vec<_>>());
    let cadence = counts.map(model::probabilities);
    let (prior_strength, decay_seconds, max_shift, guard_tolerance) = tune(&cadence, &guard, split);
    let interval = |repeat: bool| {
        std::array::from_fn(|c| {
            let mut v = train
                .intervals
                .iter()
                .filter(|(s, r, _, dup)| (!repeat || *dup) && model::context(*s, *r, split) == c)
                .map(|a| a.2 as f64)
                .collect::<Vec<_>>();
            if v.len() < 32 {
                v = train
                    .intervals
                    .iter()
                    .filter(|p| !repeat || p.3)
                    .map(|p| p.2 as f64)
                    .collect();
            }
            quantile(&v, if repeat { 0.99 } else { 0.95 }) as u32
        })
    };
    let (fall_ticks, fall_error) = fit_descent(&train);
    let (fast_train, _) = flights(&train.descent, fall_ticks, fall_error, true);
    let (fast_validation, fast_covered) = flights(&develop.descent, fall_ticks, fall_error, true);
    let cross = median(&train.cross);
    let row = median(&train.row);
    let jump = median(&train.jump);
    let swing = median(&train.swing);
    let launch_dy = median(&train.launch_y);
    let damage = median(&train.damage);
    let weights = payouts(&train.scores)?;
    ensure!(
        !train.rush_yield.is_empty() && !train.magnet.is_empty(),
        "no measured item rewards"
    );
    let hp = median(
        &train
            .scores
            .iter()
            .map(|card| card.score / weights[2] / 100.)
            .collect::<Vec<_>>(),
    );
    let payout = |observations: &[(i32, i32)]| {
        median(
            &observations
                .iter()
                .map(|&(gold, silver)| {
                    f64::from(gold) * weights[1] / weights[2] + f64::from(silver)
                })
                .collect::<Vec<_>>(),
        )
    };
    // A miscounted advance scales both coordinates. Fit vertical
    // uncertainty from legs whose horizontal increment agrees with
    // the independently measured near-constant outward speed.
    let hook_dx = median(&train.dx);
    let x_error = error(&train.dx, hook_dx, 0.995);
    let geometry = transfer::Geometry {
        launch_dx: median(&train.launch_x),
        hook_dx,
        hook_error: x_error,
        scroll_error: quantile(&train.scroll, 0.95),
    };
    let transfer = train.transfer.report(&geometry);
    let launch = opts
        .launch_geometry
        .then(|| launches.fit(&geometry, output))
        .transpose()?;
    let (hook_dy, y_error) = transfer_rise(&train.transfers, hook_dx, x_error)?;
    let widths = recovery::widths(opts.train_through)?;
    let recovery = train.recovery.fit(hook_dx, x_error)?;
    let measured = train.review.fit(
        [x_error, y_error],
        [hp, payout(&train.magnet), payout(&train.rush_yield)],
        [
            quantile(&train.pickup_y, 0.025),
            quantile(&train.pickup_y, 0.975),
        ],
    )?;
    let body = hazards.fit(opts.train_through)?;
    let motion_fit = motion.fit(opts.train_through);
    let m = ModelSnapshot {
        handoff: None,
        rush_entry: None,
        schema: if opts.launch_geometry { 10 } else { 9 },
        shots: None,
        detector: model::detector(),
        size: [960, 740],
        training: identity.finalize().to_hex().to_string(),
        train_through: opts.train_through,
        development_through: opts.train_through + 1,
        cutoff_px_s: split,
        counts,
        guards,
        cadence,
        prior_strength,
        decay_seconds,
        carry_fraction: persistence(&history, &index, split, &cadence, prior_strength),
        max_shift,
        guard_tolerance,
        repeat_us: interval(true),
        interval_us: interval(false),
        support: Evidence {
            attempts: train.attempts,
            repeats: train.intervals.iter().filter(|p| p.3).count() as u32,
            shots: train.settle.len() as u32,
            overlaps: train.cross.len() as u32,
            jumps: train.jump.len() as u32,
            landings: train.swing.len() as u32,
            fast_train,
            fast_validation,
            fast_covered,
            damage: train.damage.len() as u32,
            heals: train.heal.len() as u32,
        },
        physics: Profile {
            collection: None,
            recovery: Some(recovery),
            motion: Some(motion_fit),
            body: Some(body),
            measured: Some(measured),
            cross_offset: cross,
            cross_spread: error(&train.cross, cross, 0.975),
            cross_step: quantile(&train.steps, 0.99),
            scroll_error: geometry.scroll_error,
            hook_dx,
            hook_dy,
            hook_offset: quantile(&train.offset, 0.995),
            hook_drift: quantile(&train.drift, 0.99),
            hook_width: median(&widths),
            hook_row: row,
            row_error: error(&train.row, row, 0.99),
            transfer_x_max: quantile(&train.transfer_x, 1.),
            launch_dx: geometry.launch_dx,
            launch_dy,
            launch_spread: error(&train.launch_y, launch_dy, 0.9),
            first_ticks: train
                .first
                .map(|v| f64::from(v) / f64::from(train.first.iter().sum::<u32>())),
            transfer_ticks: Some(transfer.fit()?),
            launch: launch.as_ref().map(|(model, _)| *model),
            response_us: std::array::from_fn(|i| median(&train.response[i])),
            settle_us: quantile(&train.settle, 0.99),
            tap_visibility_us: quantile(&train.response[0], 0.975),
            jump_duration: jump,
            jump_error: error(&train.jump, jump, 0.95),
            swing_bias: swing,
            swing_error: error(&train.swing, swing, 0.95),
            fall_ticks,
            fall_error,
            max_descent_speed: quantile(
                &train.descent.iter().map(|c| c.speed).collect::<Vec<_>>(),
                0.999,
            ),
            heal: median(&train.heal),
            damage,
            drain: median(&train.drain),
            score_per_m: weights[0],
            gold: weights[1],
            silver: weights[2],
            pickup_radius: median(&train.radius),
            hazard_margin: median(&train.margin),
            hit_weight: damage / median(&train.drain),
        },
    };
    m.validate()?;
    let validation_error = flights(&validation.descent, fall_ticks, fall_error, true);
    let cards = train
        .scores
        .iter()
        .chain(&develop.scores)
        .chain(&validation.scores)
        .map(|c| serde_json::json!({"source":c,"error":c.error(weights)}))
        .collect::<Vec<_>>();
    let report = serde_json::json!({
        "launch_geometry":launch.map(|(_, report)| report),
        "transfer_ticks":{
            "method":transfer::METHOD,
            "training":transfer,
            "development":develop.transfer.report(&geometry),
            "validation":validation.transfer.report(&geometry)
        },
        "recovery":{
            "method":recovery::METHOD,
            "mask_labels":recovery::GEOMETRY,
            "training_width_samples":widths.len(),
            "first_labels":recovery::FIRST,
            "marker_order":["rising","descending"],
            "visibility_order":["marker only","partial","full"],
            "training":train.recovery.report(recovery),
            "development":develop.recovery.report(recovery),
            "validation":validation.recovery.report(recovery)
        },
        "motion":motion.report(motion_fit,m.physics.scroll_error),
        "hazards":{"review":hazards, "contact_counts":hazards.evaluate(body),"contact_pad_xy":body,
            "count_order":["tp","fn","fp","tn","unmeasurable"],"classes":["laser","obstacle"],
            "scene_label_hash":blake3::hash(super::hazards::SCENES.replace("\r\n","\n").as_bytes()).to_hex().to_string()},
        "reviewed":{"training":train.review,"development":develop.review,"validation":validation.review,
         "development_contact_brier":develop.review.score(measured),"validation_contact_brier":validation.review.score(measured),
         "contact_labels":super::reviewed::CONTACTS,"hazard_labels":super::reviewed::HAZARDS,
         "magnet_events":train.magnet.len(),"rush_events":train.rush_yield.len()},
        "score_validation":cards,
        "coin_readings":counters,
        "version":m.id(),"splits":splits,"train":m.support,"fast_validation_covered_total":[validation_error.1,validation_error.0],
        "units":"reference pixels, seconds, 60 Hz ticks, microseconds and HP percentage points",
        "landing_labels":include_str!("landings.csv"),"calibration":"grouped medians, robust quantiles, conditional progress counts; use broad priors on sparse contexts",
        "source":index,"command":std::env::args().collect::<Vec<_>>()
    });
    save(&output.join("report.json"), &report)?;
    save(&output.join("model.json"), &m)?;
    println!(
        "Fitted {} with {:?}. Reviewed fast landings beyond development: {:?}",
        m.id(),
        m.support,
        validation_error
    );
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/fit.rs"]
mod tests;
