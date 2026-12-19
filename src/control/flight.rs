//! Flight state and action selection shared by live play and replay.
mod grapple;
mod healing;
mod swing;

use super::route::{project, takeoff, transfer_ready};
use super::{Action, Decision, State, belief, planner, route};
use crate::physics::{self, Frame};
use crate::vision::{
    Scene,
    kind::{GAP, LASER, OBSTACLE},
};

const HEALING_TRACE_SECONDS: f64 = 0.080;

/// Observations and fitted motion since one confirmed attachment.
pub(super) struct Swing {
    pub(super) confirmed: f64,
    // A latch outside the calibration range is still an observation.
    // Do not use an extrapolated landing for it.
    pub(super) prediction: Option<(physics::Prediction, f64)>,
    // A transfer can latch while a pickup effect covers the entire pose.
    pub(super) highest: Option<i32>,
    // A heal can start long after the hook has scrolled off the left edge.
    pub(super) hook_at_edge: bool,
    pub(super) following_heal: bool,
    // Last distinct pose measured together with its healing crosses.
    overlap: Option<Frame>,
    during_rush: bool,
    pub(super) descent: [Frame; 3],
}

/// Logical actions only. The live session owns keyboard dispatch.
#[derive(Default)]
pub(super) struct Flight {
    pub(super) evidence: belief::Estimate,
    // Keep the reference time used to fit the swing, even when we
    // must wait another tick for a distinct confirmation measurement.
    pub(super) fit_sample: Option<Frame>,
    pub(super) launch: Option<f64>,
    pub(super) jump_pressed: Option<f64>,
    pub(super) gap_blink: bool,
    pub(super) rising_face: Option<Frame>,
    pub(super) laser_jump: bool,
    pub(super) airborne: bool,
    pub(super) swing: Option<Swing>,
    pub(super) attempted: bool,
    pub(super) healing_transfer: bool,
    pub(super) held: Option<(Action, f64)>,
    pub(super) released: Option<f64>,
}

impl Flight {
    pub(super) fn deadline(&self, decision: &Decision) -> Option<f64> {
        self.held.map(|(action, start)| {
            start
                + if action == Action::Jump {
                    0.1
                } else if let Some(s) = self.swing.as_ref() {
                    s.hold_time(start, decision.rush)
                } else if self.healing_transfer && !decision.frame.hook_in_range() {
                    0.135
                } else {
                    0.260
                }
        })
    }

    pub(super) fn press(&mut self, out: Decision, action: Action, why: &'static str) -> Decision {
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

    pub(super) fn release(&mut self, out: Decision, state: State, why: &'static str) -> Decision {
        self.held = None;
        self.released = Some(out.frame.t);
        out.set(state, Action::Release, why)
    }

    pub(super) fn jump_tap(&mut self, out: Decision, start: f64) -> Decision {
        if out.frame.t - start >= 0.100 {
            self.release(out, State::Jumping, "tap-complete")
        } else {
            out.set(State::Jumping, Action::Hold, "jump-tap")
        }
    }

    pub(super) fn update(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut out: Decision,
        tracked_y: i32,
    ) -> Decision {
        let f = out.frame;
        let now = f.t;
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
            return self.continue_hold(scene, recent, out, speed, action, start);
        }

        let ready = self.ready(now);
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

        self.airborne_action(scene, recent, out, tracked_y, new_pose, speed)
    }

    fn ready(&self, now: f64) -> bool {
        self.released.is_none_or(|t| now - t >= 0.060)
    }

    fn continue_hold(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut out: Decision,
        speed: Option<f64>,
        action: Action,
        start: f64,
    ) -> Decision {
        let now = out.frame.t;
        let healing = out.frame.face.is_none() || out.frame.feet.is_none();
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
        out.set(State::Grappling, Action::Hold, "await-hook")
    }

    fn airborne_action(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut out: Decision,
        tracked_y: i32,
        new_pose: bool,
        speed: Option<f64>,
    ) -> Decision {
        let f = out.frame;
        let now = f.t;
        let healing = f.face.is_none() || f.feet.is_none();
        let clear = out.landing.is_some_and(|(_, clear)| clear);
        let elapsed = now - self.launch.unwrap_or(now);
        let ready = self.ready(now);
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
