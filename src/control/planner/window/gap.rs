//! One remaining shot on a measured gap. Compare the same immediate
//! action across all launch responses, including misses in the denominator.
use super::{Decision, Frame, ROOT_X, Scene, physics, risk, route};
use crate::control::Action;
use crate::vision::kind::ANCHOR;
use physics::{
    Prediction,
    projectile::{self, Hit},
};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Coverage {
    pub core: f64,
    pub possible: f64,
    pub unknown: f64,
    // One bit per first-visible response tick. Only meaningful for
    // an individual launch, before averaging over future observations.
    responses: u8,
    // Outbound contact and the subsequent swing have different support.
    // Preserve both even when the legacy comparison abstains.
    pub(super) shot: risk::Shot,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Assessment {
    pub risk: Option<risk::Pair>,
    pub coast: route::Coast,
    pub now: Coverage,
    pub wait: Coverage,
    pub fire: bool,
    pub selected: bool,
    pub reason: &'static str,
    pub margin: i32,
    pub contact: f64,
    pub miss: f64,
    pub delay: usize,
    pub short: bool,
    pub descent_error: f64,
    /// Highest possible coverage at any delayed launch, only when all
    /// later responses already intersect now and no core shot exists.
    pub marginal_limit: Option<f64>,
}

// One decision is followed by one, two or three ticks to the first
// outward sample. Counts use non-Rush gap transfers in live-23..30.
const RESPONSE: [(usize, f64); 3] = [(1, 287. / 452.), (2, 141. / 452.), (3, 24. / 452.)];
const BAND: f64 = 0.08;

impl Coverage {
    // Can waiting recover any response that is already lost? Compare
    // against every delayed launch, including the most favorable one.
    // A supported core anywhere keeps the ordinary ranking in control.
    fn marginal_limit(self, later: &[Self]) -> Option<f64> {
        if self.core > 0. || self.unknown > 0. || self.responses == 0 || later.is_empty() {
            return None;
        }
        let mut best = 0.0_f64;
        for trial in later {
            if trial.core > 0. || trial.responses & !self.responses != 0 {
                return None;
            }
            best = best.max(trial.possible);
        }
        Some(best)
    }

    fn add(&mut self, other: Self, mass: f64) {
        self.core += mass * other.core;
        self.possible += mass * other.possible;
        self.unknown += mass * other.unknown;
    }

    fn better(self, other: Self, band: f64) -> bool {
        if (self.core - other.core).abs() > band {
            self.core > other.core
        } else {
            self.possible > other.possible + band
        }
    }
}

struct Descent {
    lamp: (i32, i32),
    speed: f64,
    y: f64,
    feet: f64,
    dy: f64,
    remaining: f64,
    model: Option<Prediction>,
    learned: Option<crate::control::learning::Forecast>,
    measured: bool,
}

impl Descent {
    fn forecast(&self, ticks: usize) -> f64 {
        // Recent measured descent corrects the fitted local slope. Blend
        // back toward the calibrated curve for the longer tail.
        let Some(model) = self.model else {
            return self.y + self.dy * ticks as f64;
        };
        let start = model.seconds - self.remaining / 60.;
        let dt = ticks as f64 / 60.;
        let fitted = model.feet_y(start + dt) - model.feet_y(start);
        let local = self.dy * ticks as f64;
        let w = (ticks as f64 / 10.).min(1.);
        self.y + local * (1. - w) + fitted.max(0.) * w
    }

    fn at(&self, scene: &Scene, wait: usize, out: &mut Assessment) -> Coverage {
        let mut score = Coverage::default();
        let response = self.learned.map_or(RESPONSE, |m| {
            std::array::from_fn(|i| (i + 1, m.profile.first_ticks[i]))
        });
        for (first, weight) in response {
            let launch = wait + first - 1;
            let y = self.forecast(launch);
            let hit = projectile::project(
                self.lamp,
                self.speed,
                y,
                self.feet + y - self.y,
                (launch + 1) as f64,
                self.remaining.min(wait as f64 + 0.135 * 60.),
                self.learned.map(|m| (m.schema, m.profile)),
            );
            if first == 1 && wait == 0 {
                out.miss = hit.separation;
            }
            let coast = (hit.hit != Hit::Miss)
                .then(|| self.continuation(scene, wait, hit.ticks))
                .flatten();
            if let Some(ticks) = self.learned.and_then(|m| m.profile.transfer_ticks) {
                score.shot.observe(ticks[first - 1], hit, coast);
            }
            if hit.hit == Hit::Miss || coast == Some(route::Coast::FatalGap) {
                continue;
            }
            if coast.is_none() {
                score.unknown += weight;
            } else if hit.hit == Hit::Core {
                score.core += weight;
            }
            if wait == 0 && out.contact == 0. {
                out.contact = hit.ticks;
            }
            score.possible += weight;
            if weight > 0. {
                score.responses |= 1 << (first - 1);
            }
        }
        score
    }

    fn continuation(&self, scene: &Scene, wait: usize, ticks: f64) -> Option<route::Coast> {
        // Forecast confirmation two steps after the first settled center.
        // This is conditional on a catch and cannot establish a latch.
        let settle = ticks.ceil() + 2.;
        let contact = super::super::Continuation::new(
            self.learned.filter(|_| self.measured),
            true,
            false,
            Some((settle - wait as f64) / 60.),
        );
        let (p, margin) = contact.project(self.speed, self.lamp.0, settle / 60.)?;
        let next = route::project(scene, self.speed, settle / 60. + p.seconds, margin);
        Some(route::coast(
            scene,
            next.x,
            (self.speed * margin).ceil() as i32,
        ))
    }
}

pub(in crate::control) fn rescue(
    scene: &Scene,
    samples: &[Frame; 3],
    d: Decision,
    v: f64,
    elapsed: f64,
    fit: Option<(Prediction, f64)>,
) -> Assessment {
    let mut result = Assessment {
        reason: "unverified-coast",
        ..Default::default()
    };
    let e = d.evidence;
    let [a, b, f] = *samples;
    let short = e
        .learned
        .and_then(|m| physics::descent::landing(samples, m));
    // A fit at latch time need not cover the current descent. Evaluate
    // the short forecast independently, retaining the wider uncertainty
    // when both intervals are available.
    let calibrated = e.learned.is_some_and(|m| m.profile.measured.is_some());
    let extended = fit.is_some_and(|(p, _)| p.fast())
        && e.learned
            .and_then(|m| m.profile.motion?.swing)
            .is_some_and(|p| p.supports(v));
    let unsupported_speed = !physics::swing_supported(v) && !extended;
    let (model, remaining, center) = if fit.is_none() || (calibrated && unsupported_speed) {
        let Some((center, pad, seconds)) = short else {
            if unsupported_speed && calibrated {
                result.reason = "unsupported-speed";
            }
            return result;
        };
        result.short = true;
        result.margin = pad;
        if let (Some((_, margin)), Some((other, _))) = (fit, d.landing) {
            result.margin =
                pad.max((center - other).abs() + (v * margin + 2. * e.sigma + 12.).ceil() as i32);
        }
        (None, seconds, center)
    } else if let (Some((model, margin)), Some((center, false))) = (fit, d.landing) {
        result.margin = (v * margin + 2. * e.sigma + 12.).ceil() as i32;
        if let Some((other, pad, _)) = short {
            // Widen to the union of the two supported intervals.
            result.margin = result.margin.max((center - other).abs() + pad);
        }
        (Some(model), model.seconds - elapsed, center)
    } else {
        return result;
    };
    result.coast = route::coast(scene, center, result.margin);
    let beam =
        calibrated && result.coast == route::Coast::Hazardous && f.laser_top.is_some() && !d.shield;
    if !(result.coast == route::Coast::FatalGap || beam)
        || remaining <= 0.
        || remaining > 1.
        || d.rush
        || scene.rush >= 0
        || scene.hp <= 0
    {
        return result;
    }
    let revised = e
        .learned
        .filter(|m| m.schema >= 7)
        .and_then(|m| physics::descent::measure(samples, m, e.spread, model.map(|p| (p, elapsed))));
    let sparse = e.target_samples == 2 && revised.is_some_and(|p| p.curve);
    result.reason = "unverified-lamp";
    let Some(x) = d.anchor else { return result };
    if !d.frame.active
        || d.frame.t != f.t
        || f.anchor != Some(x)
        || super::super::rank::hook_conflict(scene, &d, Action::Transfer)
        || e.ambiguous
        || e.target.is_none()
        || (e.target_samples < 3 && !sparse)
        || !matches!(e.progress, Some(1..))
        || e.age > 0.070
        || e.modes[0] > 0.25
        || (!result.short && unsupported_speed)
    {
        return result;
    }
    let mut lamps = scene
        .objects()
        .iter()
        .filter(|m| m.kind == ANCHOR && m.center().0 > ROOT_X + 100);
    let Some(lamp) = lamps.next().map(|m| m.center()) else {
        return result;
    };
    if lamps.next().is_some() || lamp.0 != x || lamp.1.abs_diff(287) > 5 {
        return result;
    }
    result.reason = "unverified-descent";
    let ordinary = || -> Option<f64> {
        if !(0.015..=0.080).contains(&(f.t - a.t))
            || samples
                .iter()
                .any(|p| !p.active || p.hook.is_some() || p.feet.is_none() || p.face.is_none())
        {
            return None;
        }
        let (Some(x0), Some(x1)) = (a.anchor, b.anchor) else {
            return None;
        };
        let [y0, y1, y] = samples.map(|p| p.face.unwrap().1);
        let [foot0, foot1, foot] = samples.map(|p| p.feet.unwrap().1);
        if y0 >= y1
            || y1 >= y
            || !(1..=55).contains(&(x0 - x1))
            || !(1..=55).contains(&(x1 - x))
            || foot <= foot0
            || foot1 < foot0 - 8
            || foot < foot1 - 8
            || f.grounded()
            || !(a.t < b.t && b.t < f.t)
            || !(266..=303).contains(&f.face.unwrap().0)
        {
            return None;
        }
        let ticks = (f64::from(x0 - x) * 60. / v).round().max(2.);
        let dy = f64::from(y - y0) / ticks;
        if !(5.0..=25.).contains(&dy) {
            return None;
        }
        Some(dy)
    };
    let dy = if let Some(rate) = ordinary().filter(|_| !sparse) {
        rate
    } else if let Some(p) = revised {
        result.descent_error = p.uncertainty;
        p.dy
    } else {
        return result;
    };
    let y = f.face.unwrap().1;
    let motion = Descent {
        lamp,
        speed: e.learned.map_or(v, |m| m.speed),
        learned: e.learned,
        measured: d.comparison.forecast.measured,
        y: y.into(),
        feet: f.feet.unwrap().1.into(),
        dy,
        remaining: remaining * 60.,
        model,
    };
    // At most 60 launches. Evaluate the entire supported interval before
    // treating the absence of a later hit as evidence for the last shot.
    let mut scores = [Coverage::default(); 61];
    let last = motion.remaining.floor() as usize;
    for (delay, score) in scores[..=last].iter_mut().enumerate() {
        *score = motion.at(scene, delay, &mut result);
    }
    result.now = scores[0];
    if result.coast == route::Coast::FatalGap
        && let Some(m) = e.learned.filter(|m| m.schema >= 9)
    {
        result.risk = risk::compare(&scores[..=last], m);
    }
    if e.learned.is_some_and(|m| m.schema >= 5)
        && result.coast == route::Coast::FatalGap
        && !result.short
        && matches!(e.progress, Some(2..))
    {
        result.marginal_limit = result.now.marginal_limit(&scores[1..last + 1]);
    }
    result.reason = "no-intercept";
    if result.now.possible == 0. && e.learned.is_none() {
        return result;
    }
    let [repeat, one, two, many] = e.learned.map_or(e.cadence, |m| m.cadence);
    // Use the observed next distinct step after repeats. Include the
    // measured longer tail rather than treating it as one more frame.
    let after_repeat = if let Some(m) = e.learned {
        // Condition on the next *distinct* advance after zero or more repeats.
        let [repeat, one, two, many] = m.after_repeat;
        if repeat >= 1. {
            result.reason = "unknown-cadence";
            return result;
        }
        [one, two, many].map(|w| w / (1. - repeat))
    } else if v >= 800. {
        [965. / 2070., 1104. / 2070., 1. / 2070.]
    } else {
        [2425. / 4665., 2208. / 4665., 32. / 4665.]
    };
    let weights = [
        one + repeat * after_repeat[0],
        two + repeat * after_repeat[1],
        many + repeat * after_repeat[2],
    ];
    for (i, mass) in weights.into_iter().enumerate() {
        let mut best = Coverage::default();
        // A future decision can condition on the new observation, never
        // on the unknown response time of a shot it has yet to make.
        for (delay, &score) in scores.iter().enumerate().take(last + 1).skip(i + 1) {
            if score.better(best, 0.) {
                best = score;
                if i == 0 {
                    result.delay = delay;
                }
            }
        }
        result.wait.add(best, mass);
    }
    if result.now.possible == 0. {
        return result;
    }
    if calibrated {
        // Phase 5.6 consumes coverage only. The common first-action
        // ranking owns the recommendation for both hazards and gaps.
        result.reason = "intercept-scored";
        return result;
    }
    let lost = scores[1..].iter().all(|s| s.possible == 0.);
    // Preserve an ordinary upcoming window when the outcome envelopes
    // overlap. Only preempt it when even the best delayed coverage falls
    // short of the immediate core, or no measured rescue remains.
    result.fire = if lost {
        result.reason = "last-resort-transfer";
        e.policy.rescue
    } else if result.now.core > 0.
        && result.now.better(result.wait, BAND)
        && result.wait.core == 0.
        && result.wait.possible + BAND < result.now.core
    {
        result.reason = "intercept-transfer";
        true
    } else {
        result.reason = "wait-intercept";
        false
    };
    result
}

#[cfg(test)]
#[path = "../../../../tests/unit/control/marginal.rs"]
mod tests;
