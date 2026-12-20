//! One remaining transfer over a measured fatal gap. All response lags
//! belong to the same press. Only a future observation can change the
//! decision. Unobserved alternatives never inherit a recorded latch.
use super::{gap::Coverage, route::Coast};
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
}

impl Shot {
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
        // inner path as the nominal geometry. No marginal hit rate is
        // inferred from unlabelled shots.
        let best = (self.possible * prior.upper + self.unsupported).min(1.);
        let supported = self.sampled * prior.lower;
        Outcome {
            loss: 1. - self.swept * prior.mean,
            lower: 1. - best,
            upper: 1. - supported,
            unknown: self.unknown,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Outcome {
    pub loss: f64,
    pub lower: f64,
    pub upper: f64,
    pub unknown: f64,
}

impl Outcome {
    const EXPIRED: Self = Self {
        loss: 1.,
        lower: 1.,
        upper: 1.,
        unknown: 0.,
    };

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
        for (i, (p, choices)) in weights.into_iter().zip(next).enumerate() {
            let v = choices[usize::from(i > 0)];
            result.loss -= p * (1. - v.loss);
            result.lower -= p * (1. - v.lower);
            result.upper -= p * (1. - v.upper);
            result.unknown += p * v.unknown;
        }
        result
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pair {
    pub now: Outcome,
    pub wait: Outcome,
}

impl Pair {
    pub fn fire(self, error: f64, projected_skip: bool) -> Option<bool> {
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

pub(super) fn compare(scores: &[Coverage], m: Forecast) -> Option<Pair> {
    let prior = m.profile.motion?.attachment(true)?;
    let (current, later) = scores.split_first()?;
    // Backward induction. State is elapsed world steps and the previous
    // advance class (one or several). Each next decision can condition on
    // that advance, never on the unobserved response of a future shot.
    let weights = m.after_step.map(|row| advances(row, m.after_repeat));
    let mut next = [[Outcome::EXPIRED; 2]; 3];
    for score in later.iter().rev() {
        let shot = score.shot.evaluate(prior);
        let best = weights.map(|w| {
            let wait = Outcome::wait(w, &next);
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
    Some(Pair {
        now: current.shot.evaluate(prior),
        wait: Outcome::wait(advances(m.cadence, m.after_repeat), &next),
    })
}

#[cfg(test)]
#[path = "../../../../tests/unit/control/transfer_risk.rs"]
mod tests;
