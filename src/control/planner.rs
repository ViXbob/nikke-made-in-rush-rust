//! Receding-horizon control. Branch at input and contact events, in
//! seconds relative to the newest frame. Never queue a predicted key.
mod first;
pub(in crate::control) mod rank;
pub(in crate::control) use first::jump;
pub(crate) mod window;
mod world;

use super::{Action, Decision, route};
use crate::physics::{self, Frame, INPUT_DELAY, Prediction, ROOT_X};
use crate::vision::{Scene, kind::*};
use world::{Outcome, World};

const HORIZON: f64 = 2.;
const WIDTH: usize = 8;
const TICK: f64 = 1. / 60.;
// Original calibration medians for settling a hook. The transfer
// estimate comes from twelve chained shots.
const GRAPPLE_DELAY: f64 = 0.095;
const TRANSFER_DELAY: f64 = 0.134;
const TRANSFER_OFFSET: i32 = 60;
const COOLDOWN: f64 = 0.060;
// Earliest voluntary release in the original fitted swing schedule, seconds.
pub(in crate::control) const MIN_RELEASE: f64 = 0.45;
// Missing a proven trigger can cost an entire heal (10 HP). This prior
// is smaller than one unshielded hit, and cannot rescue a fatal branch.
const MISSED_WINDOW: f64 = 30.;

// Release timing is the observed policy of the fitted trajectories.
// The fast extension was fitted only under its fixed 640 ms schedule.
pub(super) fn release_after(curve: Prediction, delay: f64) -> f64 {
    if curve.fast() {
        physics::fast::HOLD
    } else {
        (delay + curve.seconds - 0.462).clamp(MIN_RELEASE, super::flight::MAX_SWING_HOLD)
    }
}

/// Estimated third contact, separate from the currently observed hook.
/// The actual press remains the origin of the fast release schedule.
#[derive(Clone, Copy)]
struct Continuation {
    delay: f64,
    offset: i32,
    fit: Option<physics::fast::SwingFit>,
}
impl Continuation {
    fn new(
        learned: Option<super::learning::Forecast>,
        transfer: bool,
        rush: bool,
        intercept: Option<f64>,
    ) -> Self {
        let profile = learned.filter(|m| m.schema >= 7).map(|m| m.profile);
        let fitted = profile.and_then(|p| p.recovery);
        let index = usize::from(transfer);
        let delay = intercept.unwrap_or_else(|| {
            fitted.map_or(
                if transfer {
                    TRANSFER_DELAY
                } else {
                    GRAPPLE_DELAY
                },
                |f| f.confirmation_median_us[index] * 1e-6,
            )
        });
        let offset = fitted.map_or(
            if transfer && intercept.is_none() {
                TRANSFER_OFFSET
            } else {
                50
            },
            |f| f.contact_offset[index].round() as i32,
        );
        let fit = profile.filter(|_| !rush).and_then(|p| p.motion?.swing);
        Self { delay, offset, fit }
    }

    fn project(self, speed: f64, lamp: i32, travel_s: f64) -> Option<(Prediction, f64)> {
        self.at_speed(speed, lamp, speed * travel_s)
            .ok()
            .map(physics::forecast::Flight::parts)
    }

    fn at_speed(
        self,
        speed: f64,
        lamp: i32,
        distance: f64,
    ) -> Result<physics::forecast::Flight, physics::forecast::Unsupported> {
        let x = lamp - distance.round() as i32 - self.offset;
        physics::forecast::Flight::swing(speed, x, self.fit, Some(self.delay))
    }
}

// The projected continuation is conditional on an unobserved contact
// time and offset. Compare the first action under both fits. If they
// disagree, keep a supported incumbent and abstain on a newly exposed
// shot. A hypothetical catch never changes the real flight or key state.
pub(super) fn compare_shot(
    d: &mut Decision,
    action: Action,
    descent: &'static str,
    new_opportunity: bool,
    assess: impl Fn(&mut Decision) -> Option<&'static str>,
) -> Option<&'static str> {
    let mut alt = *d;
    let reference = assess(d);
    let Some(m) = d.evidence.learned.filter(|m| m.schema >= 7) else {
        return reference;
    };
    alt.comparison.forecast.measured = true;
    let trial = assess(&mut alt);
    let future = Continuation::new(
        Some(m),
        action == Action::Transfer,
        d.rush,
        alt.comparison
            .gap
            .selected
            .then(|| (alt.comparison.gap.contact.ceil() + 2.) * TICK),
    );
    use physics::forecast::Unsupported;
    let support = match d
        .anchor
        .map(|x| future.at_speed(m.speed, x, m.speed * future.delay))
    {
        Some(Ok(f)) if f.curve.fast() => "conditional-fast",
        Some(Ok(_)) => "reference",
        Some(Err(Unsupported::Speed)) => "outside-speed",
        Some(Err(Unsupported::Hook)) => "outside-hook",
        Some(Err(Unsupported::Schedule)) => "outside-schedule",
        None => "missing-lamp",
    };
    let trace = &mut d.comparison.forecast;
    trace.descent = descent;
    trace.support = support;
    trace.alternative = Some(if trial.is_some() {
        action
    } else {
        Action::Wait
    });
    if new_opportunity && trial.is_some() != reference.is_some() {
        d.comparison.gap.fire = false;
        d.comparison.gap.selected = false;
        d.comparison.rank.ranked = false;
        d.comparison.rank.choice = "uncertain-descent";
        return None;
    }
    reference
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Plan {
    pub next: Action,
    pub delay_ms: u16,
    pub expanded: usize,
    pub depth: u8,
    pub utility: i32,
    pub risk: i32,
}

impl Plan {
    pub fn now(self) -> Action {
        if self.delay_ms == 0 {
            self.next
        } else if self.next == Action::Release {
            Action::Hold
        } else {
            Action::Wait
        }
    }
}

#[derive(Clone, Copy)]
struct Path {
    start: f64,
    model: Prediction,
    margin: f64,
    swing: bool,
}

impl Path {
    fn feet(self, t: f64) -> f64 {
        self.model.feet_y(t - self.start)
    }

    fn contact(self) -> f64 {
        self.start + self.model.seconds
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Ground,
    Attached(Path, f64, f64), // earliest safe release, calibrated deadline
    Air(Path, f64),           // first allowed shot
    End,
}

#[derive(Clone, Copy)]
struct Node {
    stage: Stage,
    t: f64,
    outcome: Outcome,
    first: Option<(Action, f64)>,
    depth: u8,
    timing_cost: f64,
}

impl Node {
    fn choose(&mut self, action: Action, t: f64) {
        self.first.get_or_insert((action, t));
        self.depth += 1;
    }

    fn value(self) -> f64 {
        self.outcome.utility() - self.timing_cost
    }

    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        // An immediate legal launch has a closing window. Resolve that
        // timing tie before valuing hypothetical later pickups.
        let ready = |node: &Node| {
            node.outcome.calibrated()
                && matches!(node.first, Some((Action::Transfer | Action::Grapple, 0.)))
        };
        self.value()
            .total_cmp(&other.value())
            .then_with(|| ready(self).cmp(&ready(other)))
            .then_with(|| {
                self.outcome
                    .projected_score(self.t)
                    .total_cmp(&other.outcome.projected_score(other.t))
            })
    }
}

struct Search<'a> {
    world: World<'a>,
    jump: Option<(Prediction, f64)>,
    current: Decision,
    // At t=0 only observed poses can authorize a shot.
    shot: Option<Action>,
    beam: Vec<Node>,
    best: Option<Node>,
    expanded: usize,
}

impl<'a> Search<'a> {
    fn new(scene: &'a Scene, speed: f64, current: Decision) -> Self {
        Self {
            world: World::new(scene, speed),
            jump: physics::trajectory(speed, None),
            current,
            shot: None,
            beam: Vec::with_capacity(WIDTH * 6),
            best: None,
            expanded: 0,
        }
    }

    fn run(mut self, stage: Stage) -> Option<Plan> {
        let mut frontier = vec![Node {
            stage,
            t: 0.,
            outcome: Outcome::initial(self.world.scene, self.current.evidence),
            first: None,
            depth: 0,
            timing_cost: 0.,
        }];
        while !frontier.is_empty() {
            for n in frontier.drain(..) {
                match n.stage {
                    Stage::Ground => self.ground(n),
                    Stage::Attached(p, min, due) => self.release(n, p, min, due),
                    Stage::Air(p, ready) => self.air(n, p, ready),
                    Stage::End => unreachable!(),
                }
            }
            self.beam.sort_by(|a, b| b.compare(a));
            self.beam.truncate(WIDTH);
            std::mem::swap(&mut self.beam, &mut frontier);
        }
        // With no surviving visible path the controller retains its
        // calibrated recovery rule, e.g. a lamp still beyond a clipped gap.
        let best = self.best?;
        let (next, delay) = best.first?;
        Some(Plan {
            next,
            delay_ms: (delay * 1000.).ceil() as u16,
            expanded: self.expanded,
            depth: best.depth,
            utility: best.value().round() as i32,
            risk: best.outcome.risk.round() as i32,
        })
    }

    fn offer(&mut self, n: Node) {
        self.expanded += 1;
        if n.outcome.fatal {
            return;
        }
        if n.t >= HORIZON || matches!(n.stage, Stage::End) {
            if self.best.is_none_or(|old| n.compare(&old).is_gt()) {
                self.best = Some(n);
            }
        } else {
            self.beam.push(n);
        }
    }

    fn ground(&mut self, n: Node) {
        let w = &self.world;
        let cue_now = self.jump.is_some_and(|(model, margin)| {
            let landing = route::project(w.scene, w.speed, n.t + model.seconds, margin);
            route::takeoff_at(
                w.scene,
                w.speed,
                Some(landing),
                self.current.anchor,
                self.current.rush,
                ROOT_X + w.distance(n.t),
            )
            .is_some()
        });
        let mut walk = n;
        if cue_now {
            walk.timing_cost += MISSED_WINDOW;
        }
        if walk.first.is_none() {
            walk.choose(Action::Wait, 0.);
        }
        w.travel(&mut walk.outcome, n.t, HORIZON, None);
        walk.stage = Stage::End;
        self.offer(walk);
        let Some((model, margin)) = self.jump else {
            return;
        };
        for ticks in [0, 1, 3, 6, 9, 12, 18, 24, 30, 36] {
            let t = n.t + f64::from(ticks) * TICK;
            let w = &self.world;
            let root = ROOT_X + w.distance(t);
            if t >= HORIZON || root >= 751 {
                break;
            }
            let p = Path {
                start: t,
                model,
                margin,
                swing: false,
            };
            let landing = route::project(w.scene, w.speed, p.contact(), margin);
            let lamp = self.current.anchor.filter(|&x| x > root + 100);
            let cue = route::takeoff_at(
                w.scene,
                w.speed,
                Some(landing),
                lamp,
                self.current.rush,
                root,
            );
            // Allow a standalone prop to justify a detour only with a
            // complete, unobstructed landing interval and a reachable apex.
            let bonus = || {
                landing.clear
                    && w.scene.objects().iter().any(|m| {
                        let (x, y) = m.center();
                        matches!(m.kind, CHOCOLATE | SHIELD | MAGNET | FRAGMENT)
                            && y < 490
                            && x.abs_diff(root + w.distance(0.26)) <= 45
                    })
            };
            let edge = !landing.clear && w.edge_obstacle(p, root);
            if cue.is_none() && !edge && !bonus() {
                continue;
            }
            let mut tap = n;
            tap.choose(Action::Jump, t);
            // The jump model already contains the key-to-motion delay.
            // Feet are still on the floor until that delay expires.
            w.travel(&mut tap.outcome, n.t, t + INPUT_DELAY, None);
            tap.t = t + INPUT_DELAY;
            tap.stage = Stage::Air(p, t + 0.100 + COOLDOWN);
            // Favor the earliest calibrated cue over a marginal coin gain.
            // A deliberate optional detour must pay for the extra tap.
            tap.timing_cost += if cue.is_some() || edge { 0. } else { 5. };
            if ticks > 0 {
                tap.timing_cost += 4. + f64::from(ticks) * 0.25;
                if cue_now {
                    tap.timing_cost += MISSED_WINDOW;
                }
            }
            self.offer(tap);
        }
    }

    fn release(&mut self, n: Node, p: Path, min: f64, due: f64) {
        // No causal release-to-height model yet. Earlier release buys
        // cooldown time for another shot, without changing the fitted arc.
        for ticks in [0, 1, 3, 5] {
            let t = (due - f64::from(ticks) * TICK).max(min).max(n.t);
            let mut coast = n;
            coast.choose(Action::Release, t);
            self.world
                .travel(&mut coast.outcome, n.t, t.min(HORIZON), Some(p));
            coast.t = t;
            coast.timing_cost += (due - t) * 2. / TICK;
            coast.stage = Stage::Air(p, t + COOLDOWN);
            self.offer(coast);
            if t <= min || t <= n.t {
                break;
            }
        }
    }

    fn air(&mut self, n: Node, p: Path, ready: f64) {
        let w = &self.world;
        let contact = p.contact().max(n.t);
        let landing = route::project(w.scene, w.speed, contact, p.margin);
        let mut coast = n;
        if coast.first.is_none() {
            coast.choose(Action::Wait, 0.);
            // A selected gap rescue has already considered coasting and
            // delayed shots before pruning. Do not charge either twice.
            let cmp = self.current.comparison;
            let priced = cmp.gap.selected || cmp.rank.ranked;
            if !priced && self.current.evidence.policy.timing && cmp.advance {
                // The explicit scenarios already price the missed window.
                coast.timing_cost += (cmp.now.value - cmp.wait.value).max(0.);
            } else if self.shot.is_some() && !priced {
                coast.timing_cost += MISSED_WINDOW;
            }
        }
        w.travel(&mut coast.outcome, n.t, contact.min(HORIZON), Some(p));
        coast.stage = Stage::End;
        if contact <= HORIZON {
            if landing.clear {
                // Three grounding samples are required before another tap.
                coast.t = (contact + 2. * TICK).min(HORIZON);
                w.travel(&mut coast.outcome, contact, coast.t, None);
                coast.stage = Stage::Ground;
            } else {
                // Gaps and hits are real outcomes. An incomplete interval
                // or offscreen contact only increases uncertainty.
                w.travel(&mut coast.outcome, contact, HORIZON, None);
                coast.outcome.risk += 18.;
            }
        }
        // A delayed tap cannot make a clipped gap safe merely by pushing
        // its contact beyond the viewport. Keep searching for a lamp.
        let open_gap = !p.swing
            && landing.x >= 746
            && self
                .world
                .scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.right >= 746);
        // A strict winner already accounts for coasting and waiting.
        // Explore the consequences of this first action in the beam,
        // without letting an unpriced coast undo it.
        let committed =
            n.first.is_none() && self.current.comparison.rank.ranked && self.shot.is_some();
        if !open_gap
            && !(committed
                && self
                    .current
                    .evidence
                    .learned
                    .is_some_and(|m| m.profile.measured.is_some()))
        {
            self.offer(coast);
        }
        if landing.clear && !self.current.rush {
            return;
        }
        // The initial gap comparison already searched all future usable
        // launches. A WAIT must not revive the old reach ladder here.
        if n.first.is_none()
            && self.shot.is_none()
            && ((!p.swing && self.current.comparison.grapple.is_some())
                || (p.swing
                    && self.current.comparison.gap.physical
                    && self.current.comparison.rank.ranked))
            && self.current.comparison.gap.risk.is_some()
        {
            return;
        }
        let Some(lamp) = self.current.anchor else {
            return;
        };
        let action = if p.swing {
            Action::Transfer
        } else {
            Action::Grapple
        };
        let mut tried = 0;
        for tick in 0..=60 {
            let t = ready.max(n.t) + f64::from(tick) * TICK;
            let w = &self.world;
            let rescue = n.first.is_none() && self.current.comparison.gap.selected;
            if (rescue || committed) && tick > 0 {
                // All later starts were already swept. Do not resurrect
                // a rejected rescue via the ordinary launch heuristic.
                break;
            }
            let x = lamp - w.distance(t);
            if t >= contact || t >= HORIZON || x < 397 {
                break;
            }
            let mut face = p.feet(t).round() as i32 - 35;
            if p.swing
                && n.first.is_none()
                && let Some((_, y)) = self.current.frame.face
            {
                // While descending, anchor the short projection to the
                // measured pose. The fitted swing can be several ticks late.
                face = y + (p.feet(t) - p.feet(0.)).round() as i32;
            }
            let possible = if t == 0. {
                self.shot == Some(action)
            } else if p.swing {
                t > p.start + p.model.seconds * 0.65 && route::transfer_ready(x, face, w.speed)
            } else {
                route::grapple_ready(x, face, w.speed, t - p.start, self.current.rush)
            };
            if !possible {
                continue;
            }
            let mut shot = n;
            shot.choose(action, t);
            let contact = Continuation::new(
                self.current
                    .evidence
                    .learned
                    .filter(|_| self.current.comparison.forecast.measured),
                p.swing,
                self.current.rush,
                rescue.then(|| (self.current.comparison.gap.contact.ceil() + 2.) * TICK),
            );
            shot.t = (t + contact.delay).min(HORIZON);
            w.travel(&mut shot.outcome, n.t, shot.t, Some(p));
            // The lamp predicts a possible latch, never evidence of a real
            // hook. Replan on the observed third settled hook sample.
            shot.outcome.risk += 6.;
            if self.current.rush {
                // Stay on the elevated Rush coin path while it is active.
                shot.timing_cost -= 12.;
            }
            if let Some((model, margin)) = contact.project(w.speed, lamp, shot.t) {
                let swing = Path {
                    start: shot.t,
                    model,
                    margin,
                    swing: true,
                };
                let rush = self.current.rush && self.current.comparison.forecast.measured;
                let due = t + if rush {
                    super::flight::RUSH_HOLD
                } else {
                    release_after(model, shot.t - t)
                };
                let min = if model.fast() || rush {
                    due
                } else {
                    t + MIN_RELEASE
                };
                shot.stage = Stage::Attached(swing, min, due);
            } else {
                shot.outcome.risk += 18. + 4.;
                shot.stage = Stage::End;
            }
            // Avoid trading a viable launch window for a few distant coins.
            if tried > 0 && !(n.first.is_none() && self.current.comparison.rank.ranked) {
                shot.timing_cost += MISSED_WINDOW;
            }
            self.offer(shot);
            tried += 1;
            if tried == 3 {
                break;
            }
        }
    }
}

pub(super) fn ground(scene: &Scene, d: Decision, speed: f64) -> Option<Plan> {
    let search = Search::new(scene, speed, d);
    search.jump?;
    search.run(Stage::Ground)
}

// Only advance a shot over a visible hazard if the measured descent
// aligns at input time and would be too late one tick later.
pub(super) fn closing_transfer(scene: &Scene, recent: &[Frame; 3], x: i32, speed: f64) -> bool {
    let [a, b, f] = *recent;
    // Swing keeps the first timestamp of each distinct measurement. Never
    // mix face and cross heights in the velocity estimate. Crosses alone
    // require the entire gap, lamp approach and calibrated hook below.
    let healing = f.face.is_none();
    let heights = if healing {
        if scene.hp <= 0
            || recent.iter().any(|r| r.face.is_some() || r.feet.is_some())
            || !route::healing_descent(scene, recent, Some(x))
        {
            return false;
        }
        recent.map(|r| r.healing_y)
    } else {
        recent.map(|r| r.face.map(|p| p.1))
    };
    let ([Some(first), Some(prev), Some(face)], Some(last)) = (heights, b.anchor) else {
        return false;
    };
    let dt = f.t - a.t;
    if x <= 610
        || f.anchor != Some(x)
        || !(0.015..=0.080).contains(&dt)
        || first >= prev
        || prev >= face
        || !(1..=55).contains(&(last - x))
    {
        return false;
    }
    let vy = (f64::from(face - first) / dt).min(1100.);
    let project = |dt: f64| {
        (
            x - (dt * speed).round() as i32,
            face + (dt * vy).round() as i32,
        )
    };
    let (at_x, at_y) = project(INPUT_DELAY);
    let (next_x, next_y) = project(INPUT_DELAY + TICK);
    // Within normal reach, anticipate a laser or a skipped tick over a gap.
    let skipped = f64::from(last - x) > 1.5 * TICK * speed;
    if !healing
        && scene.objects().iter().any(|m| {
            (m.kind == LASER || (skipped && m.kind == GAP)) && (m.left..m.right).contains(&ROOT_X)
        })
        && route::transfer_ready(at_x, at_y, speed)
        && !route::transfer_ready(next_x, next_y, speed)
    {
        return true;
    }
    // A game tick is shorter than the input delay. The lamp can be
    // beyond reach on the next tick but aligned by dispatch. Only extend
    // the shot over a gap reaching the lamp, inside the calibrated fit.
    let hook = x - (speed * TRANSFER_DELAY).round() as i32 - TRANSFER_OFFSET;
    x - (speed * TICK).round() as i32 > 610
        && scene.rush <= 0
        && a.anchor
            .is_some_and(|first| (1..=55).contains(&(first - last)))
        && scene
            .objects()
            .iter()
            .any(|m| m.kind == GAP && m.left <= ROOT_X && m.right >= x)
        && physics::trajectory(speed, Some(hook)).is_some()
        && route::transfer_aligned(at_x, at_y, speed)
        && !route::transfer_aligned(next_x, next_y, speed)
}

pub(super) fn airborne(
    scene: &Scene,
    d: Decision,
    speed: f64,
    elapsed: f64,
    swing: Option<(Prediction, f64)>,
    shot: Option<Action>,
    release: Option<(f64, f64)>,
) -> Option<Plan> {
    let mut search = Search::new(scene, speed, d);
    let (model, margin) = swing.or(search.jump)?;
    let p = Path {
        start: -elapsed,
        model,
        margin,
        swing: swing.is_some(),
    };
    if p.contact() <= 0. {
        return None;
    }
    search.shot = shot;
    search.run(match release {
        Some((min, due)) => Stage::Attached(p, min, due),
        None => Stage::Air(p, 0.),
    })
}

#[cfg(test)]
#[path = "../../tests/unit/control/launch.rs"]
mod launch;
#[cfg(test)]
#[path = "../../tests/unit/control/planner.rs"]
mod tests;
