//! Flight state and action selection shared by live play and replay.
mod collection;
mod continuity;
mod grapple;
mod shot;
mod visibility;
pub(crate) use shot::RecoveryTrace;
mod healing;
mod landmarks;
mod swing;

use continuity::SwingEvidence;
pub(super) use grapple::Pending;
pub(super) use healing::Bridge;
pub(super) use swing::{MAX_SWING_HOLD, RUSH_HOLD};

use super::route::{takeoff, transfer_ready};
use super::{Action, Decision, State, belief, planner, route};
use crate::physics::{self, Frame};
use crate::vision::{
    Scene,
    kind::{GAP, LASER, OBSTACLE},
};

const HEALING_TRACE_SECONDS: f64 = 0.080;

/// Observations and fitted motion since one confirmed attachment.
#[cfg_attr(test, derive(Clone))]
pub(super) struct Swing {
    // Actual confirmation can follow the first sample used by the fit.
    latched_at: f64,
    owned: bool,
    release_by: Option<f64>,
    marker_support: Option<f64>,
    handoff: Option<continuity::MarkerTrack>,
    rise: Option<continuity::MeasuredRise>,
    pub(super) fit_time: f64,
    phase: landmarks::Phase,
    landmarks: landmarks::History,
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
    sight: visibility::Sight,
}

/// Logical actions only. The live session owns keyboard dispatch.
#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Flight {
    // Observation times identify a flight and an owned shot across
    // visibility changes. Keep the old fitted arc during a transfer.
    pub(super) shot: Option<(f64, Option<u32>)>,
    pub(super) incoming: Option<(f64, physics::Prediction)>,
    pub(super) evidence: belief::Estimate,
    pub(super) last_body: Option<Frame>,
    pub(super) last_motion: Option<f64>,
    pub(super) unseen_jump: f64,
    // Keep the reference time used to fit the swing, even when we
    // must wait another tick for a distinct confirmation measurement.
    pub(super) fit_sample: Option<Frame>,
    pub(super) launch: Option<f64>,
    pub(super) jump_pressed: Option<f64>,
    // A deferred high pass keeps its measured target identity through
    // repeats. Re-evaluate on the next distinct pose, never queue a key.
    pub(super) deferred: Option<(u32, f64)>,
    pub(super) gap_blink: bool,
    pub(super) rising_face: Option<Frame>,
    pub(super) laser_jump: bool,
    pub(super) airborne: bool,
    pub(super) swing: Option<Swing>,
    pub(super) attempted: bool,
    pub(super) healing_transfer: bool,
    pub(super) pending: Option<shot::Progress>,
    pub(super) held: Option<(Action, f64)>,
    pub(super) collection_hold: Option<f64>,
    pub(super) released: Option<f64>,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Trace {
    pub launch: Option<f64>,
    pub shot: Option<(f64, Option<u32>)>,
    pub latched: Option<f64>,
    pub fit: Option<f64>,
    pub release_by: Option<f64>,
    pub released: Option<f64>,
}

impl Flight {
    pub(super) fn trace(&self) -> Trace {
        let swing = self.swing.as_ref();
        Trace {
            launch: self.launch,
            shot: self.shot,
            latched: swing.map(|s| s.latched_at),
            fit: swing.and_then(|s| s.prediction.map(|_| s.fit_time)),
            release_by: swing.and_then(|s| s.release_by),
            released: self.released,
        }
    }

    pub(super) fn deadline(&self, decision: &Decision) -> Option<f64> {
        self.held.map(|(action, start)| {
            start
                + if action == Action::Jump {
                    0.1
                } else if action == Action::Collect {
                    self.collection_hold.unwrap_or(physics::collection::HOLD)
                } else if let Some(s) = self.swing.as_ref() {
                    s.hold_time(start, decision.rush)
                } else if self.healing_transfer && !decision.frame.hook_in_range() {
                    // Preserve the approach deadline in diagnostics. It
                    // is separate from the hard limit for settlement.
                    0.135
                } else if let Some(s) = self.pending {
                    s.limit
                } else {
                    0.260
                }
        })
    }

    pub(super) fn press(&mut self, out: Decision, action: Action, why: &'static str) -> Decision {
        self.held = Some((action, out.frame.t));
        self.pending = shot::Progress::launch(&out, action);
        self.healing_transfer =
            action == Action::Transfer && (out.frame.face.is_none() || out.frame.feet.is_none());
        if action == Action::Jump {
            self.unseen_jump = 0.;
            self.jump_pressed = Some(out.frame.t);
            self.gap_blink =
                self.evidence.policy.tracking && self.evidence.blink && why == "gap-route";
            self.rising_face = None;
            self.laser_jump = why == "laser-route";
            self.launch = Some(out.frame.t);
            out.set(State::Jumping, action, why)
        } else {
            self.attempted = true;
            self.shot = Some((out.frame.t, out.evidence.target));
            self.incoming = self
                .swing
                .as_ref()
                .and_then(|s| s.prediction.map(|(p, _)| (s.fit_time, p)));
            self.fit_sample = None;
            self.swing = None;
            out.set(State::Grappling, action, why)
        }
    }

    pub(super) fn release(&mut self, out: Decision, state: State, why: &'static str) -> Decision {
        self.held = None;
        self.collection_hold = None;
        self.pending = None;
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

    fn record_motion(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        out: &mut Decision,
        tracked_y: i32,
    ) -> (bool, Option<route::Landing>) {
        let f = out.frame;
        let now = f.t;
        let speed = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v));
        let new_pose = self.swing.as_mut().is_some_and(|swing| {
            if let Some((x, _)) = f.hook {
                swing.hook_at_edge = x <= 240 && physics::tracking_hook(recent);
            }
            swing.highest = Some(swing.highest.map_or(tracked_y, |y| y.min(tracked_y)));
            swing.observe(recent[2], out.rush)
        });
        let estimate = speed.and_then(|v| {
            let (flight, elapsed) = if let Some(s) = &self.swing {
                let (curve, margin_s) = s.prediction?;
                (
                    physics::forecast::Flight { curve, margin_s },
                    now - s.fit_time,
                )
            } else {
                (
                    physics::forecast::Flight::ground_route(v).ok()?,
                    now - self.launch.unwrap_or(now),
                )
            };
            let contact = flight.contact(elapsed, v)?;
            Some(route::project_contact(scene, v, contact))
        });
        out.landing = estimate.map(|l| (l.x, l.clear));

        (new_pose, estimate)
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
        let grounded = out.evidence.landing_confirmed(recent);
        let speed = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v));
        if grounded
            && (self.airborne
                || (self.attempted && out.evidence.learned.is_some_and(|m| m.schema >= 8)))
        {
            let held = self.held.is_some();
            let recent_up = self
                .released
                .filter(|_| out.evidence.learned.is_some_and(|m| m.schema >= 8));
            *self = Self::default();
            self.released = recent_up;
            if held {
                return self.release(out, State::Running, "landed");
            }
        }
        if !self.airborne && out.evidence.takeoff_observed(f, tracked_y) {
            // Reconcile against the visible takeoff, including manual
            // jumps that happened before or after our proposed tap.
            self.launch = Some(now - 0.045);
            self.airborne = true;
        }
        // After an occlusion a low latch can reappear at floor height over
        // a gap. Three settled hook samples restore the swing, never a hold.
        if (self.airborne || f.support.is_none())
            && self.swing.is_none()
            && self.attached(recent)
            && (out.evidence.learned.is_none_or(|m| m.schema < 8)
                || self
                    .held
                    .is_some_and(|(a, _)| matches!(a, Action::Grapple | Action::Transfer)))
        {
            self.latch(f, out.rush);
        }

        let (new_pose, estimate) = self.record_motion(scene, recent, &mut out, tracked_y);
        if let Some((action, start)) = self.held {
            if action == Action::Jump {
                return self.jump_tap(out, start);
            }
            if let Some(decision) =
                self.continue_swing(scene, recent, out, start, Some(SwingEvidence::Pose))
            {
                return decision;
            }
            if Self::hook_timeout(now - start, recent) {
                return self.release(out, State::Falling, "hook-timeout");
            }
            return out.set(State::Grappling, Action::Hold, "await-hook");
        }

        let ready = self.ready(now);
        // During a damage blink the first two distinct supported poses
        // can already consume the remaining takeoff lead. This cannot
        // ground a flight or start a tap from a predicted hazard.
        let urgent_beam = out.evidence.learned.is_some_and(|m| {
            let Some(fit) = m.profile.measured else {
                return false;
            };
            let lead = m.speed * (m.profile.tap_visibility_us + f64::from(m.interval_us)) * 1e-6;
            !self.airborne
                && out.evidence.blink
                && !out.rush
                && !out.shield
                && estimate.is_some_and(|l| !l.clear)
                && out.anchor.is_some()
                && out.evidence.direct_contact(f)
                && recent[1].grounded()
                && !recent[0].grounded()
                && f.hook.is_none()
                && recent[1].hook.is_none()
                && out.evidence.progress.is_some_and(|k| k > 0)
                && f.support == recent[1].support
                && scene.find(GAP).is_none()
                && scene.objects().iter().any(|m| {
                    m.kind == LASER
                        && m.quality > 0
                        && m.left > physics::ROOT_X
                        && f64::from(m.left - physics::ROOT_X) <= lead + fit.hazard_lead[0]
                })
        });
        let retained = out.evidence.motion.is_some_and(|m| m.retained());
        if (grounded || retained || urgent_beam) && self.launch.is_none() {
            let Some(v) = speed else {
                return out.set(State::Running, Action::Wait, "measure-speed");
            };
            if ready {
                let cue = takeoff(scene, v, estimate, out.anchor, out.rush);
                // A carried stance can rescue a measured, approaching
                // edge. Other routes still require direct contact.
                if retained
                    && (out.rush
                        || scene.hp <= 0
                        || !matches!(out.evidence.progress, Some(1..))
                        || !matches!(cue, Some("gap" | "gap-route"))
                        || !scene.objects().iter().any(|mark| {
                            mark.kind == GAP
                                && mark.quality > 0
                                && f.support
                                    .is_some_and(|(_, lip)| mark.left.abs_diff(lip) <= 5)
                        }))
                {
                    return out.set(State::Running, Action::Wait, "approach");
                }
                out.plan = planner::ground(scene, out, v);
                let prior = out.plan.map_or(cue.is_some(), |p| p.now() == Action::Jump);
                if planner::jump(scene, &mut out, prior) {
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
                } else if out.evidence.direct_contact(f) {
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

    pub(super) fn ready(&self, now: f64) -> bool {
        self.released.is_none_or(|t| now - t >= 0.060)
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
        let compare = out.evidence.learned.is_some_and(|m| m.schema >= 3);
        let can_fire = ready
            && !self.attempted
            && f.hook.is_none()
            && speed.is_some()
            && (compare || out.rush || !clear)
            && !exiting_rush;
        if let Some(swing) = &self.swing {
            let observed_apex = swing
                .highest
                .is_some_and(|y| y <= 305 && tracked_y >= y + 40);
            let released = swing.owned && self.released.is_some_and(|t| t >= swing.latched_at);
            if can_fire
                && released
                && clear
                && !healing
                && out.anchor.is_none()
                && let Some(reward) = self.collection_reward(scene, &out, swing, recent[1].face)
            {
                out.comparison.collection = Some(reward);
                if reward.fire {
                    return self.start_collection(out);
                }
            }
            let descent = out
                .evidence
                .learned
                .filter(|m| {
                    m.schema >= 7
                        && released
                        && new_pose
                        && !healing
                        && !out.rush
                        && scene.rush < 0
                        && scene.hp > 0
                        && out.evidence.target.is_some()
                        && !out.evidence.ambiguous
                        && out.evidence.target_samples >= 2
                        && matches!(out.evidence.progress, Some(1..))
                })
                .and_then(|m| {
                    physics::descent::measure(
                        &swing.descent,
                        m,
                        out.evidence.spread,
                        swing.prediction.map(|(p, _)| (p, now - swing.fit_time)),
                    )
                });
            let descending = observed_apex || descent.is_some();
            if can_fire
                && descending
                && let Some((x, v)) = out.anchor.zip(speed)
            {
                let mixed = healing
                    && released
                    && out.evidence.learned.is_some_and(|m| m.handoff.landmarks)
                    && swing.landmarks.marker_descent(scene, &out);
                let partial = (healing && released && out.evidence.policy.intercept)
                    .then(|| swing.landmarks.partial(scene, &out, recent))
                    .flatten();
                let basis = match (observed_apex, descent) {
                    (true, _) => "observed-apex",
                    (_, Some(p)) if p.curve => "curve-and-motion",
                    _ => "measured-motion",
                };
                let following = self.deferred.is_some_and(|(id, t)| {
                    out.evidence.target == Some(id) && now - t <= planner::window::MAX_POSE_AGE
                });
                let decision = planner::compare_shot(
                    &mut out,
                    Action::Transfer,
                    basis,
                    !observed_apex,
                    |out| {
                        // Offer the measured descent before the legacy angular and
                        // height tests. An unsupported future swing is not a veto.
                        let gap =
                            if new_pose && !healing && out.evidence.policy.intercept && released {
                                planner::window::rescue(
                                    scene,
                                    &swing.descent,
                                    *out,
                                    v,
                                    now - swing.fit_time,
                                    swing.prediction,
                                    following,
                                )
                            } else if let Some(pose) = partial {
                                planner::window::partial_rescue(
                                    scene,
                                    recent,
                                    *out,
                                    v,
                                    now - swing.fit_time,
                                    swing.prediction,
                                    pose,
                                )
                            } else {
                                Default::default()
                            };
                        let aligned = transfer_ready(x, tracked_y, v)
                            && (!healing
                                || mixed
                                || route::healing_descent(scene, recent, out.anchor)
                                || (new_pose
                                    && route::healing_descent(scene, &swing.descent, out.anchor)));
                        let closing = new_pose
                            && ((!healing && planner::closing_transfer(scene, recent, x, v))
                                || planner::closing_transfer(scene, &swing.descent, x, v));
                        // Consider a legal immediate shot before applying the
                        // nominal range gate. Waiting may skip the entire window.
                        out.comparison.gap = gap;
                        if new_pose && out.evidence.policy.active() {
                            out.comparison =
                                planner::window::evaluate(scene, &swing.descent, *out, x, v);
                        }
                        let advance = out.evidence.policy.timing && out.comparison.advance;
                        let choice = planner::rank::choose(
                            scene,
                            out,
                            Action::Transfer,
                            now - swing.fit_time,
                            planner::rank::Reference {
                                aligned,
                                closing,
                                advance,
                                marker: healing,
                            },
                        );
                        let extra = matches!(
                            choice,
                            Some(
                                "last-resort-transfer"
                                    | "intercept-transfer"
                                    | "marginal-transfer"
                                    | "risk-transfer"
                            )
                        );
                        if out
                            .evidence
                            .learned
                            .is_some_and(|m| m.profile.measured.is_some())
                        {
                            out.comparison.gap.fire =
                                choice.is_some() && out.comparison.rank.ranked;
                            if out.comparison.rank.ranked {
                                out.comparison.gap.reason = out.comparison.rank.choice;
                            }
                        }
                        if extra {
                            out.comparison.gap.selected = true;
                            out.comparison.reason = out.comparison.gap.reason;
                            out.comparison.advance = true;
                            out.comparison.now.lost = 1. - gap.now.possible;
                            out.comparison.wait.lost = 1. - gap.wait.possible;
                            if gap.risk.is_none() {
                                out.comparison.now.fatal = out.comparison.now.lost;
                                out.comparison.wait.fatal = out.comparison.wait.lost;
                            }
                            out.comparison.scenarios = 9;
                        }
                        let shot = choice.map(|_| Action::Transfer);
                        if swing.prediction.is_some() && !healing {
                            out.plan = planner::airborne(
                                scene,
                                *out,
                                v,
                                now - swing.fit_time,
                                swing.prediction,
                                shot,
                                None,
                            );
                        }
                        choice.filter(|_| out.plan.is_none_or(|p| p.now() == Action::Transfer))
                    },
                );
                if new_pose {
                    let rank = out.comparison.rank;
                    self.deferred = out
                        .evidence
                        .target
                        .filter(|_| {
                            decision.is_none()
                                && out.comparison.gap.physical
                                && (!out.comparison.gap.early || rank.reference.is_some())
                                && rank.ranked
                                && rank.choice == "risk-wait"
                        })
                        .map(|id| (id, now));
                }
                if let Some(why) = decision {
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
            if self.jump_pressed.is_some()
                && (self.unseen_jump == 0.
                    || (self.gap_blink
                        && out.evidence.learned.is_some_and(|m| m.rescue().recovery)))
            {
                out.comparison.grapple =
                    planner::window::grapple::assess(scene, recent, &mut out, elapsed);
            }
            let aligned = route::grapple_ready(x, tracked_y, v, elapsed, scene.rush > 0)
                && (self.unseen_jump == 0.
                    || route::grapple_ready(
                        x,
                        tracked_y,
                        v,
                        elapsed - self.unseen_jump,
                        scene.rush > 0,
                    ));
            let decision = self.choose_grapple(scene, &mut out, elapsed, v, aligned);
            if let Some(reason) = decision {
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
    fn choose_grapple(
        &self,
        scene: &Scene,
        out: &mut Decision,
        elapsed: f64,
        v: f64,
        aligned: bool,
    ) -> Option<&'static str> {
        let partial = out.comparison.grapple.is_some_and(|a| a.partial);
        planner::compare_shot(
            out,
            Action::Grapple,
            if partial { "face-only-jump" } else { "jump" },
            false,
            |out| {
                let choice = planner::rank::choose(
                    scene,
                    out,
                    Action::Grapple,
                    elapsed,
                    planner::rank::Reference {
                        aligned,
                        closing: false,
                        advance: false,
                        marker: out.frame.feet.is_none(),
                    },
                );
                out.plan = planner::airborne(
                    scene,
                    *out,
                    v,
                    elapsed,
                    None,
                    choice.map(|_| Action::Grapple),
                    None,
                );
                choice.filter(|_| out.plan.is_none_or(|p| p.now() == Action::Grapple))
            },
        )
    }

    // The recovery entry point only supplies an alternative pose source.
    // The same planner compares a fresh launch, WAIT and an expired gap.
    pub(super) fn partial_grapple(
        &mut self,
        scene: &Scene,
        out: &mut Decision,
    ) -> Option<Decision> {
        let m = out.evidence.learned?;
        let now = out.frame.t;
        let start = self.jump_pressed?;
        if !m.rescue().partial
            || !self.gap_blink
            || !self.airborne
            || self.held.is_some()
            || self.attempted
            || self.swing.is_some()
            || !self.ready(now)
            || !self.released.is_some_and(|r| r >= start)
        {
            return None;
        }
        let elapsed = now - start;
        let assessment = planner::window::grapple::partial(scene, out, elapsed)?;
        out.comparison.grapple = Some(assessment);
        if !m.rescue().recovery {
            return None;
        }
        out.comparison.gap.coast = route::Coast::FatalGap;
        let reason = self.choose_grapple(scene, out, elapsed, out.frame.motion.speed?, false);
        if let Some(why) = reason {
            return Some(self.press(*out, Action::Grapple, why));
        }
        Some(self.lose_sight(*out))
    }
}
