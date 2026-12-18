//! Causal Space policy shared by replay, live preview and live control.
//! Recorded key transitions are never inputs to this module.
mod route;

#[cfg(test)]
#[path = "../../tests/unit/control.rs"]
mod tests;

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
    prediction: Option<(f64, f64)>,
    highest: i32,
}

impl Swing {
    fn hold_time(&self, start: f64, rush: bool) -> f64 {
        // Median release-to-contact was 462 ms. Bound the hold even
        // when the hook was outside the calibrated range.
        if rush {
            0.455
        } else {
            self.prediction.map_or(0.640, |(dt, _)| {
                (self.confirmed - start + dt - 0.462).clamp(0.45, 0.82)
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
        };
        self.recent.rotate_left(1);
        self.recent[2] = frame;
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
        } else if frame.face.is_none() || frame.feet.is_none() {
            // Effects can hide Ade while the latched hook remains visible.
            // Continue only an existing hold with fresh positive evidence.
            if let (Some(swing), Some((Action::Grapple | Action::Transfer, start))) =
                (&self.flight.swing, self.flight.held)
                && frame.t - swing.confirmed <= 0.350
                && frame.t - start < swing.hold_time(start, out.rush)
                && physics::tracking_hook(&self.recent)
            {
                return out.set(State::Grappling, Action::Hold, "tracking-hook");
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
        self.flight.update(scene, &self.recent, out)
    }
}

impl Flight {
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

    fn update(&mut self, scene: &Scene, recent: &[Frame; 3], mut out: Decision) -> Decision {
        let f = out.frame;
        let now = f.t;
        let face = f.face.unwrap().1;
        let feet = f.feet.unwrap().1;
        let grounded = recent.iter().all(|r| r.grounded() && r.hook.is_none());
        let speed = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v));
        if grounded && self.airborne {
            let held = self.held.is_some();
            *self = Self::default();
            if held {
                return self.release(out, State::Running, "landed");
            }
        }
        if !self.airborne && (feet < 565 || face < 510) {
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
            self.airborne = true;
            let prediction = speed.and_then(|v| physics::landing(v, Some(f.hook.unwrap().0)));
            self.swing = Some(Swing {
                confirmed: now,
                prediction,
                highest: face,
            });
            self.attempted = false;
        }

        if let Some(swing) = &mut self.swing {
            swing.highest = swing.highest.min(face);
        }
        let estimate = speed.and_then(|v| {
            let (remaining, margin) = if let Some(s) = &self.swing {
                let (duration, margin) = s.prediction?;
                (s.confirmed + duration - now, margin)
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
                if held >= 0.100 {
                    return self.release(out, State::Jumping, "tap-complete");
                }
                return out.set(State::Jumping, Action::Hold, "jump-tap");
            }
            if let Some(swing) = &self.swing {
                if held >= swing.hold_time(start, out.rush) {
                    return self.release(out, State::Releasing, "swing-release");
                }
                return out.set(State::Grappling, Action::Hold, "attached");
            }
            // If the hook is already on the lamp row, allow up to three
            // more ticks to collect the full confirmation window.
            let settling = recent[1..].iter().all(|r| {
                r.hook
                    .is_some_and(|(x, y)| x >= 330 && y.abs_diff(288) <= 2)
            });
            if held >= 0.260 || (held >= 0.210 && !settling) {
                return self.release(out, State::Falling, "hook-timeout");
            }
            return out.set(State::Grappling, Action::Hold, "await-hook");
        }

        let ready = self.released.is_none_or(|t| now - t >= 0.060);
        if grounded && self.launch.is_none() {
            let Some(v) = speed else {
                return out.set(State::Running, Action::Wait, "measure-speed");
            };
            if ready && let Some(why) = takeoff(scene, v, estimate, out.anchor, out.rush) {
                return self.press(out, Action::Jump, why);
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
            let descending = swing.highest <= 305 && face >= swing.highest + 40;
            if can_fire
                && descending
                && out
                    .anchor
                    .zip(speed)
                    .is_some_and(|(x, v)| transfer_ready(x, face, v))
            {
                return self.press(out, Action::Transfer, "next-chandelier");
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
        // A distant shot needs a lower launch. Hooks passed above the
        // lamp at (anchor X, face Y) = (609, 417) and (684, 452) live.
        // Widen the window on descent, within the measured jump deadline.
        let (reach, lowest) = if elapsed >= 0.380 && face >= 458 {
            (700, 475)
        } else if elapsed >= 0.380 && face >= 440 {
            (660, 465)
        } else if elapsed >= 0.305 && face >= 428 {
            (610, 465)
        } else if elapsed >= 0.305 {
            (580, 465)
        } else {
            (520, 465)
        };
        // The earliest observed second press was at 197 ms. At high
        // speed the anchor may cross the near limit within one callback.
        // Allow the measured 28 ms timing jitter only in that case.
        let closing = out
            .anchor
            .zip(speed)
            .is_some_and(|(x, v)| f64::from(x) - v * 0.028 <= 397.0);
        if can_fire
            && (0.169..=0.425).contains(&elapsed)
            && (elapsed >= 0.197 || closing)
            && (395..=lowest).contains(&face)
            && out.anchor.is_some_and(|x| (397..=reach).contains(&x))
        {
            return self.press(out, Action::Grapple, "chandelier");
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
