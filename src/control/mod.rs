//! Causal Space policy shared by replay, live preview and live control.
//! Recorded key transitions are never inputs to this module.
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
    // A transfer can latch while a pickup effect covers the entire pose.
    highest: Option<i32>,
    // Only a tracked exit at the left boundary can start recovery.
    following_heal: bool,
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
            if let Some(reason) = self.flight.occluded_hold(&self.recent, out.rush) {
                return out.set(State::Grappling, Action::Hold, reason);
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
                .and_then(|((x, _), v)| physics::landing(v, Some(x))),
            highest: f.face.map(|p| p.1),
            following_heal: false,
        });
        self.attempted = false;
    }

    fn hook_timeout(held: f64, recent: &[Frame; 3]) -> bool {
        // Two observations on the lamp row allow three more game ticks.
        let settling = recent[1..].iter().all(Frame::hook_in_range);
        held >= 0.260 || (held >= 0.210 && !settling)
    }

    // A healing flash may cover Ade at the instant the new hook arrives.
    // Only an existing transfer can wait for its first three observations.
    fn occluded_hold(&mut self, recent: &[Frame; 3], rush: bool) -> Option<&'static str> {
        let (action @ (Action::Grapple | Action::Transfer), start) = self.held? else {
            return None;
        };
        let [_, b, f] = *recent;
        let held = f.t - start;
        if self.swing.is_none() {
            if action != Action::Transfer || !self.airborne || Self::hook_timeout(held, recent) {
                return None;
            }
            let (x, y) = f.hook?;
            // Observed chandelier centers were -73 to +65 px from the hook.
            let lamp = f.anchor?;
            if y.abs_diff(288) > 2 || lamp.abs_diff(x) > 75 {
                return None;
            }
            let visible = |p: &Frame| p.face.is_some() && p.feet.is_some();
            if !visible(&b) {
                // While hidden, the hook and lamp must move left together.
                let dx = b.hook?.0 - x;
                if !(-2..=55).contains(&dx) || (b.anchor? - lamp).abs_diff(dx) > 5 {
                    return None;
                }
            }
            if physics::attached(recent) {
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
            && held < swing.hold_time(start, rush)
            && physics::tracking_hook(recent))
        .then_some("tracking-hook")
    }

    // The hook normally leaves the screen well before the top of a swing.
    // Follow the measured chocolate crosses only across a witnessed exit.
    fn healing_height(&mut self, scene: &Scene, recent: &[Frame; 3]) -> Option<i32> {
        let [a, b, f] = *recent;
        let (first, prev, y) = (a.healing_y?, b.healing_y?, f.healing_y?);
        if scene.hp <= 0
            || scene.rush > 0
            || !self.airborne
            || f.t - a.t > 0.080
            || first.abs_diff(prev) > 55
            || prev.abs_diff(y) > 55
            || !(400.0..=1150.0).contains(&f.motion.speed?)
        {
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
        let (duration, _) = swing.prediction?;
        if f.hook.is_some() || f.t - swing.confirmed >= duration {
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

        if let Some(swing) = &mut self.swing {
            swing.highest = Some(swing.highest.map_or(tracked_y, |y| y.min(tracked_y)));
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
            let descending = swing
                .highest
                .is_some_and(|y| y <= 305 && tracked_y >= y + 40);
            if can_fire
                && descending
                && (!healing || route::healing_descent(scene, recent, out.anchor))
                && out
                    .anchor
                    .zip(speed)
                    .is_some_and(|(x, v)| transfer_ready(x, tracked_y, v))
            {
                return self.press(
                    out,
                    Action::Transfer,
                    if healing {
                        "healing-transfer"
                    } else {
                        "next-chandelier"
                    },
                );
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
        let face = tracked_y;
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
