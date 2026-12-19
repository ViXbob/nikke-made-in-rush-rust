//! Causal Space policy shared by replay, live preview and live control.
//! Recorded key transitions are never inputs to this module.
mod belief;
mod blink;
mod history;
mod planner;
mod route;

#[cfg(test)]
#[path = "../../tests/unit/phase55.rs"]
mod phase55_tests;
#[cfg(test)]
#[path = "../../tests/unit/control.rs"]
mod tests;
#[cfg(test)]
#[path = "../../tests/unit/transfer.rs"]
mod transfer_tests;

use crate::physics::{self, Frame, Scroll};
use crate::vision::{Scene, kind::*};
use route::{Landing, next_anchor, project, takeoff, transfer_ready};

pub(crate) const STALE_US: u64 = 100_000;
const MAX_SWING_HOLD: f64 = 0.820;
const HEALING_TRACE_SECONDS: f64 = 0.080;

/// Separate switches support paired replay and single-feature ablation.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Policy {
    pub tracking: bool,
    pub timing: bool,
    pub shadow: bool,
}

impl Policy {
    pub fn predictive(enabled: bool) -> Self {
        Self {
            tracking: enabled,
            timing: enabled,
            shadow: false,
        }
    }
    fn active(self) -> bool {
        self.tracking || self.timing || self.shadow
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Suspended,
    Running,
    Jumping,
    Grappling,
    Releasing,
    Falling,
    GameOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Wait,
    Jump,
    Grapple,
    Transfer,
    Hold,
    Release,
}

impl Action {
    pub fn press(self) -> bool {
        matches!(self, Self::Jump | Self::Grapple | Self::Transfer)
    }
    pub fn down(self) -> bool {
        self.press() || self == Self::Hold
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decision {
    pub frame: Frame,
    pub state: State,
    pub action: Action,
    pub reason: &'static str,
    pub rush: bool,
    pub shield: bool,
    pub magnet_visible: bool,
    pub anchor: Option<i32>,
    pub landing: Option<(i32, bool)>,
    pub plan: Option<planner::Plan>,
    pub evidence: belief::Estimate,
    pub comparison: planner::window::Comparison,
    pub deadline: Option<f64>,
    pub timing_us: [u64; 3],
}

impl Decision {
    fn set(mut self, state: State, action: Action, reason: &'static str) -> Self {
        self.state = state;
        self.action = action;
        self.reason = reason;
        self
    }
}

struct Swing {
    confirmed: f64,
    // A latch outside the calibration range is still an observation.
    // Do not use an extrapolated landing for it.
    prediction: Option<(physics::Prediction, f64)>,
    // A transfer can latch while a pickup effect covers the entire pose.
    highest: Option<i32>,
    // A heal can start long after the hook has scrolled off the left edge.
    hook_at_edge: bool,
    following_heal: bool,
    // Last distinct pose measured together with its healing crosses.
    overlap: Option<Frame>,
    during_rush: bool,
    descent: [Frame; 3],
}

impl Swing {
    // A repeated capture provides no new velocity measurement. Keep the
    // original time of each pose. Hook confirmation and stop checks still
    // consume every callback through Controller::recent.
    fn observe(&mut self, frame: Frame, rush: bool) -> bool {
        self.during_rush |= rush;
        if frame.hook.is_none()
            && frame.face.is_some()
            && let (Some((_, foot)), Some(y)) = (frame.feet, frame.healing_y)
            && foot.abs_diff(y) <= 30
            && self
                .overlap
                .is_none_or(|p| p.feet != frame.feet || p.healing_y != Some(y))
        {
            self.overlap = Some(frame);
        }
        let last = self.descent[2];
        let pose = frame.face.is_some() && frame.feet.is_some();
        let crosses = self.following_heal
            && frame.face.is_none()
            && frame.feet.is_none()
            && frame.healing_y.is_some();
        if !(pose || crosses) || frame.hook.is_some() || frame.anchor.is_none() {
            self.descent = [Frame::default(); 3];
            return false;
        }
        if last.face == frame.face
            && last.anchor == frame.anchor
            && (pose || last.healing_y == frame.healing_y)
        {
            return false;
        }
        self.descent.rotate_left(1);
        self.descent[2] = frame;
        true
    }

    fn hold_time(&self, start: f64, rush: bool) -> f64 {
        // Median release-to-contact was 462 ms. Bound the hold even
        // when the hook was outside the calibrated range.
        if rush {
            0.455
        } else {
            self.prediction.map_or(0.640, |(p, _)| {
                (self.confirmed - start + p.seconds - 0.462).clamp(0.45, MAX_SWING_HOLD)
            })
        }
    }

    // When coins cover the crosses for a few images, compare their
    // reappearance to the last real overlap and the intervening pose.
    fn resumed_ascent(&self, scene: &Scene, prev: Frame, f: Frame) -> bool {
        let Some(last) = self.overlap else {
            return false;
        };
        let (Some((_, a)), Some((_, b)), Some(first), Some(y)) =
            (last.feet, prev.feet, last.healing_y, f.healing_y)
        else {
            return false;
        };
        f.t - last.t <= HEALING_TRACE_SECONDS
            && last.t < prev.t
            && f.hook.is_none()
            && prev.hook.is_none()
            && prev.healing_y.is_none()
            && last.face.zip(prev.face).is_some_and(|(u, v)| u.1 > v.1)
            && b < a
            && y < first
            && y.abs_diff(b) <= 30
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= 746)
    }

    // The first two crosses cannot yet supply a three-sample trace. Bridge
    // only the transition from a high, visible pose to a matching flash.
    // The fitted release can fall inside this interval. Never move it by
    // more than two game ticks or exceed the absolute hold limit.
    fn apex_flash(&self, scene: &Scene, recent: &[Frame; 3], start: f64) -> bool {
        let [a, b, f] = *recent;
        let (Some((_, face)), Some((_, feet)), Some(y)) = (a.face, a.feet, f.healing_y) else {
            return false;
        };
        if !self.hook_at_edge
            || self.prediction.is_none()
            || f.face.is_some()
            || f.feet.is_some()
            || scene.hp <= 0
            || scene.rush > 0
            || f.t - start >= (self.hold_time(start, false) + 2. / 60.).min(MAX_SWING_HOLD)
            || f.t - a.t > 0.080
            || a.healing_y.is_some()
            || recent.iter().any(|r| r.hook.is_some())
            || !f
                .motion
                .speed
                .is_some_and(|v| (400.0..=1150.0).contains(&v))
            || face > 305
            || feet.abs_diff(y) > 30
            || !scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && (m.left..m.right).contains(&physics::ROOT_X))
        {
            return false;
        }
        match (b.face, b.feet, b.healing_y) {
            (Some((_, prev)), Some((_, foot)), None) => prev <= face && foot.abs_diff(y) <= 30,
            (None, None, Some(prev)) => self.following_heal && prev.abs_diff(y) <= 15,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Flight {
    evidence: belief::Estimate,
    // Keep the reference time used to fit the swing, even when we
    // must wait another tick for a distinct confirmation measurement.
    fit_sample: Option<Frame>,
    launch: Option<f64>,
    jump_pressed: Option<f64>,
    gap_blink: bool,
    rising_face: Option<Frame>,
    laser_jump: bool,
    airborne: bool,
    swing: Option<Swing>,
    attempted: bool,
    healing_transfer: bool,
    held: Option<(Action, f64)>,
    released: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Controller {
    policy: Policy,
    belief: belief::Belief,
    scroll: Scroll,
    history: history::History,
    previous: Option<(u64, u64)>,
    recent: [Frame; 3],
    flight: Flight,
    still: usize,
    rush_jumped: bool,
    blink: blink::RunUp,
}

pub(crate) fn fresh(capture: u64, now: u64) -> bool {
    // SystemRelativeTime can lead the callback QPC clock slightly.
    capture.abs_diff(now) <= STALE_US
}

impl Controller {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }

    pub fn step(&mut self, scene: &Scene, capture: u64, observed: u64, focused: bool) -> Decision {
        let mut decision = self.decide(scene, capture, observed, focused);
        if self.policy.tracking {
            self.blink.observe(scene, decision);
        }
        decision.evidence.policy = self.policy;
        decision.deadline = self.flight.held.map(|(action, start)| {
            start
                + if action == Action::Jump {
                    0.1
                } else if let Some(s) = self.flight.swing.as_ref() {
                    s.hold_time(start, decision.rush)
                } else if self.flight.healing_transfer && !decision.frame.hook_in_range() {
                    0.135
                } else {
                    0.260
                }
        });
        decision
    }

    fn decide(&mut self, scene: &Scene, capture: u64, observed: u64, focused: bool) -> Decision {
        let stale = !fresh(capture, observed)
            || self
                .previous
                .replace((capture, observed))
                .is_some_and(|(c, o)| {
                    capture <= c
                        || observed <= o
                        || observed - o > STALE_US
                        || capture - c > STALE_US
                });
        let mut frame = Frame::new(scene, observed as f64 * 1e-6, focused, &mut self.scroll);
        let shield = scene.find(BUBBLE).is_some();
        // A launch or a hook transition changes the animation and invalidates
        // the prior shoe velocity. The independent glow can continue.
        let last = self.recent[2];
        if self.flight.held.is_some_and(|(_, start)| start == last.t)
            || last.hook.is_some() != frame.hook.is_some()
        {
            self.history.reset_pose();
        }
        let estimate = self.history.observe(&mut frame, shield);
        let evidence = if self.policy.active()
            && !stale
            && frame.active
            && scene.overflow == 0
            && scene.total_score < 0
        {
            let sigma = self.scroll.residual(frame.motion.speed.unwrap_or(0.));
            self.belief
                .observe(scene, &mut frame, &self.flight, sigma, self.policy)
        } else {
            belief::Estimate::default()
        };
        self.flight.evidence = evidence;
        if evidence.policy.tracking
            && evidence.exit
            && let Some(s) = &mut self.flight.swing
        {
            s.hook_at_edge = true;
        }
        self.still = if frame.motion.step == Some(0) {
            self.still + 1
        } else {
            0
        };
        let mut out = Decision {
            frame,
            state: State::Suspended,
            action: Action::Wait,
            reason: "waiting",
            rush: scene.rush > 0,
            shield,
            magnet_visible: scene.find(MAGNET).is_some(),
            anchor: next_anchor(scene),
            landing: None,
            plan: None,
            evidence,
            comparison: Default::default(),
            deadline: None,
            timing_us: [0; 3],
        };
        let hazards = self.history.hazards(scene, frame);
        let scene = hazards.as_ref().unwrap_or(scene);
        self.recent.rotate_left(1);
        self.recent[2] = frame;
        // Two lamps can be visible at once. During descent, measure the
        // one ahead of Ade, even while the old lamp is still leaving.
        // After a close shot keep tracking its lamp past firing range.
        if frame.hook.is_none() && out.anchor.is_some() {
            self.recent[2].anchor = out.anchor;
        }
        if self.policy.tracking && self.flight.swing.is_none() {
            if frame.hook.is_none_or(|(_, y)| y.abs_diff(288) > 2) {
                self.flight.fit_sample = None;
            } else if physics::attached(&self.recent) {
                self.flight.fit_sample.get_or_insert(frame);
            }
        }
        // A missed pose resets Flight. Re-arm a Rush jump only after
        // seeing Ade leave the floor, or on the next Rush.
        if !out.rush
            || frame.face.is_some_and(|(_, y)| y < 500) && frame.feet.is_some_and(|(_, y)| y < 550)
        {
            self.rush_jumped = false;
        }
        let stop = if scene.total_score >= 0 {
            out.state = State::GameOver;
            Some("result")
        } else if !focused {
            Some("focus")
        } else if stale {
            Some("stale")
        } else if scene.overflow != 0 || !frame.active {
            Some("unknown-screen")
        } else if scene.find(FLOOR).is_none() && scene.find(GAP).is_none() {
            Some("lost-terrain")
        } else if self.still >= 4 {
            Some("stationary")
        } else if out.rush && !self.flight.airborne && route::rush_runner(&frame) {
            if let Some((Action::Jump, start)) = self.flight.held {
                return self.flight.jump_tap(out, start);
            }
            if self.flight.launch.is_some_and(|t| frame.t - t > 0.20) {
                Some("no-takeoff")
            } else if !self.rush_jumped
                && self.flight.launch.is_none()
                // A Rush lane jump takes about six gauge points to
                // reach the first grapple. Reserve time for the hook.
                && (!self.policy.tracking || scene.rush >= 9)
                && route::rush_takeoff(scene, &self.recent, out.anchor)
            {
                self.rush_jumped = true;
                return self.flight.press(out, Action::Jump, "rush-lane");
            } else {
                let state = if self.flight.launch.is_some() {
                    State::Jumping
                } else if frame.grounded() {
                    State::Running
                } else {
                    State::Suspended
                };
                return out.set(state, Action::Wait, "rush-approach");
            }
        } else if let Some(d) = self.blink.recover(scene, out, &mut self.flight) {
            return d;
        } else if frame.face.is_none() || frame.feet.is_none() {
            if let Some(d) = self.flight.recover_gap_jump(scene, out) {
                return d;
            }
            // The takeoff flash can cover both markers for a few ticks.
            // Only complete an existing tap, with the same 100 ms bound.
            if self.rush_jumped
                && let Some((Action::Jump, start)) = self.flight.held
                && frame.support.is_some_and(|(l, r)| l <= 220 && r >= 740)
                && route::rush_lane(scene)
            {
                return self.flight.jump_tap(out, start);
            }
            if evidence.policy.tracking
                && self.flight.healing_transfer
                && evidence.projectile
                && let Some((Action::Transfer, start)) = self.flight.held
                && frame.hook.is_some_and(|(_, y)| y < 238)
            {
                out.comparison =
                    planner::window::projectile(scene, frame, evidence, frame.t - start);
                if out.comparison.advance
                    && self.flight.airborne
                    && self.flight.swing.is_none()
                    && Flight::healing_trace(scene, &self.recent).is_some()
                {
                    return out.set(State::Grappling, Action::Hold, "pending-transfer");
                }
            }
            if let Some(reason) = self.flight.occluded_hold(scene, &self.recent) {
                return out.set(State::Grappling, Action::Hold, reason);
            }
            if let Some((Action::Jump, start)) = self.flight.held
                && self.flight.airborne
                && scene.hp > 0
                && !out.rush
                && let (Some((_, face)), Some(y)) = (frame.face, frame.healing_y)
                && (395..=520).contains(&face)
                && (0..=65).contains(&(y - face))
                && (estimate.feet.is_some_and(|feet| feet.abs_diff(y) <= 60)
                    || self.recent[1]
                        .healing_y
                        .is_some_and(|prev| prev.abs_diff(y) <= 20))
            {
                return self.flight.jump_tap(out, start);
            }
            if !self.flight.attempted
                && self.flight.swing.is_none()
                && (self.flight.released.is_some()
                    || matches!(self.flight.held, Some((Action::Jump, _))))
                && (self.flight.launch.is_some_and(|t| frame.t - t <= 0.200)
                    || (self.policy.tracking
                        && self.flight.laser_jump
                        && frame.healing_y.is_some()
                        && self
                            .flight
                            .jump_pressed
                            .is_some_and(|t| frame.t - t <= 0.200)))
                && frame.hook.is_none()
            {
                let beam = self.flight.laser_jump && route::laser_approach(scene, &self.recent);
                if (self.flight.airborne || beam)
                    && let Some(y) = route::blink_ascent(scene, &self.recent)
                {
                    self.flight.airborne = true;
                    // End the tap now to leave time for the Space-up interval.
                    if matches!(self.flight.held, Some((Action::Jump, _))) {
                        return self.flight.release(out, State::Jumping, "blink-takeoff");
                    }
                    return self.flight.update(scene, &self.recent, out, y);
                }
                if beam {
                    // Release on lost pose as usual. Preserve only the
                    // jump clock until three visible faces confirm ascent.
                    if self.flight.held.is_some() {
                        return self.flight.release(out, State::Jumping, "lost-player");
                    }
                    return out.set(State::Jumping, Action::Wait, "watch-hook");
                }
            }
            if let Some(y) = self.flight.healing_height(scene, &self.recent) {
                return self.flight.update(scene, &self.recent, out, y);
            }
            if let Some(d) = self.flight.bridge(scene, &self.recent, out, estimate) {
                return d;
            }
            Some("lost-player")
        } else {
            None
        };
        if let Some(reason) = stop {
            if self.flight.held.is_some() {
                out.action = Action::Release;
            }
            self.flight = Flight::default();
            // Damage flashes hide Ade while terrain keeps moving. Scroll
            // expires old samples itself. Require a fresh pose after every loss.
            if reason != "lost-player" {
                self.scroll = Scroll::default();
                self.belief = belief::Belief::default();
                self.history = history::History::default();
                self.still = 0;
            }
            self.recent = [Frame::default(); 3];
            out.reason = reason;
            return out;
        }
        self.flight
            .update(scene, &self.recent, out, frame.face.unwrap().1)
    }
}

impl Flight {
    fn attached(&self, recent: &[Frame; 3]) -> bool {
        if self.evidence.policy.tracking {
            self.evidence.latch
        } else {
            physics::attached(recent)
        }
    }
    fn latch(&mut self, f: Frame) {
        self.airborne = true;
        let origin = self
            .fit_sample
            .take()
            .filter(|a| {
                f.t - a.t <= 0.080
                    && a.hook
                        .zip(f.hook)
                        .is_some_and(|(u, v)| (0..=55).contains(&(u.0 - v.0)))
            })
            .unwrap_or(f);
        self.swing = Some(Swing {
            confirmed: origin.t,
            prediction: origin
                .hook
                .zip(origin.motion.speed)
                .and_then(|((x, _), v)| physics::trajectory(v, Some(x))),
            highest: f.face.map(|p| p.1),
            hook_at_edge: false,
            following_heal: false,
            overlap: None,
            during_rush: false,
            descent: [Frame::default(); 3],
        });
        self.attempted = false;
    }

    fn hook_timeout(held: f64, recent: &[Frame; 3]) -> bool {
        // Two observations on the lamp row allow three more game ticks.
        let settling = recent[1..].iter().all(Frame::hook_in_range);
        held >= 0.260 || (held >= 0.210 && !settling)
    }

    fn healing_trace(scene: &Scene, recent: &[Frame; 3]) -> Option<[i32; 3]> {
        let [a, b, f] = *recent;
        let (first, prev, y) = (a.healing_y?, b.healing_y?, f.healing_y?);
        (scene.hp > 0
            && scene.rush <= 0
            && f.t - a.t <= HEALING_TRACE_SECONDS
            && first.abs_diff(prev) <= 55
            && prev.abs_diff(y) <= 55
            && (400.0..=1150.0).contains(&f.motion.speed?))
        .then_some([first, prev, y])
    }

    // The flash can hide the pose before the first hook pixel arrives.
    // Bridge input latency only with a moving lamp and a measured marker.
    // Beyond that require the hook on the lamp row. The normal three
    // observations are still needed to latch.
    fn pending_grapple(&self, scene: &Scene, recent: &[Frame; 3], held: f64) -> bool {
        let [_, b, f] = *recent;
        let (Some(prev), Some(x)) = (b.anchor, f.anchor) else {
            return false;
        };
        // One repeated healing image may follow two distinct contacts
        // on this shot. It consumes the original deadline and cannot
        // supply the third contact needed for attachment.
        let a = recent[0];
        if self.evidence.policy.tracking
            && held <= 0.135
            && f.t - a.t <= held
            && f.anchor == b.anchor
            && f.hook == b.hook
            && f.healing_y == b.healing_y
            && f.hook_in_range()
            && belief::follows_lamp(a, b, 2)
            && Self::healing_trace(scene, recent).is_some()
        {
            return true;
        }
        // A blink can cover the next observation immediately after
        // dispatch. The lamp keeps moving past the firing boundary.
        let beam = self.laser_jump
            && x >= 330
            && f.laser_top.is_some()
            && scene.hp > 0
            && scene.rush < 0
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == LASER && m.left <= physics::ROOT_X && m.right >= x);
        let gap = self.gap_blink
            && self.evidence.blink
            && x >= 330
            && scene.hp > 0
            && scene.rush < 0
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= x);
        if held > 0.135
            || !(1..=55).contains(&(prev - x))
            || (!beam
                && !gap
                && Self::healing_trace(scene, recent).is_none()
                && route::blink_ascent(scene, recent).is_none())
        {
            return false;
        }
        match f.hook {
            None => held <= 0.060 && b.hook.is_none(),
            Some((u, y)) => {
                (held <= 0.060 && (330..=x + 75).contains(&u) && (238..=347).contains(&y))
                    || (f.hook_in_range() && u.abs_diff(x) <= 75)
            }
        }
    }

    // On a long transfer the projectile rises to the right for several
    // ticks before it settles and starts moving left with the chandelier.
    fn flying_transfer(scene: &Scene, recent: &[Frame; 3], held: f64) -> bool {
        let [a, b, f] = *recent;
        let (Some(lamp), Some(last)) = (f.anchor, b.anchor) else {
            return false;
        };
        if held > 0.135 || Self::healing_trace(scene, recent).is_none() {
            return false;
        }
        // One duplicate can follow a measured advance. It buys no time
        // beyond the same input and projectile deadlines.
        let duplicate = last == lamp
            && b.hook == f.hook
            && b.healing_y == f.healing_y
            && a.anchor.is_some_and(|x| (1..=55).contains(&(x - last)));
        let Some((x, y)) = f.hook else {
            let resumed = a.anchor == b.anchor
                && a.healing_y == b.healing_y
                && b.hook.is_none()
                && (1..=55).contains(&(last - lamp))
                && matches!((b.healing_y, f.healing_y), (Some(u), Some(v)) if v > u);
            return held <= 0.060 && (duplicate || resumed);
        };
        if !duplicate && !(1..=55).contains(&(last - lamp)) {
            return false;
        }
        (f.hook_in_range() && x.abs_diff(lamp) <= 75)
            || (held <= 0.100
                && (330..lamp).contains(&x)
                && (238..=347).contains(&y)
                && (duplicate
                    || b.hook.map_or(held <= 0.060, |(u, v)| {
                        (1..=80).contains(&(x - u)) && (1..=55).contains(&(v - y))
                    })))
    }

    // On a steep throw the measured projectile can exit the top of the
    // search region before snapping to its lamp. Bound that gap by the
    // flight deadline. For settling, require two distinct hook positions
    // on the same moving lamp. Only the third can confirm a catch.
    fn transfer_progress(scene: &Scene, recent: &[Frame; 3], held: f64) -> bool {
        let [a, b, f] = *recent;
        let (Some(x), Some(prev), Some(start)) = (f.anchor, b.anchor, a.anchor) else {
            return false;
        };
        if held >= 0.210
            || Self::healing_trace(scene, recent).is_none()
            || !(0..=55).contains(&(start - prev))
            || !(0..=55).contains(&(prev - x))
            || start <= x
            || !(route::laser_crossing(scene, x)
                || scene
                    .objects()
                    .iter()
                    .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= x))
        {
            return false;
        }
        if f.hook.is_none() {
            let last = if b.hook.is_some() { b } else { a };
            return held <= 0.100
                && f.t - last.t <= 0.050
                && last
                    .hook
                    .is_some_and(|(u, y)| y < 238 && (330..x).contains(&u) && x - u <= 150)
                && a.healing_y < f.healing_y;
        }
        // The first settling sample must arrive within 135 ms of launch.
        // A duplicate may consume wall time, but adds no latch evidence.
        let paired = |p: Frame| {
            p.hook
                .zip(p.anchor)
                .is_some_and(|((u, y), v)| y.abs_diff(288) <= 2 && u.abs_diff(v) <= 75)
        };
        recent.iter().copied().all(paired)
            && held - (f.t - a.t) <= 0.135
            && recent.windows(2).all(|pair| {
                let (u, v) = (pair[0].hook.unwrap().0, pair[1].hook.unwrap().0);
                let shift = pair[0].anchor.unwrap() - pair[1].anchor.unwrap();
                (0..=55).contains(&(u - v)) && shift.abs_diff(u - v) <= 5
            })
    }

    // A healing flash or a low catch can hide Ade as the hook settles.
    // This can extend a dispatched hold only. It never initiates a shot.
    fn occluded_hold(&mut self, scene: &Scene, recent: &[Frame; 3]) -> Option<&'static str> {
        let (action @ (Action::Grapple | Action::Transfer), start) = self.held? else {
            return None;
        };
        let [_, b, f] = *recent;
        let held = f.t - start;
        if self.swing.is_none() {
            if !self.airborne || Self::hook_timeout(held, recent) {
                return None;
            }
            let attached = self.attached(recent);
            if action == Action::Grapple && !attached && self.pending_grapple(scene, recent, held) {
                return Some("pending-grapple");
            }
            // Healing can start with a fully visible pose at dispatch.
            // Switch to recovery only on a measured outgoing projectile.
            if action == Action::Transfer && !attached {
                let flying = Self::flying_transfer(scene, recent, held);
                if self.evidence.policy.tracking && held <= 0.060 && f.hook.is_some() && flying {
                    self.healing_transfer = true;
                }
                if self.healing_transfer
                    && (flying
                        || (self.evidence.policy.tracking
                            && Self::transfer_progress(scene, recent, held)))
                {
                    return Some("pending-transfer");
                }
            }
            let (x, y) = f.hook?;
            // Observed chandelier centers were -73 to +65 px from the hook.
            let lamp = f.anchor?;
            if y.abs_diff(288) > 2 || lamp.abs_diff(x) > 75 {
                return None;
            }
            let visible = |p: &Frame| p.face.is_some() && p.feet.is_some();
            if action == Action::Grapple || !visible(&b) {
                // On a first shot the last visible pose must already
                // show the hook settling. Reject a single fly-by, even
                // if the projectile happens to cross the lamp row.
                let dx = b.hook?.0 - x;
                let shift = b.anchor? - lamp;
                if !(-2..=55).contains(&dx) || shift.abs_diff(dx) > 5 {
                    return None;
                }
                if action == Action::Grapple
                    && (!b.hook_in_range() || b.t < start || (visible(&b) && (dx < 5 || shift < 5)))
                {
                    return None;
                }
            }
            if attached {
                self.latch(f);
            } else {
                // A fly-by can cross the lamp row. Allow at most two
                // hidden observations before requiring a confirmed latch.
                let last = recent[..2].iter().rfind(|p| visible(p))?;
                return (f.t - last.t <= 0.080 && recent[1..].iter().any(Frame::hook_in_range))
                    .then_some("settling-hook");
            }
        }
        let swing = self.swing.as_mut()?;
        // A newly visible cross can overlap the last real foot. Treat the
        // observation as a pose at the transition, retaining the raw cross
        // for the independent three-sample descent.
        let mut apex = *recent;
        if self.evidence.policy.tracking
            && let (Some((_, foot)), Some(y), Some(now)) = (b.feet, b.healing_y, f.healing_y)
            && b.face.is_some()
            && foot.abs_diff(y) <= 30
            && (0..=35).contains(&(y - now))
        {
            apex[1].healing_y = None;
        }
        if swing.apex_flash(scene, &apex, start) {
            swing.following_heal = true;
            return Some("healing-swing");
        }
        if f.t - swing.confirmed <= 0.350
            && held < swing.hold_time(start, scene.rush > 0)
            && physics::tracking_hook(recent)
        {
            swing.hook_at_edge = f.hook.is_some_and(|(x, _)| x <= 240);
            return Some("tracking-hook");
        }
        None
    }

    fn rising_with_crosses(a: Frame, b: Frame, first: i32, prev: i32) -> bool {
        a.face.zip(b.face).is_some_and(|(u, v)| v.1 < u.1)
            && a.feet.zip(b.feet).is_some_and(|(u, v)| {
                v.1 < u.1 && u.1.abs_diff(first) <= 30 && v.1.abs_diff(prev) <= 30
            })
    }

    // A full-width beam can outlast the first lamp. Before another lamp
    // enters view, require two rising poses followed by a third rising
    // cross. This evidence can only carry an existing hold.
    fn rising_over_beam(scene: &Scene, recent: &[Frame; 3]) -> bool {
        let [a, b, f] = *recent;
        let [Some(first), Some(prev), Some(y)] = recent.map(|p| p.healing_y) else {
            return false;
        };
        let valid_speed = |p: Frame| {
            p.motion
                .speed
                .is_some_and(|v| (400.0..=1150.0).contains(&v))
        };
        // Scroll landmarks may vanish on one observation. Keep speed
        // unknown in that frame so no shot can use a stale measurement.
        let dropout =
            f.motion.speed.is_none() && f.t - b.t <= 0.050 && valid_speed(a) && valid_speed(b);
        route::laser_crossing(scene, 746)
            && (valid_speed(f) || dropout)
            && recent
                .iter()
                .all(|p| p.hook.is_none() && p.laser_top.is_some())
            && f.t - a.t <= HEALING_TRACE_SECONDS
            && (1..=55).contains(&(first - prev))
            && (1..=55).contains(&(prev - y))
            && Self::rising_with_crosses(a, b, first, prev)
    }

    // A short dropout can preserve an already calibrated flight. Never
    // dispatch a shot or latch a hook from an extrapolated position.
    fn bridge(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        out: Decision,
        estimate: history::Estimate,
    ) -> Option<Decision> {
        let [a, b, f] = *recent;
        let swing = self.swing.as_mut()?;
        let (model, _) = swing.prediction?;
        if !self.airborne
            || scene.hp <= 0
            || out.rush
            || !swing.hook_at_edge
            || f.t - swing.confirmed >= model.seconds
        {
            return None;
        }
        // A measured HP gain corroborates the first crosses. Keep the
        // old fitted deadline, even if the next lamp has not entered yet.
        let remaining = self.held.and_then(|(action, start)| {
            matches!(action, Action::Grapple | Action::Transfer)
                .then(|| swing.hold_time(start, false) - (f.t - start))
        });
        let pickup = self.evidence.policy.tracking
            && self.evidence.recent_heal
            && !swing.following_heal
            && !estimate.recently_shielded;
        let first_cross = pickup
            && remaining.is_some_and(|t| t <= HEALING_TRACE_SECONDS)
            && f.t - a.t <= HEALING_TRACE_SECONDS
            && recent.iter().all(|p| p.hook.is_none())
            && a.face
                .zip(b.face)
                .is_some_and(|(p, q)| q.1 < p.1 && q.1 <= 345)
            && b.feet
                .zip(f.healing_y)
                .is_some_and(|(feet, y)| feet.1.abs_diff(y) <= 40)
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= 746);
        let resumed = self.evidence.policy.tracking
            && self.held.is_some()
            && !swing.following_heal
            && swing.resumed_ascent(scene, b, f);
        let rising = self.evidence.policy.tracking
            && remaining.is_some_and(|t| {
                t <= HEALING_TRACE_SECONDS
                    || (pickup && t <= 2. * HEALING_TRACE_SECONDS && f.motion.speed.is_some())
            })
            && !swing.following_heal
            && !estimate.recently_shielded
            && Self::rising_over_beam(scene, recent);
        if !rising && !(400.0..=1150.0).contains(&f.motion.speed?) {
            return None;
        }
        let laser = !estimate.recently_shielded
            && out.anchor.is_some_and(|x| route::laser_crossing(scene, x));
        let gap = scene
            .objects()
            .iter()
            .any(|m| m.kind == GAP && (m.left..m.right).contains(&physics::ROOT_X));
        if !gap && !laser && !rising {
            return None;
        }
        if let Some((_, start)) = self.held {
            if f.t - start >= swing.hold_time(start, false) {
                return None;
            }
            // Near the left clip boundary a repeated image can shrink the
            // measured hook travel below the acquisition threshold. Require
            // a moving chandelier and recent agreement of feet and crosses.
            if let Some((x, y)) = f.hook {
                let (prev, row) = b.hook?;
                if x > 240
                    || y.abs_diff(288) > 2
                    || row.abs_diff(288) > 2
                    || !(1..=35).contains(&(prev - x))
                    || !(1..=55).contains(&(b.anchor? - f.anchor?))
                    || estimate.healing?.abs_diff(estimate.feet?) > 45
                {
                    return None;
                }
            } else if !swing.following_heal && !rising && !resumed && !first_cross {
                return None;
            }
        } else if f.hook.is_some() || self.released.is_none() {
            return None;
        }
        let supported = match f.healing_y {
            Some(y) => {
                let continuing = swing.following_heal
                    && f.t - b.t <= 0.080
                    && b.healing_y.is_some_and(|prev| prev.abs_diff(y) <= 55);
                // During rotation the lowest cross can move a full
                // sprite height from the last measured shoe line.
                let close = estimate.feet.is_some_and(|feet| feet.abs_diff(y) <= 55)
                    || estimate
                        .healing
                        .is_some_and(|cross| cross.abs_diff(y) <= 40);
                continuing || close
            }
            None if !swing.following_heal
                && f.hook.is_none()
                && self.held.is_none()
                && estimate.feet.is_some()
                && (1..=55).contains(&(b.anchor? - out.anchor?)) =>
            {
                return Some(out.set(State::Releasing, Action::Wait, "coast"));
            }
            None => estimate.healing.is_some() && (swing.following_heal || f.hook.is_some()),
        };
        if !supported {
            return None;
        }
        swing.following_heal = true;
        if self.held.is_some() {
            Some(out.set(State::Grappling, Action::Hold, "healing-swing"))
        } else {
            Some(out.set(State::Releasing, Action::Wait, "coast"))
        }
    }

    // The hook normally leaves the screen well before the top of a swing.
    // Follow the measured chocolate crosses only across a witnessed exit.
    fn healing_height(&mut self, scene: &Scene, recent: &[Frame; 3]) -> Option<i32> {
        let [a, b, f] = *recent;
        let [first, prev, y] = Self::healing_trace(scene, recent)?;
        if !self.airborne {
            return None;
        }
        let Some(swing) = self.swing.as_mut() else {
            // The next capture can still show the same glow before the
            // transfer shot appears. Wait only through the input latency.
            let (Action::Transfer, start) = self.held? else {
                return None;
            };
            return (f.t - start <= 0.060
                && f.hook.is_none()
                && route::healing_descent(scene, recent, next_anchor(scene)))
            .then_some(y);
        };
        let (p, _) = swing.prediction?;
        if f.hook.is_some() || f.t - swing.confirmed >= p.seconds {
            return None;
        }
        if !swing.following_heal {
            let (Action::Grapple | Action::Transfer, _) = self.held? else {
                return None;
            };
            // At the edge the hook is clipped at X 209. If it left earlier,
            // require two measured poses rising with the crosses over a gap
            // that still spans the remaining viewport.
            let exit = match (a.hook, b.hook) {
                (Some((x0, y0)), Some((x1, y1))) => {
                    x1 <= 240
                        && (1..=55).contains(&(x0 - x1))
                        && y0.abs_diff(288) <= 2
                        && y1.abs_diff(288) <= 2
                }
                (None, None) => {
                    swing.hook_at_edge
                        && Self::rising_with_crosses(a, b, first, prev)
                        && scene
                            .objects()
                            .iter()
                            .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= 746)
                }
                _ => false,
            };
            if !exit || first - y < 5 || prev < y {
                return None;
            }
            swing.following_heal = true;
        }
        Some(y)
    }

    fn press(&mut self, out: Decision, action: Action, why: &'static str) -> Decision {
        self.held = Some((action, out.frame.t));
        self.healing_transfer =
            action == Action::Transfer && (out.frame.face.is_none() || out.frame.feet.is_none());
        if action == Action::Jump {
            self.jump_pressed = Some(out.frame.t);
            self.gap_blink =
                self.evidence.policy.tracking && self.evidence.blink && why == "gap-route";
            self.rising_face = None;
            self.laser_jump = why == "laser-route";
            self.launch = Some(out.frame.t);
            out.set(State::Jumping, action, why)
        } else {
            self.attempted = true;
            self.fit_sample = None;
            self.swing = None;
            out.set(State::Grappling, action, why)
        }
    }

    fn release(&mut self, out: Decision, state: State, why: &'static str) -> Decision {
        self.held = None;
        self.released = Some(out.frame.t);
        out.set(state, Action::Release, why)
    }

    fn jump_tap(&mut self, out: Decision, start: f64) -> Decision {
        if out.frame.t - start >= 0.100 {
            self.release(out, State::Jumping, "tap-complete")
        } else {
            out.set(State::Jumping, Action::Hold, "jump-tap")
        }
    }

    fn update(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut out: Decision,
        tracked_y: i32,
    ) -> Decision {
        let f = out.frame;
        let now = f.t;
        let healing = f.face.is_none() || f.feet.is_none();
        let grounded = recent.iter().all(|r| r.grounded() && r.hook.is_none());
        let speed = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v));
        if grounded && self.airborne {
            let held = self.held.is_some();
            *self = Self::default();
            if held {
                return self.release(out, State::Running, "landed");
            }
        }
        if !self.airborne && (f.feet.is_some_and(|(_, y)| y < 565) || tracked_y < 510) {
            // Reconcile against the visible takeoff, including manual
            // jumps that happened before or after our proposed tap.
            self.launch = Some(now - 0.045);
            self.airborne = true;
        }
        // After an occlusion a low latch can reappear at floor height over
        // a gap. Three settled hook samples restore the swing, never a hold.
        if (self.airborne || f.support.is_none()) && self.swing.is_none() && self.attached(recent) {
            self.latch(f);
        }

        let new_pose = self.swing.as_mut().is_some_and(|swing| {
            if let Some((x, _)) = f.hook {
                swing.hook_at_edge = x <= 240 && physics::tracking_hook(recent);
            }
            swing.highest = Some(swing.highest.map_or(tracked_y, |y| y.min(tracked_y)));
            swing.observe(recent[2], out.rush)
        });
        let estimate = speed.and_then(|v| {
            let (remaining, margin) = if let Some(s) = &self.swing {
                let (p, margin) = s.prediction?;
                (s.confirmed + p.seconds - now, margin)
            } else {
                let (duration, margin) = physics::landing(v, None)?;
                (self.launch.unwrap_or(now) + duration - now, margin)
            };
            (remaining >= -margin).then(|| project(scene, v, remaining, margin))
        });
        out.landing = estimate.map(|l| (l.x, l.clear));

        if let Some((action, start)) = self.held {
            let held = now - start;
            if action == Action::Jump {
                return self.jump_tap(out, start);
            }
            if let Some(swing) = &self.swing {
                let due = swing.hold_time(start, out.rush) - held;
                if due <= 0. {
                    return self.release(out, State::Releasing, "swing-release");
                }
                if !healing
                    && !out.rush
                    && let Some(v) = speed
                    && swing.prediction.is_some()
                {
                    let min = (0.45 - held).max(0.);
                    out.plan = planner::airborne(
                        scene,
                        out,
                        v,
                        now - swing.confirmed,
                        swing.prediction,
                        None,
                        Some((min, due)),
                    );
                    if out.plan.is_some_and(|p| p.now() == Action::Release) {
                        return self.release(out, State::Releasing, "planned-release");
                    }
                }
                return out.set(
                    State::Grappling,
                    Action::Hold,
                    if healing { "healing-swing" } else { "attached" },
                );
            }
            if Self::hook_timeout(held, recent) {
                return self.release(out, State::Falling, "hook-timeout");
            }
            return out.set(State::Grappling, Action::Hold, "await-hook");
        }

        let ready = self.released.is_none_or(|t| now - t >= 0.060);
        if grounded && self.launch.is_none() {
            let Some(v) = speed else {
                return out.set(State::Running, Action::Wait, "measure-speed");
            };
            if ready {
                let cue = takeoff(scene, v, estimate, out.anchor, out.rush);
                out.plan = planner::ground(scene, out, v);
                if out.plan.map_or(cue.is_some(), |p| p.now() == Action::Jump) {
                    let why = cue.unwrap_or(if estimate.is_some_and(|l| l.clear) {
                        "pickup-route"
                    } else {
                        "edge-obstacle"
                    });
                    return self.press(out, Action::Jump, why);
                }
            }
            return out.set(State::Running, Action::Wait, "approach");
        }

        let elapsed = now - self.launch.unwrap_or(now);
        if !self.airborne {
            // Do not keep tapping on an unresponsive screen.
            if self.launch.is_some() && elapsed > 0.20 {
                return out.set(State::Suspended, Action::Wait, "no-takeoff");
            }
            return out.set(
                if self.launch.is_some() {
                    State::Jumping
                } else if f.grounded() {
                    State::Suspended
                } else {
                    State::Falling
                },
                Action::Wait,
                "confirm-pose",
            );
        }
        let clear = estimate.is_some_and(|Landing { clear, .. }| clear);
        // A leftover Rush lamp can outlive the gauge. Flat floor is
        // safe even if the jump or swing has no fitted landing estimate.
        let exiting_rush = scene.rush == 0
            && (self.swing.as_ref().is_some_and(|s| s.during_rush)
                || (out.evidence.policy.tracking && out.evidence.rush_exit))
            && f.support.is_some_and(|(l, r)| l <= 220 && r >= 740)
            && !scene
                .objects()
                .iter()
                .any(|m| matches!(m.kind, GAP | LASER | OBSTACLE));
        let can_fire = ready
            && !self.attempted
            && f.hook.is_none()
            && speed.is_some()
            && (out.rush || !clear)
            && !exiting_rush;
        if let Some(swing) = &self.swing {
            let descending = swing
                .highest
                .is_some_and(|y| y <= 305 && tracked_y >= y + 40);
            if can_fire
                && descending
                && let Some((x, v)) = out.anchor.zip(speed)
            {
                let aligned = transfer_ready(x, tracked_y, v)
                    && (!healing
                        || route::healing_descent(scene, recent, out.anchor)
                        || (new_pose && route::healing_descent(scene, &swing.descent, out.anchor)));
                let closing = new_pose
                    && ((!healing && planner::closing_transfer(scene, recent, x, v))
                        || planner::closing_transfer(scene, &swing.descent, x, v));
                // Consider a legal immediate shot before applying the
                // nominal range gate. Waiting may skip the entire window.
                if new_pose && out.evidence.policy.active() {
                    out.comparison = planner::window::evaluate(scene, &swing.descent, out, x, v);
                }
                let advance = out.evidence.policy.timing && out.comparison.advance;
                let shot = (aligned || closing || advance).then_some(Action::Transfer);
                if swing.prediction.is_some() && !healing {
                    out.plan = planner::airborne(
                        scene,
                        out,
                        v,
                        now - swing.confirmed,
                        swing.prediction,
                        shot,
                        None,
                    );
                }
                if shot.is_some() && out.plan.is_none_or(|p| p.now() == Action::Transfer) {
                    let why = if healing {
                        "healing-transfer"
                    } else if closing {
                        "closing-transfer"
                    } else if advance && !aligned {
                        "window-transfer"
                    } else {
                        "next-chandelier"
                    };
                    return self.press(out, Action::Transfer, why);
                }
            }
            return out.set(
                if descending {
                    State::Falling
                } else {
                    State::Releasing
                },
                Action::Wait,
                "coast",
            );
        }
        if can_fire && let Some((x, v)) = out.anchor.zip(speed) {
            let shot =
                route::grapple_ready(x, tracked_y, v, elapsed, out.rush).then_some(Action::Grapple);
            out.plan = planner::airborne(scene, out, v, elapsed, None, shot, None);
            if shot.is_some() && out.plan.is_none_or(|p| p.now() == Action::Grapple) {
                let reason = if f.feet.is_none() {
                    "blink-grapple"
                } else {
                    "chandelier"
                };
                return self.press(out, Action::Grapple, reason);
            }
        }
        out.set(
            if elapsed < 0.265 {
                State::Jumping
            } else {
                State::Falling
            },
            Action::Wait,
            if clear { "landing-clear" } else { "watch-hook" },
        )
    }
}
