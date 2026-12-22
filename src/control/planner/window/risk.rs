//! One remaining transfer over a measured fatal gap. All response lags
//! belong to the same press. Only a future observation can change the
//! decision. Unobserved alternatives never inherit a recorded latch.
use super::{
    gap::{Coverage, MAX_POSE_AGE, Opportunity},
    route::Coast,
};
use crate::{
    control::{learning::Forecast, planner::rank::Risk},
    model::measured::Attachment,
    physics::projectile::{Hit, Intercept},
};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Shot {
    sampled: f64,
    swept: f64,
    possible: f64,
    unsupported: f64,
    unknown: f64,
    survival: Option<f64>,
    // Two trajectory residuals crossed with early and late timing.
    // The same index always means the same perturbation, even after WAIT.
    scenarios: Option<[f64; 4]>,
}

/// Sensitivity to the one-step rate at the observed sample size. Split
/// the late mass in the fitted ratio so each row remains normalized.
pub(super) fn timing_limits(row: [f64; 3], support: f64) -> [[f64; 3]; 2] {
    let [p, two, three] = row;
    let z = 1.96;
    let a = z * z / support;
    let center = (p + a / 2.) / (1. + a);
    let radius = (a * (p * (1. - p) + a / 4.)).sqrt() / (1. + a);
    let share = if two + three > 0. {
        three / (two + three)
    } else {
        0.
    };
    // Include the fitted value exactly, even at floating-point endpoints.
    [(center - radius).min(p), (center + radius).max(p)].map(|one| {
        let one = one.clamp(0., 1.);
        [one, (1. - one) * (1. - share), (1. - one) * share]
    })
}

impl Shot {
    /// A new observation could resolve a marginal or unsupported fitted
    /// path even when the reference geometry has no current crossing.
    pub(super) fn plausible(self) -> bool {
        self.possible > 0. || self.unsupported > 0.
    }

    pub(super) fn perturb(&mut self, weights: [f64; 2], escapes: [f64; 2]) {
        let values = self.scenarios.get_or_insert([0.; 4]);
        for (i, v) in values.iter_mut().enumerate() {
            *v += weights[i % 2] * escapes[i / 2];
        }
    }

    pub(super) fn predict(&mut self, weight: f64, path: Intercept, coast: Option<Coast>, hit: f64) {
        self.observe(weight, path, coast);
        let survival = self.survival.get_or_insert(0.);
        if coast != Some(Coast::FatalGap) {
            *survival += weight * hit;
            if path.hit == Hit::Miss {
                self.unknown += weight * hit;
            }
        }
    }

    pub(super) fn observe(&mut self, weight: f64, hit: Intercept, coast: Option<Coast>) {
        // On a miss the current coast is fatal. On a catch only a
        // demonstrated fatal continuation removes the escape. Censor
        // unobserved terrain after contact separately from the launch.
        if hit.hit == Hit::Miss {
            if hit.unsupported {
                self.unsupported += weight;
            }
            return;
        }
        if coast == Some(Coast::FatalGap) {
            return;
        }
        self.possible += weight;
        if hit.swept_inner {
            self.swept += weight;
        }
        if hit.hit == Hit::Core {
            self.sampled += weight;
        }
        if !matches!(coast, Some(Coast::Safe)) {
            self.unknown += weight;
        }
    }

    fn evaluate(self, prior: Attachment) -> Outcome {
        // P(miss) * 1 + P(attach) * P(fatal | attach). The pooled
        // dispatch prior is conditional on historical selection. Vary
        // contact support from sampled inner to outer, with the swept
        // inner path as the historical nominal geometry. A fitted hit
        // already includes attachment failures. Never charge them twice.
        let best = (self.possible * prior.upper + self.unsupported).min(1.);
        let supported = self.sampled * prior.lower;
        let survival = self
            .survival
            .unwrap_or(self.swept * prior.mean)
            .clamp(0., 1.);
        if let Some(escapes) = self.scenarios {
            return Outcome::paired(
                1. - survival,
                escapes.map(|s| 1. - s.clamp(0., 1.)),
                self.unknown,
            );
        }
        Outcome {
            loss: 1. - survival,
            lower: 1. - best.max(survival),
            upper: 1. - supported.min(survival),
            unknown: self.unknown,
            unspent: 0.,
            alternate: None,
            scenarios: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Outcome {
    pub loss: f64,
    pub lower: f64,
    pub upper: f64,
    pub unknown: f64,
    /// Mass reaching the fatal coast without an executable press.
    pub unspent: f64,
    alternate: Option<[f64; 5]>,
    scenarios: Option<[f64; 4]>,
}

impl Outcome {
    const EXPIRED: Self = Self {
        loss: 1.,
        lower: 1.,
        upper: 1.,
        unknown: 0.,
        unspent: 1.,
        alternate: None,
        scenarios: None,
    };

    fn paired(loss: f64, scenarios: [f64; 4], unknown: f64) -> Self {
        Self {
            loss,
            unspent: 0.,
            alternate: None,
            lower: scenarios.into_iter().fold(loss, f64::min),
            upper: scenarios.into_iter().fold(loss, f64::max),
            unknown,
            scenarios: Some(scenarios),
        }
    }

    pub fn risk(self) -> Risk {
        Risk {
            fatal: self.lower,
            unresolved: self.upper - self.lower,
            ..Risk::default()
        }
    }

    fn wait(weights: [f64; 3], next: &[[Self; 2]]) -> Self {
        // Missing branches (including a stall) end on the fatal coast.
        // Subtract survival from one so expiration is charged exactly once.
        let mut result = Self::EXPIRED;
        let mut scenarios = [1.; 4];
        let mut paired = false;
        for (i, (p, choices)) in weights.into_iter().zip(next).enumerate() {
            let v = choices[usize::from(i > 0)];
            paired |= v.scenarios.is_some();
            for (loss, child) in scenarios.iter_mut().zip(v.scenarios.unwrap_or([v.loss; 4])) {
                *loss -= p * (1. - child);
            }
            result.loss -= p * (1. - v.loss);
            result.unspent -= p * (1. - v.unspent);
            result.lower -= p * (1. - v.lower);
            result.upper -= p * (1. - v.upper);
            result.unknown += p * v.unknown;
        }
        result.unspent = result.unspent.clamp(0., 1.);
        if paired {
            let mut value = Self::paired(
                result.loss.clamp(0., 1.),
                scenarios.map(|v| v.clamp(0., 1.)),
                result.unknown,
            );
            value.unspent = result.unspent;
            value
        } else {
            result
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pair {
    pub now: Outcome,
    pub wait: Outcome,
}

impl Pair {
    // Landmark alternates are not paired with the nominal launch
    // perturbations. Require interval separation for this decision.
    pub(super) fn enclose(&mut self, other: Option<Self>) {
        for (base, alt) in [
            (&mut self.now, other.map(|p| p.now)),
            (&mut self.wait, other.map(|p| p.wait)),
        ] {
            base.lower = base.lower.min(alt.map_or(0., |o| o.lower));
            base.upper = base.upper.max(alt.map_or(1., |o| o.upper));
            base.scenarios = None;
            base.alternate = None;
        }
    }

    pub fn paired(self) -> bool {
        self.now.scenarios.is_some()
    }

    /// WAIT loss minus SHOT loss for a fixed policy under common errors.
    /// Never subtract endpoints from incompatible worlds.
    pub fn advantage(self) -> Option<[f64; 2]> {
        let shot = self.now.scenarios?;
        let values = self.wait.scenarios.unwrap_or([self.wait.loss; 4]);
        let mut limits = [self.wait.loss - self.now.loss; 2];
        for (s, w) in shot.into_iter().zip(values).chain(
            self.wait
                .alternate
                .into_iter()
                .flat_map(|alt| shot.into_iter().chain([self.now.loss]).zip(alt)),
        ) {
            limits = [limits[0].min(w - s), limits[1].max(w - s)];
        }
        Some(limits)
    }

    /// Resolve a close comparison only when the nominal gain clears
    /// the allowance AND choosing it costs at most that allowance in
    /// every paired scenario. An expired wait is never an escape.
    pub fn bounded_regret(self, error: f64) -> Option<bool> {
        let [lo, hi] = self.advantage()?;
        let gain = self.wait.loss - self.now.loss;
        if gain > error && -lo <= error {
            Some(true)
        } else if self.wait.unspent < 1. && gain < -error && hi <= error {
            Some(false)
        } else {
            None
        }
    }

    pub fn fire(self, error: f64, projected_skip: bool) -> Option<bool> {
        if let Some([lo, hi]) = self.advantage() {
            if lo > error {
                return Some(true);
            }
            // A timing-only launch based on a hypothetical skip has no
            // independent support. Do not spend it when WAIT wins in
            // every scenario and its nominal gain clears the allowance.
            if hi < -error || (projected_skip && hi < 0. && self.wait.loss + error < self.now.loss)
            {
                return Some(false);
            }
            return None;
        }
        // An established shot or a measured skip needs separated evidence
        // to displace it. Compare both consequences on the same horizon.
        if self.now.upper + error < self.wait.lower {
            return Some(true);
        }
        if self.wait.upper + error < self.now.lower {
            return Some(false);
        }
        // A proposed early launch relying solely on a predicted skip has
        // no independent timing support. Compare immediate gap escape
        // under both sampled and swept contact before spending it.
        if projected_skip {
            if self.wait.loss + error < self.now.loss && self.wait.upper + error < self.now.upper {
                return Some(false);
            }
            if self.now.loss + error < self.wait.loss && self.now.upper <= self.wait.upper + error {
                return Some(true);
            }
        }
        None
    }
}

pub(in crate::control::planner) fn advances(row: [f64; 4], repeat: [f64; 4]) -> [f64; 3] {
    let total = repeat[1..].iter().sum::<f64>();
    std::array::from_fn(|i| {
        row[i + 1]
            + if total > 0. {
                row[0] * repeat[i + 1] / total
            } else {
                0.
            }
    })
}

/// Repeats cost observation time but do not change the pose. Only the
/// fraction that can still deliver a distinct observation may advance.
/// Leave the rest out of the sum so wait() charges expiration once.
fn timely_advances(row: [f64; 4], m: &Forecast, steps_left: usize) -> [f64; 3] {
    if m.schema < 14 {
        return advances(row, m.after_repeat);
    }
    let budget = (steps_left as f64 * super::TICK).min(MAX_POSE_AGE);
    let repeats = ((budget * 1e6 - f64::from(m.interval_us)) / f64::from(m.repeat_us))
        .max(0.)
        .floor() as i32;
    let mut timed = row;
    timed[0] *= 1. - m.after_repeat[0].powi(repeats);
    advances(timed, m.after_repeat)
}

fn delayed(later: &[Coverage], m: &Forecast, prior: Attachment, rescue: bool) -> Outcome {
    // Backward induction. State is elapsed world steps and the previous
    // advance class (one or several). Each next decision can condition on
    // that advance, never on the unobserved response of a future shot.
    let mut next = [[Outcome::EXPIRED; 2]; 3];
    for (steps_left, score) in later.iter().rev().enumerate() {
        let best = std::array::from_fn(|i| {
            let wait = Outcome::wait(timely_advances(m.after_step[i], m, steps_left), &next);
            if score.opportunity == Opportunity::Unavailable
                || (!rescue && score.opportunity == Opportunity::Rescue)
            {
                return wait;
            }
            let shot = if i == 0 {
                score.shot
            } else {
                score.after_multiple.unwrap_or(score.shot)
            }
            .evaluate(prior);
            // Resolve equal nominal losses by the conservative bound
            // first, then the remaining possible escape.
            if (wait.loss, wait.upper, wait.lower) < (shot.loss, shot.upper, shot.lower) {
                wait
            } else {
                shot
            }
        });
        next.rotate_right(1);
        next[0] = best;
    }
    Outcome::wait(timely_advances(m.cadence, m, later.len()), &next)
}

pub(super) fn compare(scores: &[Coverage], m: Forecast) -> Option<Pair> {
    compare_action(scores, m, true)
}

pub(super) fn compare_action(scores: &[Coverage], m: Forecast, transfer: bool) -> Option<Pair> {
    let prior = m.profile.motion?.attachment(transfer)?;
    let (current, later) = scores.split_first()?;
    let now = current.shot.evaluate(prior);
    let mut wait = delayed(later, &m, prior, false);
    if later.iter().any(|v| v.opportunity == Opportunity::Rescue) {
        let alt = delayed(later, &m, prior, true);
        wait.lower = wait.lower.min(alt.lower);
        wait.upper = wait.upper.max(alt.upper);
        let [a, b, c, d] = alt.scenarios.unwrap_or([alt.loss; 4]);
        wait.alternate = Some([a, b, c, d, alt.loss]);
    }
    Some(Pair { now, wait })
}

#[cfg(test)]
#[path = "../../../../tests/unit/control/transfer_risk.rs"]
mod tests;
