//! Shared first-action scenarios for schema 3. These quantities refer to
//! visible near-term exposure, not the probability of surviving the run.
use super::{
    Action, COOLDOWN, Decision, Outcome, Path, Scene, TICK, World,
    rank::{Ranking, Risk},
    route::{self, Coast},
};
use crate::{
    control::learning::Forecast,
    physics::{self, ROOT_X},
    vision::kind::*,
};

impl Risk {
    fn add(&mut self, other: Self, w: f64) {
        self.fatal += w * other.fatal;
        self.damage += w * other.damage;
        self.unresolved += w * other.unresolved;
        self.reward += w * other.reward;
    }
    fn unknown() -> Self {
        Self {
            unresolved: 1.,
            ..Default::default()
        }
    }
    fn lost() -> Self {
        Self {
            fatal: 1.,
            ..Default::default()
        }
    }
    // Bounds of the predicted risk overlap if unresolved outcomes
    // or a measurement error could invert the comparison. In that case
    // retain the incumbent beam plan. Never buy survival with score.
    fn dominates(self, other: Self, error: f64, p: crate::model::Profile) -> bool {
        let band = error + self.unresolved + other.unresolved;
        if (self.fatal - other.fatal).abs() > band {
            return self.fatal < other.fatal;
        }
        if self.fatal.max(other.fatal) > 0. {
            return false;
        }
        if (self.damage - other.damage).abs() > band * p.damage {
            return self.damage < other.damage;
        }
        self.damage == 0.
            && other.damage == 0.
            && self.unresolved <= f64::EPSILON
            && other.unresolved <= f64::EPSILON
            && self.reward > other.reward + error * p.gold
    }
}

// Condition on the next usable advance. If no such observation has
// positive support, keep the unknown mass instead of normalizing it away.
pub(super) fn advances(m: Forecast) -> [f64; 3] {
    super::window::risk::advances(m.cadence, m.after_repeat)
}

impl Ranking {
    fn compare(&mut self, action: Action, m: Forecast, options: [Risk; 3]) -> Option<bool> {
        self.evaluated = true;
        self.immediate = Some(action);
        self.options = options;
        let [now, delay, coast] = options;
        let wins = |a: Risk, b: Risk| a.dominates(b, self.uncertainty, m.profile);
        if wins(now, delay) && wins(now, coast) {
            Some(true)
        } else if wins(delay, now) || wins(coast, now) {
            Some(false)
        } else {
            None
        }
    }
    fn phase(action: Action, d: &Decision, m: Forecast, options: [Risk; 3], prior: bool) -> Self {
        let mut r = Self {
            reference: prior.then_some(match action {
                Action::Jump => "jump",
                _ => "release",
            }),
            uncertainty: (m.noise + d.evidence.sigma) / (m.speed * TICK).max(1.),
            ..Default::default()
        };
        let score = |x: Risk| -x.fatal - x.damage / m.profile.damage;
        [r.now, r.wait, r.coast] = options.map(score);
        let result = r.compare(action, m, options);
        r.choice = match (action, result) {
            (Action::Jump, Some(true)) => "prefer-jump",
            (Action::Jump, Some(false)) => "prefer-ground",
            (Action::Jump, None) => "jump-overlap",
            (_, Some(true)) => "prefer-release",
            (_, Some(false)) => "prefer-hold",
            _ => "hold-overlap",
        };
        r.ranked = result.is_some();
        r
    }
}

/// Ground alternatives share the same end time, visible pickups, and
/// cadence scenarios. A delayed tap starts only at a useful observation.
/// The jump curve already includes the input-to-takeoff delay.
pub(in crate::control) fn jump(scene: &Scene, d: &mut Decision, prior: bool) -> bool {
    let Some(m) = d.evidence.learned.filter(|m| m.schema >= 3) else {
        return prior;
    };
    let Some(v) = d.frame.motion.speed else {
        return prior;
    };
    let Some((model, margin)) = physics::trajectory(v, None) else {
        return prior;
    };
    let world = World::swept(scene, v, m.profile.body);
    let initial = Outcome::initial(scene, d.evidence);
    let horizon = model.seconds + 3. * TICK;
    let walk = |delay: Option<f64>| {
        let mut o = initial;
        if let Some(start) = delay {
            let p = Path {
                start,
                model,
                margin,
                swing: false,
            };
            world.travel(&mut o, 0., start, None);
            world.travel(&mut o, start, p.contact(), Some(p));
            if !o.fatal && !route::project(scene, v, p.contact(), margin).clear {
                // An unseen floor or an intervening lamp leaves the
                // end of a jump unresolved. Do not price it as death.
                return Risk::unknown();
            }
            world.travel(&mut o, p.contact(), horizon, None);
        } else {
            world.travel(&mut o, 0., horizon, None);
        }
        o.exposure(m.profile.silver)
    };
    let mut delay = Risk::default();
    let weights = advances(m);
    for (j, w) in weights.into_iter().enumerate() {
        delay.add(walk(Some((j + 1) as f64 * TICK)), w)
    }
    delay.unresolved += (1. - weights.iter().sum::<f64>()).max(0.);
    let options = [walk(Some(0.)), delay, walk(None)];
    let mut rank = Ranking::phase(Action::Jump, d, m, options, prior);
    // Only complete ground observations can change a decision. Keep
    // clipped landings, special Rush paths and any hidden hazard with
    // the beam. Relative reward alone cannot override a planned hazard.
    let measured = d
        .evidence
        .motion
        .map_or_else(|| d.frame.grounded(), |pose| pose.landed())
        && !d.rush
        && d.evidence.progress.is_some_and(|k| k > 0)
        && d.landing.is_some_and(|(_, clear)| clear)
        && scene.objects().iter().all(|o| o.quality > 0);
    let [now, wait, coast] = options;
    let safety =
        now.fatal < wait.fatal.min(coast.fatal) || now.damage < wait.damage.min(coast.damage);
    let supported = measured && safety && rank.choice == "prefer-jump";
    let defer = measured
        && rank.choice == "prefer-ground"
        && (now.fatal > wait.fatal.max(coast.fatal) || now.damage > wait.damage.max(coast.damage));
    rank.ranked = supported || defer;
    d.comparison.rank = rank;
    if rank.ranked { supported } else { prior }
}

fn coast(d: &Decision, m: Forecast, c: Coast) -> Risk {
    match c {
        Coast::Unknown => Risk::unknown(),
        Coast::FatalGap => Risk::lost(),
        Coast::Safe => Risk::default(),
        Coast::Hazardous if d.shield => Risk::default(),
        Coast::Hazardous => {
            let Some(hp) = d.evidence.hp else {
                return Risk::unknown();
            };
            Risk {
                fatal: f64::from(f64::from(hp) <= m.profile.damage),
                damage: m.profile.damage.min(f64::from(hp).max(0.)),
                ..Default::default()
            }
        }
    }
}

// A release buys time for cooldown, but has no validated independent
// effect on swing shape. Require the next lamp to be measured, and the
// current hold to be optional. Contradictions and deadlines are handled
// before ranking by Flight. No evidence can postpone a forced release.
pub(in crate::control) fn attached(scene: &Scene, d: &mut Decision, start: f64, due: f64) -> bool {
    let prior = d.plan.is_some_and(|p| p.now() == Action::Release);
    let Some(m) = d.evidence.learned.filter(|m| m.schema >= 3) else {
        return prior;
    };
    let t = d.frame.t;
    if t >= due {
        return true;
    }
    let floor = d.landing.map_or(Coast::Unknown, |(x, clear)| {
        if clear {
            Coast::Safe
        } else {
            route::coast(
                scene,
                x,
                (m.speed * m.profile.swing_error + m.noise).ceil() as i32,
            )
        }
    });
    let drift = coast(d, m, floor);
    let lamp = d.anchor.filter(|x| {
        d.evidence.target.is_some()
            && !d.evidence.ambiguous
            && scene
                .objects()
                .iter()
                .any(|o| o.kind == ANCHOR && o.quality > 0 && o.center().0 == *x)
    });
    let after = |wait: f64| {
        let Some(x) = lamp else { return drift };
        let launch = wait + COOLDOWN;
        if floor == Coast::Safe || f64::from(x - ROOT_X) <= m.speed * launch + m.profile.launch_dx {
            return drift;
        }
        // Without a measured descent the catch is entirely unresolved.
        let Some((_, face)) = d.frame.face.filter(|_| d.evidence.descending) else {
            return Risk::unknown();
        };
        let projected = x - (m.speed * launch).round() as i32;
        if route::transfer_ready(projected, face, m.speed) && d.frame.feet.is_some() {
            shot_risk(m, true, drift, 1., 1.)
        } else {
            Risk::unknown()
        }
    };
    let mut hold = Risk::default();
    let weights = advances(m);
    for (j, w) in weights.into_iter().enumerate() {
        hold.add(after((due - t).min((j + 1) as f64 * TICK)), w)
    }
    hold.unresolved += (1. - weights.iter().sum::<f64>()).max(0.);
    let options = [after(0.), hold, after(due - t)];
    let mut rank = Ranking::phase(Action::Release, d, m, options, prior);
    // The beam's fitted minimum hold is the lower support limit for
    // releasing voluntarily. A marker cannot create a new release cue.
    let release = rank.choice == "prefer-release"
        && t - start >= super::MIN_RELEASE
        && d.frame.face.is_some()
        && d.frame.feet.is_some()
        && d.evidence.progress.is_some_and(|n| n > 0)
        && physics::swing_supported(m.speed);
    rank.ranked = release;
    d.comparison.rank = rank;
    prior || release
}

// Aggregate the joint contact and response scenarios. The probability
// interval only applies to shots like the reviewed dispatches. Unknown
// continuation or marginal interception never earns a definite catch.
fn shot_risk(m: Forecast, transfer: bool, miss: Risk, core: f64, possible: f64) -> Risk {
    let mut value = Risk::default();
    value.add(miss, (1. - possible).max(0.));
    let core = core.min(possible).max(0.);
    value.unresolved += (possible - core).max(0.);
    if let Some(p) = m.profile.motion.and_then(|p| p.attachment(transfer)) {
        value.add(miss, core * (1. - p.upper));
        value.unresolved += core * (p.upper - p.lower);
    } else {
        value.unresolved += core;
    }
    value
}

pub(super) fn shot(
    d: &Decision,
    rank: &mut Ranking,
    action: Action,
    c: Coast,
    elapsed: f64,
    m: Forecast,
) -> Option<bool> {
    let g = d.comparison.gap;
    let transfer = action == Action::Transfer;
    let base = coast(d, m, c);
    let eval = |core, possible| shot_risk(m, transfer, base, core, possible);
    let options = if g.now.possible > 0. || g.wait.possible > 0. {
        [
            eval(g.now.core, g.now.possible),
            eval(g.wait.core, g.wait.possible),
            base,
        ]
    } else if transfer && d.comparison.scenarios > 0 {
        // A marker-only descent has angular evidence but no measured
        // shoe. The full mass of each plausible contact stays uncertain.
        let support = if d.frame.feet.is_some() && d.frame.face.is_some() && d.comparison.supported
        {
            1.
        } else {
            0.
        };
        [
            eval(support, 1. - d.comparison.now.lost),
            eval(support, 1. - d.comparison.wait.lost),
            base,
        ]
    } else {
        let x = d.anchor?;
        let p = m.profile;
        let remaining = if transfer {
            d.landing
                .map(|(u, _)| f64::from(u - ROOT_X) / m.speed + p.swing_error)
        } else {
            if m.grapple.is_some() && c == Coast::FatalGap && !d.rush {
                let fit = physics::forecast::Flight::jump();
                Some(fit.curve.seconds + fit.margin_s - elapsed)
            } else if m.schema >= 7 {
                physics::forecast::Flight::ground_route(m.speed)
                    .ok()
                    .map(|fit| fit.curve.seconds + fit.margin_s - elapsed)
            } else {
                Some(p.jump_duration + p.jump_error - elapsed)
            }
        };
        let Some(left) = remaining.filter(|t| t.is_finite() && *t > 0.) else {
            return rank.compare(action, m, [Risk::unknown(), Risk::unknown(), base]);
        };
        let curve = if !transfer && m.grapple.is_some() && c == Coast::FatalGap && !d.rush {
            Some(physics::forecast::Flight::jump().curve)
        } else {
            physics::trajectory(m.speed, None).map(|x| x.0)
        };
        let exposure = |delay: f64| {
            let projected = x - (m.speed * delay).round() as i32;
            let supported = d.frame.face.is_some_and(|(_, face)| {
                if transfer {
                    // For a released flight beyond angular model support,
                    // do not assume zero vertical motion on the next pose.
                    delay == 0. && route::transfer_ready(projected, face, m.speed)
                } else {
                    curve.is_some_and(|p| {
                        let dy = p.feet_y(elapsed + delay) - p.feet_y(elapsed);
                        route::grapple_ready(
                            projected,
                            face + dy.round() as i32,
                            m.speed,
                            elapsed + delay,
                            d.rush,
                        )
                    })
                }
            }) && d.frame.feet.is_some();
            let mut risk = Risk::default();
            for (k, w) in p.first_ticks.into_iter().enumerate() {
                let response = delay + (k + 1) as f64 * TICK;
                let dx = f64::from(x - ROOT_X) - m.speed * response;
                let travel =
                    (dx - p.launch_dx - p.hook_offset).max(0.) / (p.hook_dx / TICK + m.speed);
                let reachable = dx > 0.
                    && response + travel <= left
                    && response - delay + travel <= p.settle_us * 1e-6;
                // Timing feasibility is necessary, not sufficient. Unknown
                // launch angles and marker-only poses stay unresolved.
                risk.add(
                    if reachable {
                        eval(f64::from(supported), 1.)
                    } else {
                        base
                    },
                    w,
                );
            }
            risk
        };
        let mut later = Risk::default();
        let weights = advances(m);
        for (i, w) in weights.into_iter().enumerate() {
            later.add(exposure((i + 1) as f64 * TICK), w)
        }
        later.unresolved += (1. - weights.iter().sum::<f64>()).max(0.);
        [exposure(0.), later, base]
    };
    rank.compare(action, m, options)
}

#[cfg(test)]
#[path = "../../../tests/unit/control/first.rs"]
mod tests;
