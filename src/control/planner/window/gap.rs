//! One remaining shot on a measured gap. Compare the same immediate
//! action across all launch responses, including misses in the denominator.
use super::{Decision, Frame, ROOT_X, Scene, physics, risk, route};
use crate::control::Action;
use crate::vision::kind::ANCHOR;
use physics::{
    Prediction,
    projectile::{self, Hit},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Opportunity {
    #[default]
    Ready,
    Rescue,
    Unavailable,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Coverage {
    pub(super) opportunity: Opportunity,
    pub core: f64,
    pub possible: f64,
    pub unknown: f64,
    // One bit per first-visible response tick. Only meaningful for
    // an individual launch, before averaging over future observations.
    responses: u8,
    // Outbound contact and the subsequent swing have different support.
    // Preserve both even when the legacy comparison abstains.
    pub(super) shot: risk::Shot,
    pub(super) after_multiple: Option<risk::Shot>,
    // At least one deadline-limited path to a nonfatal attachment.
    pub(crate) intercept: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Assessment {
    pub partial: bool,
    pub closing: bool,
    pub physical: bool,
    pub early: bool,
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
pub(in crate::control) const MAX_POSE_AGE: f64 = 0.070;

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

#[cfg_attr(test, derive(Clone))]
struct Descent {
    offset: i32,
    early: bool,
    upper_pass: bool,
    following: bool,
    multiple: bool,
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
    fn study(&self) -> projectile::transfer::Study {
        self.learned
            .and_then(|m| m.transfer)
            .map(|m| m.study)
            .unwrap_or_default()
    }

    fn observed_phase(&self) -> Option<usize> {
        if !self.upper_pass || self.dy <= 0. {
            return None;
        }
        projectile::transfer::phase(self.y)
    }

    fn physical(&self) -> bool {
        self.study().opportunities
            && (self.early || self.observed_phase().is_some() || self.following)
    }

    fn projected(&self, step: usize, residual: f64) -> Option<physics::descent::Released> {
        if !self.study().descent || step == 0 {
            return None;
        }
        if self.early {
            return Some(physics::descent::early_release(
                self.y, self.feet, step, residual,
            ));
        }
        Some(physics::descent::released(
            self.observed_phase()?,
            self.y,
            self.feet,
            step,
            residual,
        ))
    }

    /// A future contact is usable only if the lamp is still tracked,
    /// the pose is descending and the controller can issue a transfer.
    /// Use only the current flight. A later recorded hook belongs to
    /// the original input and must never enter this forecast.
    fn opportunity(&self, wait: usize, score: &Coverage, rescue: bool) -> Opportunity {
        let step = wait as f64;
        let x = self.lamp.0 - (self.speed * step / 60.).round() as i32;
        let y = self.forecast(wait);
        let dy = y - self.forecast(wait - 1);
        if x <= ROOT_X + 100 || dy <= 0. || self.remaining - step < 1. {
            return Opportunity::Unavailable;
        }
        if self.physical() && rescue {
            return if score.intercept {
                Opportunity::Ready
            } else {
                Opportunity::Unavailable
            };
        }
        let face = y.round() as i32;
        if route::transfer_ready(x, face, self.speed) {
            return Opportunity::Ready;
        }
        let Some(m) = self.learned else {
            return Opportunity::Unavailable;
        };
        let dispatch = super::reachable(x, face, super::INPUT_DELAY, self.speed, dy * 60.);
        let closing = x > route::TRANSFER_X
            && !super::reachable(
                x,
                face,
                super::INPUT_DELAY + super::TICK,
                self.speed,
                dy * 60.,
            );
        let in_reach = rescue && f64::from(x) <= super::super::rank::rescue_reach(m);
        if dispatch && (closing || (in_reach && score.possible > 0.)) {
            Opportunity::Ready
        } else if in_reach && (score.possible > 0. || score.shot.plausible()) {
            // Outside the ordinary window a fresh measurement could
            // still justify a rescue. Keep it in the sensitivity range.
            Opportunity::Rescue
        } else {
            Opportunity::Unavailable
        }
    }

    /// Preserve a plausible upcoming ordinary launch. A measured swing
    /// can also close outside the ordinary horizontal band. Otherwise
    /// project to the first distinct step that can enter it.
    fn closing(&self) -> bool {
        // If the lamp can enter the band within the measured scroll
        // residual, preserve that opportunity. Rounding an observed
        // 16.3 px step down must not turn it into a two-tick wait.
        let error = self.learned.map_or(0., |m| m.profile.scroll_error);
        let distance = f64::from(self.lamp.0 - route::TRANSFER_X) - error;
        let ticks = if physics::swing_supported(self.speed) {
            1.
        } else {
            (distance * 60. / self.speed).ceil().max(1.)
        };
        ticks >= self.remaining || self.forecast(ticks as usize) > f64::from(route::TRANSFER_Y)
    }

    fn forecast(&self, ticks: usize) -> f64 {
        if let Some(p) = self.projected(ticks, 0.) {
            return p.face;
        }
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
        let limits = self
            .learned
            .and_then(|m| m.transfer)
            .filter(|t| t.paired())
            .map(|t| {
                if wait == 0 {
                    [risk::timing_limits(t.now, t.support[usize::from(self.multiple)]); 2]
                } else {
                    std::array::from_fn(|i| risk::timing_limits(t.future[i], t.support[i]))
                }
            });
        let response = self.learned.map_or(RESPONSE, |m| {
            std::array::from_fn(|i| (i + 1, m.profile.first_ticks[i]))
        });
        for (first, weight) in response {
            let launch = wait + first - 1;
            let available = self.remaining.min(wait as f64 + 0.135 * 60.);
            // Preserve the reference rescue comparison for overlapping
            // risk intervals. Its visibility weights include missed slots.
            let y = self.forecast(launch);
            let hit = projectile::project(
                self.lamp,
                self.speed,
                y,
                self.feet + y - self.y,
                (launch + 1) as f64,
                available,
                self.learned.map(|m| (m.schema, m.profile)),
            );
            if first == 1 && wait == 0 {
                out.miss = hit.separation;
            }
            let coast = (hit.hit != Hit::Miss)
                .then(|| self.continuation(scene, wait, hit.ticks))
                .flatten();
            if let Some(m) = self.learned
                && let Some(ticks) = m.profile.transfer_ticks
            {
                let (path, landing) = if m.schema >= 10
                    && let Some(fit) = m.profile.launch
                {
                    // The fitted lag is relative to the decision pose.
                    let forecast = |residual| {
                        let face = self.forecast(wait);
                        let next = self.projected(wait, residual);
                        let pose = physics::launch::Pose {
                            face: next.map_or(face, |v| v.face),
                            feet: next.map_or(self.feet + face - self.y, |v| v.feet),
                            descent: next.map_or(self.dy, |v| v.dy),
                            lag: first,
                        };
                        let start = (launch + 1) as f64;
                        let mut h = projectile::shifted(
                            self.lamp,
                            self.speed,
                            pose,
                            [start, available],
                            m.profile,
                            fit,
                            residual,
                        );
                        projectile::transfer::refine(
                            &mut h,
                            (self.lamp.0 - self.offset, self.lamp.1),
                            self.speed,
                            pose,
                            [start, available, residual],
                            m.profile,
                            self.study(),
                        );
                        h
                    };
                    let path = forecast(0.);
                    let landing = (path.hit != Hit::Miss)
                        .then(|| self.continuation(scene, wait, path.ticks))
                        .flatten();
                    if let (Some(weights), Some(model)) = (limits, m.transfer) {
                        let escapes = [-1., 1.].map(|residual| {
                            let h = forecast(residual);
                            if h.hit != Hit::Miss
                                && self.continuation(scene, wait, h.ticks)
                                    == Some(route::Coast::FatalGap)
                            {
                                0.
                            } else {
                                model.contact.probability(h, physics::ShotKind::Transfer)
                            }
                        });
                        score
                            .shot
                            .perturb(weights[0].map(|row| row[first - 1]), escapes);
                        if wait > 0 {
                            score
                                .after_multiple
                                .get_or_insert_default()
                                .perturb(weights[1].map(|row| row[first - 1]), escapes);
                        }
                    }
                    (path, landing)
                } else {
                    (hit, coast)
                };
                let i = first - 1;
                if let Some(model) = m.transfer {
                    if path.hit != Hit::Miss
                        && !path.unsupported
                        && landing != Some(route::Coast::FatalGap)
                    {
                        score.intercept = true;
                    }
                    let hit = model.contact.probability(path, physics::ShotKind::Transfer);
                    if wait == 0 {
                        score.shot.predict(model.now[i], path, landing, hit);
                    } else {
                        // Future clock offsets are unknown. Marginalize over
                        // them within each possible observed advance.
                        score.shot.predict(model.future[0][i], path, landing, hit);
                        score.after_multiple.get_or_insert_default().predict(
                            model.future[1][i],
                            path,
                            landing,
                            hit,
                        );
                    }
                } else {
                    score.shot.observe(ticks[i], path, landing);
                }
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
    following: bool,
) -> Assessment {
    assess(scene, samples, d, v, elapsed, fit, Source::Body(following))
}

#[derive(Clone, Copy)]
enum Source {
    Body(bool),
    Healing(physics::descent::Partial),
}

pub(in crate::control) fn partial_rescue(
    scene: &Scene,
    samples: &[Frame; 3],
    d: Decision,
    v: f64,
    elapsed: f64,
    fit: Option<(Prediction, f64)>,
    pose: physics::descent::Partial,
) -> Assessment {
    let evaluate = |p| assess(scene, samples, d, v, elapsed, fit, Source::Healing(p));
    let mut g = evaluate(pose);
    if g.coast != route::Coast::FatalGap {
        return Assessment::default();
    }
    if let Some(mut pair) = g.risk {
        // Cross the uncertain face offset and body height independently.
        // Keep every visible landmark fixed, including a lone shoe.
        for alt in pose.alternates() {
            pair.enclose(alt.and_then(|p| evaluate(p).risk));
        }
        g.risk = Some(pair);
    }
    g
}

fn assess(
    scene: &Scene,
    samples: &[Frame; 3],
    d: Decision,
    v: f64,
    elapsed: f64,
    fit: Option<(Prediction, f64)>,
    source: Source,
) -> Assessment {
    let (following, partial) = match source {
        Source::Body(following) => (following, None),
        Source::Healing(p) => (false, Some(p)),
    };
    let mut result = Assessment {
        reason: "unverified-coast",
        partial: partial.is_some(),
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
    result.coast = if e
        .learned
        .and_then(|m| m.transfer)
        .is_some_and(|t| t.forward())
        && v > 0.
    {
        route::forward_coast(scene, center, result.margin)
    } else {
        route::coast(scene, center, result.margin)
    };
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
        || e.age > MAX_POSE_AGE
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
    let dy = if let Some(pose) = partial {
        result.descent_error = e.spread.max(pose.face_error);
        pose.rate
    } else if let Some(rate) = ordinary().filter(|_| !sparse) {
        rate
    } else if let Some(p) = revised {
        result.descent_error = p.uncertainty;
        p.dy
    } else {
        return result;
    };
    let y = partial.map_or_else(|| f.face.unwrap().1, |p| p.face);
    let offset = projectile::transfer::offset(y.into(), f.face.map(|v| v.0));
    // On a high pass an error of even one pixel per world tick can
    // move the sixth sample outside support. Bound the smoothed scroll by
    // the displacement of this lamp. Two rounded endpoints allow ±1 px.
    let mut speed = e.learned.map_or(v, |m| m.speed);
    if x > route::TRANSFER_X
        && (projectile::transfer::phase(y.into()).is_some()
            || (projectile::transfer::earlier(y.into())
                && e.learned.is_some_and(|m| m.rescue().early)))
        && e.learned
            .and_then(|m| m.transfer)
            .is_some_and(|m| m.study.geometry)
        && let (Some(start), Some(prev), Some(last)) = (a.anchor, b.anchor, e.progress)
        && (1..=55).contains(&(start - prev))
        && (1..=55).contains(&(prev - x))
        && (1..=3).contains(&last)
    {
        let prior = (f64::from(start - prev) * 60. / speed).round().max(1.);
        let duration = (prior + f64::from(last)) / 60.;
        let travel = f64::from(start - x);
        speed = speed.clamp((travel - 1.) / duration, (travel + 1.) / duration);
    }
    let upper_pass = x > route::TRANSFER_X
        && e.learned.is_some_and(|m| {
            projectile::transfer::upper_pass((x - offset, lamp.1), y.into(), speed, m.profile)
        });
    let early = x > route::TRANSFER_X
        && e.learned.is_some_and(|m| {
            // A one-step edge can open a new delayed opportunity only
            // when that response is more likely than all later responses.
            // Every lag still contributes to the current contact estimate.
            m.rescue().early
                && m.transfer.is_some_and(|v| v.now[0] > 0.5)
                && projectile::transfer::early_pass(lamp, y.into(), speed, m.profile)
        });
    let motion = Descent {
        early,
        upper_pass,
        following,
        offset,
        multiple: matches!(e.progress, Some(2..)),
        lamp,
        speed,
        learned: e.learned,
        measured: d.comparison.forecast.measured,
        y: y.into(),
        feet: partial.map_or_else(|| f.feet.unwrap().1, |p| p.feet).into(),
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
        if delay > 0 && e.learned.is_some_and(|m| m.schema >= 14) {
            score.opportunity = motion.opportunity(delay, score, e.policy.rescue);
        }
    }
    result.early = early;
    result.physical = motion.physical() && result.coast == route::Coast::FatalGap;
    result.now = scores[0];
    result.closing = e
        .learned
        .filter(|m| m.schema == 12)
        .and_then(|m| m.transfer)
        .is_some_and(|t| t.paired())
        && motion.closing();
    if result.coast == route::Coast::FatalGap
        && let Some(m) = e.learned.filter(|m| m.schema >= 9)
    {
        result.risk = risk::compare(&scores[..=last], m);
        #[cfg(test)]
        tests::capture_projection(&motion, &scores[..=last]);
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
#[cfg(test)]
pub(crate) use tests::{begin_window, take_window};
