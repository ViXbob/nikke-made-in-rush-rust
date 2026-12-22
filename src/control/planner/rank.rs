//! Common first-action comparison. Eligibility is established by Flight.
//! The incumbent action resolves an overlap only when a measured winner
//! is unavailable. A delayed launch is never queued.
use super::{Action, Decision, Scene, TICK, route};
use crate::physics::ROOT_X;
use crate::vision::kind::{ANCHOR, HOOK};

/// Unconditional masses and expected losses over the same scenarios.
/// Unresolved outcomes carry neither fictitious points nor a death label.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Risk {
    pub fatal: f64,
    pub damage: f64,
    pub unresolved: f64,
    pub reward: f64,
}

pub(in crate::control) use super::first::attached;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ranking {
    pub evaluated: bool,
    pub immediate: Option<Action>,
    pub options: [Risk; 3],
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

// Flight has already established an unused attempt and key-up spacing.
// A single unassociated mark can appear at the launch origin before
// *this* policy fires (live-36/2). It is neither an active projectile
// nor a reason to fire. Keep the veto for any conflicting measurement.
pub(super) fn hook_conflict(scene: &Scene, d: &Decision, action: Action) -> bool {
    let mut hooks = scene.objects().iter().filter(|m| m.kind == HOOK);
    let Some(mark) = hooks.next() else {
        return false;
    };
    let e = &d.evidence;
    let (Some(m), Some((_, face)), Some(lamp)) =
        (e.learned.filter(|m| m.schema >= 6), d.frame.face, d.anchor)
    else {
        return true;
    };
    let (x, y) = mark.center();
    let p = m.profile;
    action != Action::Transfer
        // A rising pose together with a launch mark can already be the
        // response to a shot. Only a measured descent remains eligible.
        || !e.descending
        || e.hook != crate::control::belief::Hook::Gone
        || e.projectile
        || e.latch
        || e.ambiguous
        || !matches!(e.progress, Some(1..))
        || e.target_samples < 3
        || d.frame.anchor != Some(lamp)
        || d.frame.feet.is_none()
        || d.frame.hook.is_some()
        || mark.quality <= 0
        || hooks.next().is_some()
        || f64::from(mark.top) <= p.hook_row + p.row_error
        || x >= lamp
        || (f64::from(x - ROOT_X) - p.launch_dx).abs() > p.scroll_error
        || (f64::from(y - face) - p.launch_dy).abs() > p.launch_spread
}

pub(super) fn rescue_reach(m: crate::control::learning::Forecast) -> f64 {
    m.profile.transfer_x_max + m.speed * m.profile.response_us[2] * 1e-6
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
        || hook_conflict(scene, d, action)
        || !scene
            .objects()
            .iter()
            .any(|v| v.kind == ANCHOR && v.center().0 == x && (m.schema < 3 || v.quality > 0))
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
    let uncertainty = (m.noise + d.evidence.sigma + g.descent_error) / (p.hook_dx + m.speed * TICK);
    rank.uncertainty = uncertainty;
    if action == Action::Grapple
        && let Some(shot) = d.comparison.grapple.filter(|s| {
            (!reference.marker || (s.partial && m.rescue().recovery))
                && s.execute(reference.aligned)
        })
    {
        let pair = shot.pair;
        let cmp = &mut d.comparison;
        let decision = pair.fire(uncertainty, false).or_else(|| {
            (shot.timely > 0. && pair.wait.unspent == 1. && pair.now.loss < 1.).then_some(true)
        });
        let fallback =
            if shot.policy == crate::physics::projectile::probability::GrapplePolicy::Full {
                shot.timely > 0.
                    && route::grapple_preference(x, d.frame.face?.1, m.speed, elapsed, false)
            } else {
                prior.is_some()
            };
        let fire = decision.unwrap_or(fallback);
        rank.evaluated = true;
        rank.immediate = Some(action);
        rank.options = [
            pair.now.risk(),
            pair.wait.risk(),
            Risk {
                fatal: 1.,
                ..Risk::default()
            },
        ];
        rank.now = -pair.now.loss;
        rank.wait = -pair.wait.loss;
        rank.ranked = decision.is_some();
        rank.choice = match decision {
            Some(true) => "risk-grapple",
            Some(false) => "risk-wait",
            None => "grapple-overlap",
        };
        cmp.now.fatal = pair.now.loss;
        cmp.wait.fatal = pair.wait.loss;
        cmp.now.lost = 1. - shot.timely;
        cmp.gap.risk = Some(pair);
        cmp.reason = rank.choice;
        cmp.supported = true;
        cmp.scenarios = 3;
        cmp.gap.selected = decision == Some(true);
        cmp.gap.contact = shot.contact;
        cmp.rank = rank;
        return fire.then_some(if shot.partial {
            "face-only-grapple"
        } else {
            prior.unwrap_or("risk-grapple")
        });
    }
    let outer = rescue_reach(m);
    // A measured gap has one decision for both clocks and all response
    // lags. Only unresolved alternatives need the established launch
    // and last-resort rules below. Never apply a second timing premium.
    let unified = g.risk.filter(|_| {
        action == Action::Transfer
            && coast == route::Coast::FatalGap
            && (!reference.marker || g.partial)
    });
    // An independently demonstrated last opportunity already has a
    // rescue rule. Keep its evidence and reason when both models agree.
    let only_now = g.now.possible > 0. && g.wait.possible == 0.;
    let marginal = m.schema >= 5
        && g.coast == route::Coast::FatalGap
        && d.evidence.policy.rescue
        && action == Action::Transfer
        && prior.is_none()
        && !reference.marker
        && f64::from(x) <= outer
        && g.now.possible - uncertainty > 0.5
        && g.marginal_limit
            .is_some_and(|best| best + uncertainty < 0.5);
    let mut abstention = "risk-overlap";
    let preferred = if let Some(pair) = unified {
        rank.evaluated = true;
        rank.immediate = Some(action);
        rank.options = [
            pair.now.risk(),
            pair.wait.risk(),
            Risk {
                fatal: 1.,
                ..Risk::default()
            },
        ];
        let cmp = &mut d.comparison;
        cmp.now.fatal = pair.now.loss;
        cmp.wait.fatal = pair.wait.loss;
        if g.partial {
            // Only a separated interval and a supported intercept can
            // create a transfer. Preserve an independent marker cue on overlap.
            let vote = pair.fire(uncertainty, false).or_else(|| {
                // At a measured multi-tick skip the next response can
                // expire. Require a visible face and strict dominance
                // across the full pose envelope, even for a large gain.
                (m.rescue().regret
                    && d.frame.face.is_some()
                    && matches!(d.evidence.progress, Some(2..))
                    && pair.now.upper < pair.wait.lower
                    && pair.wait.loss - pair.now.loss > uncertainty)
                    .then_some(true)
            });
            rank.now = -pair.now.loss;
            rank.wait = -pair.wait.loss;
            let decision = match vote {
                Some(true) if d.evidence.policy.rescue && g.now.intercept => {
                    rank.ranked = true;
                    rank.choice = "risk-transfer";
                    Some(prior.unwrap_or("risk-transfer"))
                }
                Some(false) if pair.wait.unspent < 1. => {
                    rank.ranked = true;
                    rank.choice = "risk-wait";
                    None
                }
                _ => {
                    rank.choice = "marker-overlap";
                    prior
                }
            };
            cmp.rank = rank;
            return decision;
        }
        let projected =
            reference.advance && !reference.closing && !reference.aligned && cmp.projected_skip;
        let can_rescue = d.evidence.policy.rescue
            && if g.physical {
                g.now.intercept
            } else {
                f64::from(x) <= outer && g.now.possible > 0.
            };
        // Only pinned schema 12 replays protect the old timing proposal.
        // A paired winner can now advance or defer it. When both rules
        // fire, preserve the more specific rescue reason below.
        let legacy_timing = m.schema == 12 && pair.paired();
        let vote = pair.fire(uncertainty, projected && (m.schema >= 14 || !pair.paired()));
        let decision = match vote.or_else(|| {
            // Regret breaks a tie on a real timing proposal after an
            // observed skip. It cannot create input eligibility or price
            // a purely hypothetical future rescue as a guaranteed shot.
            if m.rescue().regret
                && prior.is_some()
                && reference.advance
                && matches!(d.evidence.progress, Some(2..))
                && !only_now
                && !marginal
            {
                pair.bounded_regret(uncertainty)
            } else {
                None
            }
        }) {
            Some(true) if pair.paired() && (marginal || only_now) => None,
            Some(true) if legacy_timing && prior.is_none() && !g.closing => {
                abstention = "risk-window-open";
                None
            }
            Some(false) if legacy_timing && prior.is_some() && !projected => {
                abstention = "risk-measured-launch";
                None
            }
            choice => choice,
        };
        if let Some(fire) = decision
            && (!fire || prior.is_some() || can_rescue)
        {
            rank.choice = if fire { "risk-transfer" } else { "risk-wait" };
            rank.ranked = true;
            rank.now = -pair.now.loss;
            rank.wait = -pair.wait.loss;
            cmp.rank = rank;
            return fire.then_some(prior.unwrap_or("risk-transfer"));
        }
        None
    } else if m.schema >= 3 {
        super::first::shot(d, &mut rank, action, coast, elapsed, m)
    } else {
        None
    };
    let choice = if m.schema >= 3 && !d.rush && d.landing.is_some_and(|(_, clear)| clear) {
        // A supported, clear landing dominates spending a shot with
        // unresolved continuation. Rush has an independent coin lane.
        rank.choice = "prefer-coast";
        None
    } else if (g.coast == route::Coast::FatalGap || exposed)
        && (g.now.possible > 0. || g.wait.possible > 0.)
    {
        rank.now = g.now.core - cost * (1. - g.now.possible);
        rank.wait = g.wait.core - cost * (1. - g.wait.possible);
        // Require positive demonstrated launch support when extrapolating
        // beyond the most distant successful launch in the training split.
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
            || (preferred == Some(false) && g.wait.core > g.now.possible + uncertainty)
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
            // A full-tick delay is still a viable choice if any core
            // continuation survives. Weighted means alone advanced
            // confirmed shots in the compressed live-23/30/33 sequences.
            || (preferred==Some(true) && !outside && g.wait.core==0.
                && g.now.core>g.wait.possible+uncertainty)
            || (g.now.core > g.wait.possible + uncertainty
                && g.wait.core == 0.
                && rank.now > rank.wait + uncertainty)
        {
            rank.ranked = true;
            rank.choice = "prefer-transfer";
            Some(prior.unwrap_or("intercept-transfer"))
        } else if marginal && let Some(best) = g.marginal_limit {
            // Every later shot loses the majority of the response mass.
            // The same marginal contact uncertainty affects both choices.
            // Compare lost opportunities, without claiming a catch.
            // Record the actual conservative comparison, not the
            // cadence-weighted average that led to the overlap.
            rank.now = g.now.possible;
            rank.wait = best;
            rank.uncertainty = uncertainty;
            rank.ranked = true;
            rank.choice = "marginal-transfer";
            Some(rank.choice)
        } else {
            // Overlapping forecast support cannot justify displacing
            // an ordinary shot. Keep this abstention visible in the log.
            rank.choice = "overlap";
            prior
        }
    } else if m.schema >= 3 {
        // Ordinary grapples and partial-pose transfers have the same
        // comparison as a fully measured shot. Keep the legacy cue on
        // overlapping forecasts. An unseen floor cannot justify a rescue.
        let [now, delay, coast_risk] = rank.options;
        let value = |r: Risk| -r.fatal - r.damage / p.damage;
        [rank.now, rank.wait, rank.coast] = rank.options.map(value);
        let fatal = coast == route::Coast::FatalGap;
        let closing = fatal && delay.fatal >= 1. - f64::EPSILON && coast_risk.fatal == 1.;
        if preferred == Some(true)
            && closing
            && !reference.marker
            && d.evidence.progress.is_some_and(|k| k > 0)
            && !d.rush
            && d.frame.face.is_some()
            && d.frame.feet.is_some()
        {
            rank.ranked = true;
            rank.choice = "last-launch";
            Some(prior.unwrap_or("last-launch"))
        } else if preferred == Some(false) && fatal && now.fatal >= 1. - f64::EPSILON {
            rank.ranked = true;
            rank.choice = "prefer-wait";
            None
        } else {
            rank.choice = if reference.marker {
                "marker-overlap"
            } else {
                "launch-overlap"
            };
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
    if let Some(pair) = unified
        && !rank.ranked
    {
        rank.now = -pair.now.loss;
        rank.wait = -pair.wait.loss;
        rank.uncertainty = uncertainty;
        rank.choice = abstention;
    }
    d.comparison.rank = rank;
    choice
}
