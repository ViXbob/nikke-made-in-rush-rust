//! Common first-action comparison. Eligibility is established by Flight.
//! The incumbent action resolves an overlap only when a measured winner
//! is unavailable. A delayed launch is never queued.
use super::{Action, Decision, Scene, TICK, route};
use crate::physics::ROOT_X;
use crate::vision::kind::{ANCHOR, HOOK};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ranking {
    pub reference: Option<&'static str>,
    pub choice: &'static str,
    pub now: f64,
    pub wait: f64,
    pub uncertainty: f64,
    pub coast: f64,
    pub points_at_risk: f64,
    pub ranked: bool,
}

#[derive(Clone, Copy)]
pub(in crate::control) struct Reference {
    pub aligned: bool,
    pub closing: bool,
    pub advance: bool,
    pub marker: bool,
}
impl Reference {
    fn action(self, action: Action) -> Option<&'static str> {
        if !self.aligned && !self.closing && !self.advance {
            return None;
        }
        Some(match action {
            Action::Grapple if self.marker => "blink-grapple",
            Action::Grapple => "chandelier",
            _ if self.marker => "healing-transfer",
            _ if self.closing => "closing-transfer",
            _ if self.advance && !self.aligned => "window-transfer",
            _ => "next-chandelier",
        })
    }
}

pub(in crate::control) fn choose(
    scene: &Scene,
    d: &mut Decision,
    action: Action,
    elapsed: f64,
    reference: Reference,
) -> Option<&'static str> {
    let prior = reference.action(action);
    let g = d.comparison.gap;
    let x = d.anchor?;
    let Some(m) = d.evidence.learned else {
        return prior.or_else(|| g.fire.then_some(g.reason));
    };
    let p = m.profile;
    let mut rank = Ranking {
        reference: prior,
        choice: "insufficient-support",
        ..Default::default()
    };
    // A new shot needs current evidence. A repeated pose may still
    // reach the initial cooldown with an unspent, recent takeoff.
    if !d.frame.active
        || d.frame.hook.is_some()
        || scene.find(HOOK).is_some()
        || !scene
            .objects()
            .iter()
            .any(|v| v.kind == ANCHOR && v.center().0 == x)
        || d.evidence.target.is_none()
        || (d.evidence.ambiguous
            && !(m.same_lamp && scene.objects().iter().filter(|v| v.kind == ANCHOR).count() == 1))
        || (d.evidence.progress == Some(0) && m.lamp_age_us > m.interval_us)
    {
        rank.choice = "ineligible";
        d.comparison.rank = rank;
        return None;
    }

    // Compare the cost of spending the attempt with the cost of losing
    // the window. A miss keeps its weight, even on a fatal coast.
    let damage = p.damage.min(f64::from(d.evidence.hp.unwrap_or(1)));
    let exposed = route::laser_crossing(scene, x) && !d.shield;
    let coast = d.landing.map_or(g.coast, |(center, clear)| {
        if clear {
            route::Coast::Safe
        } else if g.coast != route::Coast::Unknown {
            g.coast
        } else {
            let window = if action == Action::Grapple {
                p.jump_error
            } else {
                p.swing_error + p.swing_bias.abs()
            };
            route::coast(
                scene,
                center,
                (window * m.speed + p.hazard_margin).ceil() as i32,
            )
        }
    });
    let cost = if coast == route::Coast::FatalGap {
        1.
    } else if exposed {
        damage / p.damage
    } else {
        0.
    };
    let [repeat, one, two, tail] = m.cadence;
    let [again, a, b, c] = m.after_repeat;
    let conditional = (1. - again).max(f64::EPSILON);
    let weights = [
        one + repeat * a / conditional,
        two + repeat * b / conditional,
        tail + repeat * c / conditional,
    ];
    let wait_distance = m.speed * TICK * (weights[0] + 2. * weights[1] + 3. * weights[2]);
    rank.coast = -cost;
    // Optional score diagnostic. Count each visible coin once, and
    // keep this estimate out of the beam's own pickup sum.
    let at_risk = scene
        .objects()
        .iter()
        .filter(|item| {
            let (u, y) = item.center();
            (ROOT_X..=x).contains(&u)
                && d.frame
                    .feet
                    .is_some_and(|(_, foot)| f64::from(y.abs_diff(foot)) <= p.pickup_radius)
        })
        .map(|item| match item.kind {
            crate::vision::kind::GOLD => p.gold,
            crate::vision::kind::SILVER => p.silver,
            _ => 0.,
        })
        .sum::<f64>();
    rank.points_at_risk = cost * at_risk;
    // Convert horizontal uncertainty to a fraction of a relative
    // projectile step. Coverage differences smaller than the fraction
    // of the launch interval we cannot resolve remain ties.
    let uncertainty = (m.noise + d.evidence.sigma) / (p.hook_dx + m.speed * TICK);
    rank.uncertainty = uncertainty;
    let choice = if (g.coast == route::Coast::FatalGap || exposed)
        && (g.now.possible > 0. || g.wait.possible > 0.)
    {
        rank.now = g.now.core - cost * (1. - g.now.possible);
        rank.wait = g.wait.core - cost * (1. - g.wait.possible);
        // Require positive demonstrated launch support when extrapolating
        // beyond the most distant successful launch in the training split.
        let outer = p.transfer_x_max + m.speed * p.response_us[2] * 1e-6;
        // A launch beyond the trained range can be plausible, but
        // cannot earn core support until a measured advance closes it.
        if f64::from(x) > outer {
            rank.now -= g.now.core;
        }
        let fatal = g.coast == route::Coast::FatalGap;
        // The difference between core and possible is unresolved
        // contact support. Only override the incumbent on a separated
        // comparison. Unknown future swings cannot earn a reward.
        let outside = f64::from(x) > outer;
        // Use the unresolved contact mass as uncertainty in the score
        // comparison, before choosing a winner. For a launch outside
        // support the immediate core was already removed above.
        if p.measured.is_some() && !outside {
            rank.uncertainty += (g.now.possible - g.now.core) + (g.wait.possible - g.wait.core);
        }
        let robust_wait = p.measured.is_some()
            && !outside
            && rank.wait > rank.now + rank.uncertainty
            && g.wait.core > g.now.possible + uncertainty;
        let only_now = g.now.possible > 0. && g.wait.possible == 0.;
        let only_wait = g.wait.possible > 0. && g.now.possible == 0.;
        // On a survivable beam preserve a later launch if most of
        // the response mass still supports it. An unsupported next
        // swing cannot preempt another plausible escape.
        let urgent_beam = p.measured.is_some()
            && exposed
            && g.wait.possible < 1. - g.wait.possible
            && g.now.core > g.wait.possible + uncertainty;
        if only_now && fatal {
            rank.ranked = true;
            rank.choice = "last-resort-transfer";
            Some(prior.unwrap_or("last-resort-transfer"))
        } else if robust_wait
            || (only_wait && p.measured.is_some())
            || (g.wait.core > 0.
                && outside
                && rank.wait > rank.now + uncertainty
                && f64::from(x) - wait_distance <= outer)
        {
            rank.ranked = true;
            rank.choice = "prefer-wait";
            None
        } else if urgent_beam
            || (g.now.core > g.wait.possible + uncertainty
                && g.wait.core == 0.
                && rank.now > rank.wait + uncertainty)
        {
            rank.ranked = true;
            rank.choice = "prefer-transfer";
            Some(prior.unwrap_or("intercept-transfer"))
        } else {
            // Overlapping forecast support cannot justify displacing
            // an ordinary shot. Keep this abstention visible in the log.
            rank.choice = "overlap";
            prior
        }
    } else {
        // Keep the same action across response delays. A shadow
        // estimate for a jump never infers a new floor or contact.
        let response = p.response_us[usize::from(action == Action::Transfer) + 1] * 1e-6;
        let remaining = if action == Action::Grapple {
            p.jump_duration + p.jump_error - elapsed
        } else {
            d.landing.map_or(f64::INFINITY, |(c, _)| {
                f64::from(c - ROOT_X) / m.speed + p.swing_error
            })
        };
        let reach = |delay: f64| {
            let tick = delay + response;
            let distance = f64::from(x - ROOT_X) - m.speed * tick;
            let outward =
                (distance - p.launch_dx - p.hook_offset).max(0.) / (p.hook_dx / TICK + m.speed);
            f64::from(
                distance > 0.
                    && tick + outward < remaining
                    && outward + response <= p.settle_us * 1e-6,
            )
        };
        rank.now = cost * reach(0.);
        rank.wait = weights
            .iter()
            .enumerate()
            .map(|(j, &w)| w * reach((j + 1) as f64 * TICK))
            .sum::<f64>()
            * cost;
        if action == Action::Grapple {
            rank.choice = "jump-beam";
        }
        // Only a verified closing opportunity over a measured gap
        // justifies overriding the uncertain jump-angle model.
        if action == Action::Grapple
            && coast == route::Coast::FatalGap
            && rank.now > 0.
            && rank.wait == 0.
            && d.frame.face.is_some()
            && d.frame.feet.is_some()
            && d.evidence.progress.is_some_and(|v| v > 0)
            && !d.rush
        {
            rank.ranked = true;
            rank.choice = "last-launch";
            Some(prior.unwrap_or("last-launch"))
        } else {
            prior
        }
    };
    d.comparison.rank = rank;
    choice
}
