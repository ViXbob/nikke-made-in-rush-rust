//! One decision under shared timing and motion hypotheses. These are
//! estimates of geometric window survival, not probabilities of a latch.
mod gap;
pub(in crate::control) mod grapple;
pub(super) mod risk;
use super::{Continuation, INPUT_DELAY, Outcome, TICK, route};
use crate::control::Decision;
use crate::physics::{self, Frame, ROOT_X};
use crate::vision::{Scene, kind::*};
pub(in crate::control) use gap::{MAX_POSE_AGE, partial_rescue, rescue};
#[cfg(test)]
pub(crate) use gap::{begin_window, take_window};

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Score {
    pub fatal: f64,
    pub lost: f64,
    pub value: f64,
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Forecast {
    pub descent: &'static str,
    pub support: &'static str,
    pub alternative: Option<crate::control::Action>,
    pub(super) measured: bool,
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Comparison {
    pub grapple: Option<grapple::Assessment>,
    pub collection: Option<physics::collection::Reward>,
    /// Only a hypothetical second tick would close the window. Unlike
    /// measured skips, two recent single advances leave time to replan.
    pub projected_skip: bool,
    pub forecast: Forecast,
    pub rank: super::rank::Ranking,
    pub gap: gap::Assessment,
    pub now: Score,
    pub wait: Score,
    pub reason: &'static str,
    pub advance: bool,
    pub supported: bool,
    pub scenarios: u8,
}

impl Score {
    fn add(&mut self, weight: f64, reachable: bool, lethal: bool, value: f64, damage: f64) {
        if !reachable {
            self.lost += weight;
            if lethal {
                self.fatal += weight;
                return;
            }
        }
        self.value += weight * (value - if reachable { 0. } else { damage });
    }
}

/// Check the transfer angle at dispatch, including motion between
/// seeing a pose and issuing the input.
fn reachable(x: i32, y: i32, time: f64, speed: f64, vertical: f64) -> bool {
    let target = x - (speed * time).round() as i32;
    let face = y + (vertical * time).round() as i32;
    target >= 397 && route::transfer_aligned(target, face, speed)
}

pub(in crate::control) fn evaluate(
    scene: &Scene,
    samples: &[Frame; 3],
    d: Decision,
    x: i32,
    v: f64,
) -> Comparison {
    let mut result = Comparison {
        reason: "no-evidence",
        forecast: d.comparison.forecast,
        gap: d.comparison.gap,
        ..Default::default()
    };
    let [a, b, f] = *samples;
    let e = d.evidence;
    if d.rush
        || !d.frame.active
        || d.frame.hook.is_some()
        || d.anchor != Some(x)
        || f.t != d.frame.t
        || f.anchor != Some(x)
        || e.target.is_none()
        || e.ambiguous
        || e.progress == Some(0)
        || e.age > 0.07
        || e.modes[0] > 0.25
    {
        return result;
    }
    let gap = scene
        .objects()
        .iter()
        .any(|m| m.kind == GAP && m.left <= ROOT_X && m.right >= x);
    let laser = route::laser_crossing(scene, x) && !d.shield;
    if !(gap || laser) {
        result.reason = "no-hazard";
        return result;
    }
    let height = |p: Frame| {
        if f.face.is_some() {
            p.face.map(|q| q.1)
        } else {
            p.healing_y
        }
    };
    let (Some(y0), Some(y1), Some(y), Some(x0), Some(x1)) =
        (height(a), height(b), height(f), a.anchor, b.anchor)
    else {
        return result;
    };
    if f.face.is_none()
        && (!route::healing_descent(scene, samples, Some(x))
            || samples.iter().any(|p| p.face.is_some() || p.feet.is_some()))
    {
        return result;
    }
    let dt = f.t - a.t;
    if !(0.015..=0.080).contains(&dt)
        || !(1..=55).contains(&(x0 - x1))
        || !(1..=55).contains(&(x1 - x))
        || y0 >= y1
        || y1 >= y
        || !(400..=730).contains(&x)
    {
        result.reason = "motion";
        return result;
    }
    let context = Continuation::new(
        e.learned.filter(|_| d.comparison.forecast.measured),
        true,
        false,
        None,
    );
    result.supported = context.project(v, x, context.delay).is_some();
    // Do not extrapolate a swing outside its fit. A marginal speed can
    // still have an in-support timing scenario. Require overlap with the
    // measured speed interval and the observed high-speed neighborhood.
    let dv = (e.sigma / dt).clamp(4., 32.);
    // Live-30 measured successful transfers through 1,010 px/s. This
    // extends the timing check only, never the fitted landing curve.
    let overlap = v <= 1010. && context.at_speed(v - dv, x, v * context.delay).is_ok();
    if !result.supported && !overlap {
        result.reason = "outside-fit";
        return result;
    }

    // A repeated image consumes wall time without advancing the swing.
    // Cross-check elapsed time against the same chandelier when a long
    // interval spans only one visible tick of motion.
    let displacement = f64::from(x0 - x);
    let double_step = 1.5 * v * TICK;
    let single_steps = e.progress == Some(1)
        && [x0 - x1, x1 - x]
            .iter()
            .all(|&dx| (0.5 * v * TICK..double_step).contains(&f64::from(dx)));
    let repeated = e.last_repeat.is_some_and(|t| a.t < t && t < f.t);
    let ahead = displacement - v * dt > (v * TICK / 3.).max(3. * e.sigma);
    let behind = v * dt > displacement + 3. * e.sigma;
    let delayed = gap
        && f.face.is_some()
        && single_steps
        && repeated
        && e.cadence[0] + e.cadence[2] + e.cadence[3] >= 0.40
        && behind;
    let elapsed = if delayed || (gap && !result.supported && behind) {
        displacement / v
    } else {
        dt
    };
    let vy = (f64::from(y - y0) / elapsed).min(1100.);
    let spread = (e.spread + e.sigma).clamp(3., 14.);
    let base = Outcome::initial(scene, e).utility();
    let fatal = gap || (laser && e.hp.is_some_and(|hp| hp <= 10));
    let damage = if laser { 48. } else { 0. };
    // Same first action for all outcomes. Repeat implies waiting for
    // the next distinct image. INPUT_DELAY already includes dispatch.
    let reachable = |time: f64, speed: f64, vertical: f64| reachable(x, y, time, speed, vertical);
    // Just beyond the swing fit, use the observed fast compressed
    // sequences (live-23 through live-25) if the short local history
    // understates skip risk. Two single steps preceded each forecast.
    let compressed = gap && !result.supported && v >= 800. && single_steps && ahead;
    let unified = d.comparison.gap.risk.is_some();
    let weights = if !unified && compressed && e.cadence[2] + e.cadence[3] < 27. / 312. {
        [5., 280., 27., 0.].map(|n| n / 312.)
    } else {
        e.cadence
    };
    for (ticks, weight) in weights.into_iter().enumerate() {
        let delay = if ticks == 0 {
            2. * TICK
        } else {
            ticks as f64 * TICK
        };
        for (z, w) in [(-1., 0.2), (0., 0.6), (1., 0.2)] {
            let speed = v + dv * z;
            let vertical = vy + z * spread * 10.;
            let dispatch = INPUT_DELAY + z * 0.002;
            let now = reachable(dispatch, speed, vertical);
            let wait = reachable(dispatch + delay, speed, vertical);
            result.now.add(weight * w, now, fatal, base, damage);
            result.wait.add(weight * w, wait, fatal, base, damage);
            result.scenarios += 1;
        }
    }
    let timing = || {
        if unified {
            // Eligibility only. The ranker prices a miss and the wait
            // branch before accepting an early transfer.
            return result.wait.lost > result.now.lost;
        }
        let safer = result.now.fatal + 0.08 < result.wait.fatal;
        let similar = (result.now.fatal - result.wait.fatal).abs() <= 0.08;
        safer || (similar && result.now.value > result.wait.value + 4.)
    };
    // Inside the normal band the beam still accounts for the full route.
    // Outside it, only advance a shot if the next ordinary tick cannot
    // enter normal range and dispatch remains robust to timing error.
    // A measured multi-tick advance can recur after a duplicate.
    // Treat that as a contested last opportunity only when both lamp
    // displacement and scene progress agree and waiting is risky.
    let marker_error = if f.face.is_none() { spread } else { 0. };
    let next = f64::from(y) + marker_error + vy * (INPUT_DELAY + TICK);
    let multi_tick =
        gap && e.progress.is_some_and(|ticks| ticks >= 2) && f64::from(x1 - x) > double_step;
    // A second large displacement can take the lamp past the angular
    // limit even while Ade is above the absolute height cutoff.
    let repeated_skip = repeated
        && ahead
        && f64::from(x0 - x1) > double_step
        && !reachable(INPUT_DELAY + 2. * TICK, v, vy);
    let skipped = multi_tick
        && result.wait.lost >= 0.40
        && (repeated_skip || next + spread * 10. * (INPUT_DELAY + TICK) >= 425.);
    // Two callbacks can cover more world travel than their timestamps
    // imply. At a marginal speed, a one-third tick discrepancy warrants
    // checking a second tick of descent before deciding to wait.
    let at_limit = next >= 425. || skipped || ((compressed || delayed) && next + vy * TICK >= 425.);
    result.advance = x - (v * TICK).round() as i32 > 610
        && at_limit
        && result.now.lost < 0.25
        && reachable(INPUT_DELAY, v, vy)
        && timing();
    result.projected_skip = unified && result.advance && compressed && next < 425.;
    result.reason = if result.advance {
        "window-closing"
    } else {
        "compare"
    };
    result
}

/// Compare continuing a measured projectile with releasing over a
/// visible hazard. Deadline checks stay in Flight even for an ideal fit.
pub(in crate::control) fn projectile(
    scene: &Scene,
    f: Frame,
    e: crate::control::belief::Estimate,
    held: f64,
) -> Comparison {
    let mut cmp = Comparison {
        reason: "projectile-rejected",
        ..Default::default()
    };
    let (Some(lamp), Some((x, y)), Some(v)) = (f.anchor, f.hook, f.motion.speed) else {
        return cmp;
    };
    let gap = scene
        .objects()
        .iter()
        .any(|m| m.kind == GAP && m.left <= ROOT_X && m.right >= lamp);
    let beam = route::laser_crossing(scene, lamp) && scene.find(BUBBLE).is_none();
    if !e.projectile
        || e.ambiguous
        || e.target.is_none()
        || held > 0.100
        || e.learned.filter(|m| m.schema >= 6).map_or(y >= 238, |m| {
            f64::from(y) >= m.profile.hook_row - m.profile.row_error
        })
        || x >= lamp
        || !(gap || beam)
    {
        return cmp;
    }
    let base = Outcome::initial(scene, e).utility();
    let fatal = gap || e.hp.is_none_or(|hp| hp <= 10);
    let damage = if beam { 48. } else { 0. };
    // Use the observed 38 px/tick hook speed and a closing lamp.
    // Even a predicted intercept must leave time for measured settling.
    let travel = f64::from((lamp - x - 75).max(0)) / (38. / TICK + v);
    for (ticks, w) in e.cadence.into_iter().enumerate() {
        let next = if ticks == 0 { 2. } else { ticks as f64 };
        let remaining = travel.max(next * TICK);
        cmp.now
            .add(w, held + remaining <= 0.135, fatal, base, damage);
        cmp.wait.add(w, false, fatal, base, damage);
        cmp.scenarios += 1;
    }
    cmp.supported = true;
    cmp.advance =
        cmp.now.lost < 0.5 && (cmp.now.fatal < cmp.wait.fatal || cmp.now.value > cmp.wait.value);
    cmp.reason = if cmp.advance {
        "hold-projectile"
    } else {
        "release-projectile"
    };
    cmp
}
