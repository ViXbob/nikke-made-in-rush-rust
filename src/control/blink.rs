//! Preserve an observed approach during an invulnerability blink. No
//! estimated pose is added to the scene or used to certify a landing.
use super::{Action, Decision, Flight, State, planner, route};
use crate::physics::{self, INPUT_DELAY, ROOT_X};
use crate::vision::{Scene, kind::*};

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct RunUp {
    // Last grounded approach, measured hazard position and optional gap lamp.
    approach: Option<(f64, i32, Option<u32>)>,
    jumped: Option<f64>,
    edge: Option<Edge>,
}

// A gap can enter the playfield before the chandelier does. Keep the
// measured floor boundary separately from the eventual firing target.
#[derive(Clone, Copy)]
struct Edge {
    grounded: f64,
    observed: f64,
    lip: i32,
    lamp: Option<(u32, i32)>,
}

impl RunUp {
    fn lip(scene: &Scene, d: &Decision) -> Option<i32> {
        let f = d.frame;
        let (left, right) = f.support?;
        if !d.evidence.learned.is_some_and(|m| m.schema >= 8)
            || !d.evidence.policy.tracking
            || !d.evidence.blink
            || !f.active
            || scene.hp <= 0
            || scene.rush >= 0
            || left > 220
            || right <= ROOT_X
            || scene
                .objects()
                .iter()
                .any(|m| matches!(m.kind, LASER | OBSTACLE | HEALING | HOOK))
        {
            return None;
        }
        let g = scene.find(GAP)?;
        (g.quality > 0
            && g.left.abs_diff(right) <= 5
            && g.right >= 746
            && g.left > ROOT_X
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == FLOOR && m.quality > 0 && m.left == left && m.right == right))
        .then_some(g.left)
    }

    // A confirmed ground observation supplies the only start time.
    // Advancing terrain keeps an approach observable but cannot renew
    // that time, establish a takeoff, or authorize a jump without a lamp.
    fn late_lamp(
        &mut self,
        scene: &Scene,
        mut d: Decision,
        flight: &mut Flight,
    ) -> Option<Decision> {
        let f = d.frame;
        if f.grounded() {
            return None;
        }
        let mut edge = self.edge.take()?;
        let m = d.evidence.learned?;
        let age = f.t - edge.grounded;
        let elapsed = f.t - edge.observed;
        if !(0.0..=0.220).contains(&age)
            || elapsed <= 0.
            || elapsed * 1e6 > super::STALE_US as f64
            || flight.airborne
            || flight.held.is_some()
            || flight.launch.is_some()
            || !flight.ready(f.t)
            || f.face.is_some()
            || f.feet.is_some()
            || d.evidence.modes[0] < 0.9
            || d.evidence.ambiguous
        {
            return None;
        }
        let x = Self::lip(scene, &d)?;
        let speed = f.motion.speed?;
        let (duration, margin) = physics::landing(speed, None)?;
        let step = f.motion.step?;
        let advance = edge.lip - x;
        if step < 0
            || advance < 0
            || advance.abs_diff(step) > 4
            || f64::from(advance) > speed * (elapsed + 1. / 60.) + 4.
        {
            return None;
        }
        let mut lamps = scene.objects().iter().filter(|m| m.kind == ANCHOR);
        let lamp = if let Some(mark) = lamps.next() {
            let (u, y) = mark.center();
            if mark.quality <= 0
                || lamps.next().is_some()
                || y.abs_diff(287) > 5
                || u <= x
                || u >= scene.find(GAP)?.right
                || d.anchor != Some(u)
                || f.anchor != Some(u)
            {
                return None;
            }
            Some((d.evidence.target?, u))
        } else if d.anchor.is_none() && d.evidence.target.is_none() {
            None
        } else {
            return None;
        };
        if step == 0 {
            if x != edge.lip || lamp != edge.lamp {
                return None;
            }
        } else {
            if advance <= 0 || !d.evidence.progress.is_some_and(|n| n > 0) {
                return None;
            }
            if let Some((known, previous)) = edge.lamp {
                let (id, now) = lamp?;
                if id != known
                    || previous <= now
                    || (previous - now).abs_diff(advance) > 4
                    || (previous - now).abs_diff(step) > 4
                    || !m.same_lamp
                {
                    return None;
                }
                // Both the measured floor and the gap must still leave
                // enough room for the calibrated input-to-takeoff delay.
                let lead = f64::from(x.min(f.support?.1) - ROOT_X) / speed;
                if d.evidence.target_samples >= 2
                    && lead > INPUT_DELAY
                    && f64::from(now) - speed * 0.197 >= 397.
                {
                    let landing = route::project(scene, speed, duration, margin);
                    d.landing = Some((landing.x, landing.clear));
                    d.plan = planner::ground(scene, d, speed);
                    let prior = d
                        .plan
                        .map_or(lead <= INPUT_DELAY + 2. / 60., |p| p.now() == Action::Jump);
                    if route::takeoff(scene, speed, Some(landing), d.anchor, false)
                        == Some("gap-route")
                        && planner::jump(scene, &mut d, prior)
                    {
                        return Some(flight.press(d, Action::Jump, "gap-route"));
                    }
                }
            }
            edge.lip = x;
            edge.lamp = lamp;
            edge.observed = f.t;
        }
        self.edge = Some(edge);
        Some(d.set(State::Running, Action::Wait, "track-gap"))
    }

    fn hazard(scene: &Scene, d: Decision) -> Option<(i32, Option<u32>)> {
        let f = d.frame;
        let (left, right) = f.support?;
        if !d.evidence.policy.tracking
            || !d.evidence.blink
            || scene.hp <= 0
            || d.rush
            || f.hook.is_some()
            || f.healing_y.is_some()
            || left > 220
            || scene.find(LASER).is_some()
        {
            return None;
        }
        let mut tables = scene.objects().iter().filter(|m| m.kind == OBSTACLE);
        if let Some(g) = scene.find(GAP) {
            let lamp = d.anchor?;
            return (tables.next().is_none()
                && !d.evidence.ambiguous
                && g.left.abs_diff(right) <= 5
                && g.left > ROOT_X
                && g.right >= 746
                && lamp > g.left
                && lamp < g.right
                && g.quality > 0)
                .then_some((g.left, Some(d.evidence.target?)));
        }
        let m = tables.next()?;
        // The planner may carry a hazard forward on a private scene.
        // A predicted box (quality zero) cannot authorize a blind tap.
        (right >= 746
            && m.quality > 0
            && m.top == 553
            && m.left > ROOT_X
            && tables.next().is_none())
        .then_some((m.center().0, None))
    }

    pub fn observe(&mut self, scene: &Scene, d: Decision) {
        if d.reason != "track-gap" {
            self.edge = if d.state == State::Running
                && d.action == Action::Wait
                && d.frame.grounded()
                && d.anchor.is_none()
                && scene.find(ANCHOR).is_none()
                && let Some(lip) = Self::lip(scene, &d)
            {
                match d.frame.motion.step {
                    Some(0) => self.edge.filter(|old| old.lip == lip && old.lamp.is_none()),
                    Some(1..) => Some(Edge {
                        grounded: d.frame.t,
                        observed: d.frame.t,
                        lip,
                        lamp: None,
                    }),
                    _ => None,
                }
            } else {
                None
            };
        }
        if (d.state == State::Suspended && d.reason != "lost-player")
            || d.state == State::GameOver
            || !d.evidence.blink
        {
            *self = Self::default();
        } else if !matches!(d.reason, "track-obstacle" | "track-gap") {
            let prior = self.approach.take();
            // Remember only a grounded, planned approach. The planner
            // must independently choose Jump again on the actual frame.
            if d.state == State::Running
                && d.action == Action::Wait
                && d.frame.grounded()
                && let Some((x, id)) = Self::hazard(scene, d)
            {
                if d.plan
                    .is_some_and(|p| p.next == Action::Jump && p.delay_ms <= 250)
                {
                    self.approach = Some((d.frame.t, x, id));
                } else if let Some((t, prev, known)) = prior
                    && known == id
                    && d.frame
                        .motion
                        .step
                        .is_some_and(|dx| (prev - x).abs_diff(dx) <= 4)
                {
                    self.approach = Some((t, x, id));
                }
            }
        }
    }

    pub fn recover(
        &mut self,
        scene: &Scene,
        mut d: Decision,
        flight: &mut Flight,
    ) -> Option<Decision> {
        let f = d.frame;
        if let Some(next) = self.late_lamp(scene, d, flight) {
            return Some(next);
        }
        if let Some(t) = self.jumped {
            // Do not jump the same table again when the pose returns.
            if f.t - t >= 0.35
                || f.support.is_none()
                || f.hook.is_some()
                || d.rush
                || f.face.is_some_and(|(_, y)| y < 525)
                || f.feet.is_some_and(|(_, y)| y < 580)
                || scene.hp <= 0
                || scene
                    .objects()
                    .iter()
                    .any(|m| matches!(m.kind, GAP | LASER))
            {
                self.jumped = None;
            } else if let Some((Action::Jump, start)) = flight.held {
                return Some(flight.jump_tap(d, start));
            } else if flight.launch.is_none()
                && flight.held.is_none()
                && f.grounded()
                && scene
                    .objects()
                    .iter()
                    .any(|m| m.kind == OBSTACLE && m.left < ROOT_X + 160)
            {
                return Some(d.set(State::Jumping, Action::Wait, "watch-takeoff"));
            } else {
                return None;
            }
        }
        let (seen, previous, known) = self.approach?;
        let (x, id) = Self::hazard(scene, d)?;
        let speed = f.motion.speed?;
        let step = f.motion.step.or_else(|| {
            id.and(d.evidence.progress)
                .map(|ticks| (speed * f64::from(ticks) / 60.).round() as i32)
        })?;
        let close_lip = id.is_some()
            && f.grounded()
            && f.t - seen <= 0.4
            && f64::from(x - ROOT_X) <= speed * (INPUT_DELAY + 2. / 60.)
            && f64::from(x - ROOT_X) > speed * INPUT_DELAY;
        if f.grounded() && !close_lip {
            return None;
        }
        self.approach = None;
        if flight.airborne
            || flight.held.is_some()
            || flight.launch.is_some()
            || (!close_lip && (f.face.is_some() || f.feet.is_some()))
            || f.t - seen > if id.is_some() { 0.4 } else { 0.220 }
            || d.evidence.modes[0] < 0.9
            || known != id
            || (previous - x).abs_diff(step) > 4
        {
            return None;
        }
        let (duration, margin) = physics::landing(speed, None)?;
        let landing = route::project(scene, speed, duration, margin);
        d.plan = planner::ground(scene, d, speed);
        d.landing = Some((landing.x, landing.clear));
        let prior = d.plan.map_or(close_lip, |p| p.now() == Action::Jump);
        if f.motion.step.is_some_and(|dx| dx > 0)
            && planner::jump(scene, &mut d, prior)
            && let Some(cue) = route::takeoff(scene, speed, Some(landing), d.anchor, false)
        {
            // Without a returning pose, require a reachable lamp at the
            // normal grapple time. If the feet reappear at the lip, don't
            // spend the last two frames reconfirming them.
            if id.is_some()
                && cue == "gap-route"
                && (close_lip
                    || (f.t - seen <= 0.220 && f64::from(d.anchor?) - speed * 0.197 >= 397.))
            {
                return Some(flight.press(d, Action::Jump, "gap-route"));
            }
            if id.is_none() && landing.clear {
                self.jumped = Some(f.t);
                return Some(flight.press(d, Action::Jump, "blink-obstacle"));
            }
        }
        self.approach = Some((seen, x, id));
        Some(d.set(
            State::Running,
            Action::Wait,
            if id.is_some() {
                "track-gap"
            } else {
                "track-obstacle"
            },
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/control/blink.rs"]
mod tests;

impl Flight {
    // A gap takeoff can have just two visible faces before
    // the target leaves reach. Use the actual press clock, a fresh rise
    // and the current lamp. A prediction cannot supply either observation.
    pub(super) fn recover_gap_jump(&mut self, scene: &Scene, mut d: Decision) -> Option<Decision> {
        let f = d.frame;
        let elapsed = f.t - self.jump_pressed?;
        if !self.gap_blink
            || !self.evidence.blink
            || elapsed > 0.2
            || self.attempted
            || self.swing.is_some()
            || d.rush
            || scene.hp <= 0
            || f.hook.is_some()
            || f.healing_y.is_some()
            || self.evidence.ambiguous
        {
            return None;
        }
        let (lamp, v) = (d.anchor?, f.motion.speed?);
        if !(400.0..=1150.0).contains(&v)
            || !scene.objects().iter().any(|m| {
                m.kind == GAP
                    && m.left <= ROOT_X + 70 + (v * (0.15 - elapsed).max(0.)).round() as i32
                    && m.right >= lamp
            })
        {
            return None;
        }
        if let Some((Action::Jump, start)) = self.held {
            if elapsed < 0.060 && f.face.is_none() {
                return Some(self.jump_tap(d, start));
            }
            return Some(self.release(d, State::Jumping, "blink-takeoff"));
        }
        if let Some((_, y)) = f.face
            && (395..=485).contains(&y)
        {
            if let Some(p) = self.rising_face
                && let Some((_, prev)) = p.face
                && let Some(x) = p.anchor
                && (0.004..=0.080).contains(&(f.t - p.t))
                && (5..=65).contains(&(prev - y))
                && (4..=65).contains(&(x - lamp))
                && self.released.is_some_and(|t| f.t - t >= 0.060)
                && (397..=520).contains(&lamp)
                && elapsed >= 0.169 - 1. / 60.
                && f64::from(lamp) - v * INPUT_DELAY > f64::from(ROOT_X + 100)
                && (route::grapple_ready(lamp, y, v, elapsed, false)
                    || (y <= 445 && f64::from(lamp) - 2. * v / 60. < 397.))
            {
                if d.evidence.learned.is_some_and(|m| m.schema >= 3)
                    && planner::rank::choose(
                        scene,
                        &mut d,
                        Action::Grapple,
                        elapsed,
                        planner::rank::Reference {
                            aligned: true,
                            closing: false,
                            advance: false,
                            marker: true,
                        },
                    )
                    .is_none()
                {
                    return Some(d.set(State::Jumping, Action::Wait, "watch-hook"));
                }
                self.airborne = true;
                return Some(self.press(d, Action::Grapple, "blink-grapple"));
            }
            if self.rising_face.is_none_or(|p| p.face != f.face) {
                self.rising_face = Some(f);
            }
        }
        Some(d.set(State::Jumping, Action::Wait, "watch-hook"))
    }
}
