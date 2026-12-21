//! Causal Space policy shared by replay, live preview and live control.
//! Recorded key transitions are never inputs to this module.
mod belief;
mod blink;
mod flight;
pub(crate) mod gauge;
mod history;
pub(crate) mod learning;
mod planner;
mod route;
pub(crate) mod rush;

#[cfg(test)]
#[path = "../../tests/unit/control/collection_replay.rs"]
mod collection_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/grapple_replay.rs"]
mod grapple_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/lifecycle.rs"]
mod lifecycle;
#[cfg(test)]
#[path = "../../tests/unit/control/live.rs"]
mod live_runs;
#[cfg(test)]
#[path = "../../tests/unit/control/motion_replay.rs"]
mod motion_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/rescue_replay.rs"]
mod rescue_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/risk_replay.rs"]
mod risk_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/rush_replay.rs"]
mod rush_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/controller.rs"]
mod tests;
#[cfg(test)]
#[path = "../../tests/unit/control/transfer_replay.rs"]
mod transfer_replay;
#[cfg(test)]
#[path = "../../tests/unit/control/visibility.rs"]
mod visibility;

use crate::physics::{self, Frame, Scroll};
use crate::vision::{Scene, kind::*};
use flight::{Flight, Pending};
use route::next_anchor;

pub(crate) const STALE_US: u64 = 100_000;

/// Separate switches support paired replay and single-feature ablation.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Policy {
    // Offline comparison only. Never configurable through a model.
    pub(crate) primary_points: bool,
    pub tracking: bool,
    pub timing: bool,
    pub shadow: bool,
    pub continuity: bool,
    pub intercept: bool,
    pub rescue: bool,
}

impl Policy {
    pub fn predictive(enabled: bool) -> Self {
        Self {
            primary_points: false,
            tracking: enabled,
            timing: enabled,
            shadow: false,
            continuity: enabled,
            intercept: enabled,
            rescue: enabled,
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
    /// Optional unanchored pickup shot, separate from attachment attempts.
    Collect,
}

impl Action {
    pub fn press(self) -> bool {
        matches!(
            self,
            Self::Jump | Self::Grapple | Self::Transfer | Self::Collect
        )
    }
    pub fn down(self) -> bool {
        self.press() || self == Self::Hold
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Decision {
    pub rush_face: bool,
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
    pub flight: flight::Trace,
    pub deadline: Option<f64>,
    pub timing_us: [u64; 3],
    pub recovery: flight::RecoveryTrace,
}

impl Decision {
    fn set(mut self, state: State, action: Action, reason: &'static str) -> Self {
        self.state = state;
        self.action = action;
        self.reason = reason;
        self
    }
}

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Controller {
    online: Option<Box<learning::Online>>,
    gauge: gauge::Gauge,
    policy: Policy,
    belief: belief::Belief,
    scroll: Scroll,
    history: history::History,
    previous: Option<(u64, u64)>,
    recent: [Frame; 3],
    flight: Flight,
    still: usize,
    rush_jumped: bool,
    rush_entry: rush::Entry,
    blink: blink::RunUp,
}

pub(crate) fn fresh(capture: u64, now: u64) -> bool {
    // SystemRelativeTime can lead the callback QPC clock slightly.
    capture.abs_diff(now) <= STALE_US
}

impl Controller {
    pub(crate) fn review_primary_points(&mut self) {
        self.policy.primary_points = true;
    }
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }

    pub fn step(&mut self, scene: &Scene, capture: u64, observed: u64, focused: bool) -> Decision {
        self.step_with_face(scene, capture, observed, focused, false)
    }

    pub(crate) fn step_with_face(
        &mut self,
        scene: &Scene,
        capture: u64,
        observed: u64,
        focused: bool,
        rush_face: bool,
    ) -> Decision {
        let mut decision = self.decide(scene, capture, observed, focused, rush_face);
        if self.policy.tracking {
            self.blink.observe(scene, decision);
        }
        // These annotations never defer key-up or change reset behavior.
        // Only a verified result can retrospectively confirm the ending.
        if decision.action == Action::Release
            && decision.reason == "lost-player"
            && decision.evidence.learned.is_some_and(|m| m.schema >= 4)
        {
            if self.gauge.entering() {
                decision.reason = "rush-transition"
            } else if scene.hp == 0 && scene.rush < 0 {
                decision.reason = "empty-gauge"
            }
        }
        decision.evidence.policy = self.policy;
        if self.policy.continuity {
            self.flight.freeze_release(&decision);
        }
        decision.deadline = self.flight.deadline(&decision);
        if self.policy.continuity {
            decision.flight = self.flight.trace();
        }
        decision
    }

    fn decide(
        &mut self,
        scene: &Scene,
        capture: u64,
        observed: u64,
        focused: bool,
        rush_face: bool,
    ) -> Decision {
        let previous = self.previous;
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
        let modern = self.online.as_ref().is_some_and(|o| o.base.schema >= 4);
        let filtered = if modern
            && focused
            && !stale
            && scene.fragments >= 0
            && scene.total_score < 0
            && scene.overflow == 0
            && self.gauge.observe(scene).is_none()
            && scene.hp >= 0
        {
            // Suppress only the private policy view during a gauge sweep.
            let mut filtered = scene.clone();
            filtered.hp = -1;
            Some(filtered)
        } else {
            None
        };
        let scene = filtered.as_ref().unwrap_or(scene);
        let timing = previous
            .filter(|_| !stale)
            .map(|(c, o)| crate::physics::Timing {
                capture_offset_us: capture as i64 - observed as i64,
                interval_us: observed - o,
                capture_interval_us: capture - c,
                progress: None,
                previous_progress: self.flight.evidence.progress,
            });
        let (mut out, estimate) = self.observe(scene, observed, focused, stale, timing);
        let rush_study = self
            .online
            .as_ref()
            .and_then(|o| o.base.rush_entry)
            .unwrap_or_default();
        out.rush_face = rush_study.face && rush_face;
        let frame = out.frame;
        // Repeats consume observation time, but cannot renew hazard
        // tracks or count as separate failed detections.
        let hazards = if out.evidence.learned.is_some_and(|m| m.schema >= 7)
            && frame.motion.step == Some(0)
        {
            None
        } else {
            self.history.hazards(scene, frame)
        };
        let scene = hazards.as_ref().unwrap_or(scene);
        self.remember(&out);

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
        } else {
            None
        };
        if let Some(reason) = stop {
            self.rush_entry.interrupt(reason);
            return self.suspend(out, reason);
        }
        let entry = self.rush_entry.observe(scene, &out, rush_study);
        if let Some(control) = self.flight.collecting(scene, out) {
            return control;
        }
        self.flight.observe_visibility(scene, &out);
        self.flight.observe_shot(scene, &self.recent, &mut out);
        // Expiry precedes both the full-pose and occluded latch paths.
        if self.flight.pending_expired(&self.recent) {
            return self.flight.release(out, State::Falling, "hook-timeout");
        }
        if out.rush && !self.flight.airborne && (route::rush_runner(&frame) || entry.is_some()) {
            return self.rush_approach(scene, out, entry, rush_study);
        }
        if let Some(d) = self.blink.recover(scene, out, &mut self.flight) {
            return d;
        }
        match (frame.face, frame.feet) {
            (Some((_, y)), Some(_)) => self.flight.update(scene, &self.recent, out, y),
            _ => self.recover_pose(scene, out, estimate),
        }
    }

    /// Measure the original scene before the history adds any missing hazards.
    fn observe(
        &mut self,
        scene: &Scene,
        observed: u64,
        focused: bool,
        stale: bool,
        timing: Option<crate::physics::Timing>,
    ) -> (Decision, history::Estimate) {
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
        let mut evidence = if self.policy.active()
            && !stale
            && frame.active
            && scene.overflow == 0
            && scene.total_score < 0
        {
            let sigma = self.scroll.residual(frame.motion.speed.unwrap_or(0.));
            let estimate_motion = self.online.as_ref().is_some_and(|m| m.base.schema >= 15);
            self.belief.observe(
                scene,
                &mut frame,
                &self.flight,
                sigma,
                self.policy,
                estimate_motion,
            )
        } else {
            belief::Estimate::default()
        };
        if let Some(estimator) = &mut self.online {
            if evidence.policy.active()
                && (scene.find(FLOOR).is_some() || scene.find(GAP).is_some())
            {
                let mut learned = estimator.observe(frame, &evidence, scene.rush > 0);
                if let Some(fit) = &estimator.base.shots
                    && scene.rush < 0
                {
                    let timing = timing.map(|t| crate::physics::Timing {
                        progress: evidence.progress,
                        ..t
                    });
                    learned.transfer = Some(fit.transfer(learned.speed, timing, learned.schema));
                    if learned.schema >= 16 {
                        learned.grapple = Some(fit.grapple(learned.speed, timing));
                    }
                }
                evidence.learned = Some(learned);
            } else {
                estimator.reset();
            }
        }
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
        let out = Decision {
            rush_face: false,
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
            flight: Default::default(),
            deadline: None,
            timing_us: [0; 3],
            recovery: Default::default(),
        };
        (out, estimate)
    }

    /// Retain the three measured frames used for hook and takeoff checks.
    fn remember(&mut self, out: &Decision) {
        let frame = out.frame;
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
    }

    fn rush_approach(
        &mut self,
        scene: &Scene,
        mut out: Decision,
        entry: Option<&'static str>,
        study: rush::Study,
    ) -> Decision {
        let frame = out.frame;
        if let Some((Action::Jump, start)) = self.flight.held {
            return self.flight.jump_tap(out, start);
        }
        if self.flight.launch.is_some_and(|t| frame.t - t > 0.20) {
            return self.suspend(out, "no-takeoff");
        }
        let ordinary = route::rush_takeoff(scene, &self.recent, out.anchor);
        if !self.rush_jumped
            && self.flight.launch.is_none()
            // A Rush lane jump takes about six gauge points to
            // reach the first grapple. Reserve time for the hook.
            && (!self.policy.tracking || scene.rush >= 9)
            && (!study.guard || self.rush_entry.ready(&self.flight, &out))
            && (ordinary || entry.is_some())
            && planner::jump(scene,&mut out,true)
        {
            self.rush_jumped = true;
            self.rush_entry.dispatched();
            let why = if ordinary {
                "rush-lane"
            } else {
                entry.expect("entry cue")
            };
            return self.flight.press(out, Action::Jump, why);
        }
        let state = if self.flight.launch.is_some() {
            State::Jumping
        } else if frame.grounded() {
            State::Running
        } else {
            State::Suspended
        };
        out.set(state, Action::Wait, "rush-approach")
    }

    /// Confirmed holds, released coasts and pending shots are exclusive.
    fn recover_pose(
        &mut self,
        scene: &Scene,
        mut out: Decision,
        estimate: history::Estimate,
    ) -> Decision {
        let frame = out.frame;
        let evidence = out.evidence;
        if self.flight.swing.is_some() {
            return self.recover_swing(scene, out, estimate);
        }
        if let Some(d) = self.flight.partial_grapple(scene, &mut out) {
            return d;
        }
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
        if !self.flight.tracks_shot()
            && evidence.policy.tracking
            && self.flight.healing_transfer
            && evidence.projectile
            && let Some((Action::Transfer, start)) = self.flight.held
            && frame.hook.is_some()
        {
            out.comparison = planner::window::projectile(scene, frame, evidence, frame.t - start);
            if out.comparison.advance
                && self.flight.airborne
                && Flight::healing_trace(scene, &self.recent).is_some()
            {
                return out.set(State::Grappling, Action::Hold, "pending-transfer");
            }
        }
        match self.flight.pending_shot(scene, &self.recent) {
            Some(Pending::Hold(reason)) => return out.set(State::Grappling, Action::Hold, reason),
            Some(Pending::Caught) => {
                self.flight.latch(frame, out.rush);
                return self.recover_swing(scene, out, estimate);
            }
            None if self.flight.tracks_shot() => return self.missing_pose(out),
            None => {}
        }
        // Finish an owned tap through a short flash. A rising measured
        // face, foot or cross is required. Never synthesize a launch.
        if let (Some(m), Some((Action::Jump, start))) = (evidence.learned, self.flight.held)
            && frame.hook.is_none()
            && scene.hp > 0
            && !out.rush
            && frame.t - start <= (m.profile.tap_visibility_us + m.repeat_us as f64) * 1e-6
            && (frame.healing_y.is_some() || evidence.blink)
        {
            let prev = self.recent[1];
            let rising = frame.face.zip(prev.face).is_some_and(|(a, b)| a.1 < b.1)
                || frame.feet.zip(prev.feet).is_some_and(|(a, b)| a.1 < b.1)
                || frame.healing_y.zip(prev.healing_y).is_some_and(|(a, b)| {
                    a < b && f64::from(a.abs_diff(b)) <= m.profile.cross_step
                });
            let rising_face = evidence.blink
                && frame.face.is_some_and(|(_, y)| y < 525)
                && !self.flight.laser_jump;
            if rising
                || rising_face
                || ((self.flight.airborne || evidence.blink)
                    && evidence.progress == Some(0)
                    && m.recent(frame.t - prev.t))
            {
                return self.flight.jump_tap(out, start);
            }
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
        if let Some(y) = self.flight.pending_height(scene, &self.recent) {
            return self.flight.update(scene, &self.recent, out, y);
        }
        self.missing_pose(out)
    }

    fn recover_swing(
        &mut self,
        scene: &Scene,
        out: Decision,
        estimate: history::Estimate,
    ) -> Decision {
        let next = if self.flight.held.is_some() {
            self.flight.reconcile(scene, &self.recent, out, estimate)
        } else {
            self.flight.coast_hidden(scene, &self.recent, out, estimate)
        };
        next.unwrap_or_else(|| {
            let mut out = out;
            if out.evidence.learned.is_some_and(|m| m.schema >= 7) && self.flight.held.is_some() {
                let support = out.evidence.support;
                out.recovery = flight::RecoveryTrace {
                    reason: match support.hook {
                        belief::Visibility::Contradiction => "hook-contradiction",
                        belief::Visibility::Exited if !support.overlap => "no-paired-support",
                        belief::Visibility::Repeated => "repeat-expired",
                        _ => "insufficient-swing-evidence",
                    },
                    age: self.flight.held.map(|(_, t)| out.frame.t - t),
                    remaining: self.flight.deadline(&out).map(|t| t - out.frame.t),
                    support_age: Some(support.hook_age.min(support.cross_age))
                        .filter(|a| a.is_finite()),
                };
            }
            self.missing_pose(out)
        })
    }

    fn missing_pose(&mut self, out: Decision) -> Decision {
        if out.evidence.learned.is_some_and(|m| m.schema >= 8) {
            // A visibility change cannot clear the launch, cooldown or
            // spent shot. Stop input independently from motion tracking.
            return self.flight.lose_sight(out);
        }
        self.suspend(out, "lost-player")
    }

    fn suspend(&mut self, mut out: Decision, reason: &'static str) -> Decision {
        if self.flight.held.is_some() {
            out.action = Action::Release;
        }
        self.flight = Flight::default();
        // Damage flashes hide Ade while terrain keeps moving. Scroll
        // expires old samples itself. Require a fresh pose after every loss.
        if reason != "lost-player" {
            self.gauge = gauge::Gauge::default();
            if let Some(estimator) = &mut self.online {
                estimator.reset();
            }
            self.scroll = Scroll::default();
            self.belief = belief::Belief::default();
            self.history = history::History::default();
            self.still = 0;
        }
        self.recent = [Frame::default(); 3];
        out.reason = reason;
        out
    }
}
