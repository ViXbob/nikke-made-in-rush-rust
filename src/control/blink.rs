//! Preserve an observed approach during an invulnerability blink. No
//! estimated pose is added to the scene or used to certify a landing.
use super::{Action, Decision, Flight, State, planner, route};
use crate::physics::{self, INPUT_DELAY, ROOT_X};
use crate::vision::{Scene, kind::*};

#[derive(Default)]
pub(super) struct RunUp {
    // Last grounded approach, measured hazard position and optional gap lamp.
    approach: Option<(f64, i32, Option<u32>)>,
    jumped: Option<f64>,
}

impl RunUp {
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
