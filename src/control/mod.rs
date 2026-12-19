//! Causal Space policy shared by replay, live preview and live control.
//! Recorded key transitions are never inputs to this module.
mod planner;
mod route;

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
    // Only a tracked exit at the left boundary can start recovery.
    following_heal: bool,
    during_rush: bool,
    descent: [Frame; 3],
}

impl Swing {
    // A repeated capture provides no new velocity measurement. Keep the
    // original time of each pose. Hook confirmation and stop checks still
    // consume every callback through Controller::recent.
    fn observe(&mut self, frame: Frame, rush: bool) -> bool {
        self.during_rush |= rush;
        let last = self.descent[2];
        if frame.face.is_none()
            || frame.feet.is_none()
            || frame.hook.is_some()
            || frame.anchor.is_none()
        {
            self.descent = [Frame::default(); 3];
            return false;
        }
        if last.face == frame.face && last.anchor == frame.anchor {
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
                (self.confirmed - start + p.seconds - 0.462).clamp(0.45, 0.82)
            })
        }
    }
}

#[derive(Default)]
struct Flight {
    launch: Option<f64>,
    airborne: bool,
    swing: Option<Swing>,
    attempted: bool,
    held: Option<(Action, f64)>,
    released: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Controller {
    scroll: Scroll,
    previous: Option<(u64, u64)>,
    recent: [Frame; 3],
    flight: Flight,
    still: usize,
    rush_jumped: bool,
}

pub(crate) fn fresh(capture: u64, now: u64) -> bool {
    // SystemRelativeTime can lead the callback QPC clock slightly.
    capture.abs_diff(now) <= STALE_US
}

impl Controller {
    pub fn step(&mut self, scene: &Scene, capture: u64, observed: u64, focused: bool) -> Decision {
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
        let frame = Frame::new(scene, observed as f64 * 1e-6, focused, &mut self.scroll);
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
            shield: scene.find(BUBBLE).is_some(),
            magnet_visible: scene.find(MAGNET).is_some(),
            anchor: next_anchor(scene),
            landing: None,
            plan: None,
        };
        self.recent.rotate_left(1);
        self.recent[2] = frame;
        // Two lamps can be visible at once. During descent, measure the
        // one ahead of Ade, even while the old lamp is still leaving.
        // After a close shot keep tracking its lamp past firing range.
        if frame.hook.is_none() && out.anchor.is_some() {
            self.recent[2].anchor = out.anchor;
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
        } else if frame.face.is_none() || frame.feet.is_none() {
            // The takeoff flash can cover both markers for a few ticks.
            // Only complete an existing tap, with the same 100 ms bound.
            if self.rush_jumped
                && let Some((Action::Jump, start)) = self.flight.held
                && frame.support.is_some_and(|(l, r)| l <= 220 && r >= 740)
                && route::rush_lane(scene)
            {
                return self.flight.jump_tap(out, start);
            }
            if let Some(reason) = self.flight.occluded_hold(scene, &self.recent) {
                return out.set(State::Grappling, Action::Hold, reason);
            }
            if self.flight.airborne
                && !self.flight.attempted
                && self.flight.swing.is_none()
                && (self.flight.released.is_some()
                    || matches!(self.flight.held, Some((Action::Jump, _))))
                && self.flight.launch.is_some_and(|t| frame.t - t <= 0.200)
                && frame.hook.is_none()
                && let Some(y) = route::blink_ascent(scene, &self.recent)
            {
                // Takeoff was observed before the trail hid the shoes.
                // End the tap now to leave time for the Space-up interval.
                if matches!(self.flight.held, Some((Action::Jump, _))) {
                    return self.flight.release(out, State::Jumping, "blink-takeoff");
                }
                return self.flight.update(scene, &self.recent, out, y);
            }
            if let Some(y) = self.flight.healing_height(scene, &self.recent) {
                return self.flight.update(scene, &self.recent, out, y);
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
    fn latch(&mut self, f: Frame) {
        self.airborne = true;
        self.swing = Some(Swing {
            confirmed: f.t,
            prediction: f
                .hook
                .zip(f.motion.speed)
                .and_then(|((x, _), v)| physics::trajectory(v, Some(x))),
            highest: f.face.map(|p| p.1),
            following_heal: false,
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
            && f.t - a.t <= 0.080
            && first.abs_diff(prev) <= 55
            && prev.abs_diff(y) <= 55
            && (400.0..=1150.0).contains(&f.motion.speed?))
        .then_some([first, prev, y])
    }

    // The flash can hide the pose before the first hook pixel arrives.
    // Bridge input latency only with a moving lamp and a measured marker.
    // Beyond that require the hook on the lamp row. The normal three
    // observations are still needed to latch.
    fn pending_grapple(scene: &Scene, recent: &[Frame; 3], held: f64) -> bool {
        let [_, b, f] = *recent;
        let (Some(prev), Some(x)) = (b.anchor, f.anchor) else {
            return false;
        };
        if held > 0.135
            || !(1..=55).contains(&(prev - x))
            || (Self::healing_trace(scene, recent).is_none()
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
            let attached = physics::attached(recent);
            if action == Action::Grapple && !attached && Self::pending_grapple(scene, recent, held)
            {
                return Some("pending-grapple");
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
        let swing = self.swing.as_ref()?;
        (f.t - swing.confirmed <= 0.350
            && held < swing.hold_time(start, scene.rush > 0)
            && physics::tracking_hook(recent))
        .then_some("tracking-hook")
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
            let ((x0, y0), (x1, y1)) = (a.hook?, b.hook?);
            // The hook is clipped at x=209. Its last center is usually
            // around 224. Reject a mid-screen loss or a falling player.
            if x1 > 240
                || !(1..=55).contains(&(x0 - x1))
                || y0.abs_diff(288) > 2
                || y1.abs_diff(288) > 2
                || first - y < 5
                || prev < y
            {
                return None;
            }
            swing.following_heal = true;
        }
        Some(y)
    }

    fn press(&mut self, out: Decision, action: Action, why: &'static str) -> Decision {
        self.held = Some((action, out.frame.t));
        if action == Action::Jump {
            self.launch = Some(out.frame.t);
            out.set(State::Jumping, action, why)
        } else {
            self.attempted = true;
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
        if (self.airborne || f.support.is_none())
            && self.swing.is_none()
            && physics::attached(recent)
        {
            self.latch(f);
        }

        let new_pose = self.swing.as_mut().is_some_and(|swing| {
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
        let can_fire =
            ready && !self.attempted && f.hook.is_none() && speed.is_some() && (out.rush || !clear);
        if let Some(swing) = &self.swing {
            let descending = swing
                .highest
                .is_some_and(|y| y <= 305 && tracked_y >= y + 40);
            // The last Rush lamp can outlive the gauge. A swing outside
            // the fitted range has no landing estimate even on flat floor.
            let exiting_rush = swing.during_rush
                && scene.rush == 0
                && f.support.is_some_and(|(l, r)| l <= 220 && r >= 740)
                && !scene
                    .objects()
                    .iter()
                    .any(|m| matches!(m.kind, GAP | LASER | OBSTACLE));
            if can_fire
                && descending
                && !exiting_rush
                && (!healing || route::healing_descent(scene, recent, out.anchor))
                && let Some((x, v)) = out.anchor.zip(speed)
            {
                let aligned = transfer_ready(x, tracked_y, v);
                let closing = new_pose
                    && (planner::closing_transfer(scene, recent, x, v)
                        || planner::closing_transfer(scene, &swing.descent, x, v));
                let shot = (aligned || closing).then_some(Action::Transfer);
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
