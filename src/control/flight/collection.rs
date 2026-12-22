//! Phase 6. A collection press spends the free shot after a released
//! swing. No latch or swing continuation is required to land safely.
mod window;
use super::{Action, Decision, Flight, Scene, State, Swing};
use crate::{
    model::COLLECTION,
    physics::{
        ROOT_X,
        collection::{Cast, HOLD, Reward},
    },
    vision::kind::*,
};

fn clear_path(scene: &Scene, end: i32) -> bool {
    let objects = scene.objects();
    objects
        .iter()
        .any(|m| m.kind == FLOOR && m.quality > 0 && m.left <= ROOT_X && end < m.right)
        && !objects.iter().any(|m| match m.kind {
            ANCHOR => m.center().0 > ROOT_X,
            GAP | LASER | OBSTACLE => m.right > ROOT_X,
            _ => false,
        })
}

/// A missed collection travels on the released swing. Cover the whole
/// uncertain landing and recovery interval with one measured floor. Only
/// allow a preceding gap while even the early descent clears its lip.
fn safe_trajectory(scene: &Scene, d: &Decision, swing: &Swing) -> bool {
    let (Some((curve, margin)), Some(raw), Some(m)) =
        (swing.prediction, d.frame.motion.speed, d.evidence.learned)
    else {
        return false;
    };
    let Some(feet) = bounded_feet(d) else {
        return false;
    };
    let slow = raw.min(m.speed);
    if slow <= 0. || d.evidence.direct_contact(d.frame) {
        return false;
    }
    let elapsed = d.frame.t - swing.fit_time;
    let left = curve.seconds - elapsed;
    let sigma = d.evidence.sigma;
    let near = ROOT_X + (slow * (left - margin) - sigma).max(0.).floor() as i32;
    let far = ROOT_X + (raw.max(m.speed) * (left + margin + 0.060) + sigma).ceil() as i32;
    let objects = scene.objects();
    if left <= margin
        || !objects.iter().any(|mark| {
            mark.kind == FLOOR
                && mark.quality > 0
                && mark.left <= near
                && far < mark.right
                && feet < f64::from(mark.top)
        })
    {
        return false;
    }
    objects.iter().all(|mark| match mark.kind {
        ANCHOR => mark.center().0 <= ROOT_X,
        LASER | OBSTACLE => mark.right <= ROOT_X,
        GAP if mark.right > ROOT_X => {
            let crossing = (f64::from(mark.right - ROOT_X) + sigma) / slow;
            mark.right <= near
                && feet < f64::from(mark.top)
                && curve.feet_y(elapsed + crossing + margin) < f64::from(mark.top)
        }
        _ => true,
    })
}

// Only an already dispatched collection can cross a brief healing
// occlusion. Never infer an entry pose or extend the original deadline.
fn bounded_feet(d: &Decision) -> Option<f64> {
    let f = d.frame;
    if let (Some(_), Some((_, y))) = (f.face, f.feet) {
        return Some(f64::from(y));
    }
    let e = d.evidence;
    if !e.recent_heal || e.blink || e.age > super::HEALING_TRACE_SECONDS {
        return None;
    }
    Some(e.height? + e.spread)
}

impl Flight {
    pub(super) fn collection_reward(
        &self,
        scene: &Scene,
        d: &Decision,
        swing: &Swing,
        previous_face: Option<(i32, i32)>,
    ) -> Option<Reward> {
        let e = d.evidence;
        let m = e.learned.filter(|m| m.schema >= COLLECTION)?;
        let f = d.frame;
        let (x, face) = f.face?;
        let pose = x - f.feet?.0;
        if !self.airborne
            || self.held.is_some()
            || self.attempted
            || !swing.owned
            || swing.during_rush
            || scene.rush >= 0
            || d.rush
            || scene.hp <= 0
            || !f.active
            || e.target.is_some()
            || e.ambiguous
            || e.projectile
            || e.latch
            || e.blink
            || f.healing_y.is_some()
            || !matches!(e.progress, Some(1..))
            || !e.descending
            || f.grounded()
            || !launch_height(m.schema, f64::from(face))
            || m.speed <= 0.
        {
            return None;
        }
        let (curve, margin) = swing.prediction?;
        let elapsed = f.t - swing.fit_time;
        let left = curve.seconds - elapsed;
        let earliest = left - margin;
        let study = m
            .profile
            .collection
            .and_then(|s| s.timing)
            .unwrap_or_default();
        let ticks = window::horizon(earliest, study.trajectory)?;
        // Protect the complete landing interval plus time to release
        // Space and prepare for the next tap. Never trust clipped ground.
        let speed = m.speed.max(f.motion.speed?);
        let far = ROOT_X + (speed * (left + margin + 0.060) + e.sigma).ceil() as i32;
        let safe = if study.trajectory {
            safe_trajectory(scene, d, swing)
        } else {
            clear_path(scene, far)
        };
        if !safe {
            return None;
        }
        let timing = m.transfer?;
        let cast = Cast {
            ticks,
            face: f64::from(face),
            projected: None,
            pose,
            speed: m.speed,
            elapsed,
            curve,
            response: timing.now,
            hp: e.hp.unwrap_or(scene.hp),
            shield: d.shield,
        };
        let window = window::Window {
            earliest,
            motion: previous_face.and_then(|(_, y)| {
                Some(crate::physics::collection::trajectory::Motion {
                    drop: f64::from(face - y) / f64::from(e.progress?),
                    feet: f.feet?.1,
                })
            }),
            adaptive: study.trajectory,
            recent_heal: e.recent_heal,
            drop_px: previous_face.map(|(_, y)| face - y),
        };
        let quote = |forecast: &crate::control::learning::Forecast| {
            let mut reward = cast.reward(scene, forecast.profile, 0.);
            // A visible item can be just outside the present sweep, yet
            // reachable after several waits. Keep that continuation.
            if reward.total() <= 0. && forecast.schema < crate::model::STOPPING {
                return None;
            }
            reward.ticks = ticks;
            reward.earliest = earliest;
            window.compare(scene, forecast, cast, &mut reward, study.weighted_wait);
            if reward.total() <= 0. && reward.wait <= 0. {
                return None;
            }
            reward.fire = reward.total() >= forecast.profile.gold && reward.total() >= reward.wait;
            Some(reward)
        };
        let candidate = quote(&m);
        if !m
            .profile
            .collection
            .is_some_and(|s| s.conditional.is_some())
        {
            return candidate;
        }
        // Protect coin-led and close-body timings. On disagreement, report
        // the entire quote that determined the action, including its WAIT.
        if candidate.is_some_and(|r| window::can_retime(scene, r, &m, speed)) {
            return candidate;
        }
        let mut incumbent = m;
        if launch_height(crate::model::STOPPING, cast.face) {
            // Keep the incumbent's geometry as well as its distance table.
            // A new sweep can otherwise reverse even a protected coin tie.
            let reference_study = incumbent.profile.collection.as_mut()?;
            reference_study.conditional = None;
            reference_study.projection = None;
        } else if m.schema >= crate::model::COAST_FORECAST {
            // Schema 25 was the first incumbent at these heights.
            incumbent.schema = crate::model::FREE_HEIGHT;
            incumbent.profile.collection = Some(crate::physics::collection::Study::HEIGHT);
        } else {
            return candidate;
        }
        let reference = quote(&incumbent);
        if candidate.is_some_and(|r| r.fire) == reference.is_some_and(|r| r.fire) {
            candidate
        } else {
            reference
        }
    }

    pub(super) fn start_collection(&mut self, out: Decision) -> Decision {
        self.collection_hold = out
            .evidence
            .learned
            .and_then(|m| m.profile.collection)
            .and_then(|s| s.timing)
            .filter(|s| s.trajectory)
            .and(out.comparison.collection)
            .map(|v| v.ticks as f64 / 60.);
        self.held = Some((Action::Collect, out.frame.t));
        self.attempted = true;
        self.pending = None;
        self.shot = Some((out.frame.t, None));
        out.set(State::Grappling, Action::Collect, "pickup-hook")
    }

    pub(in crate::control) fn collecting(
        &mut self,
        scene: &Scene,
        out: Decision,
    ) -> Option<Decision> {
        let (Action::Collect, start) = self.held? else {
            return None;
        };
        let f = out.frame;
        let reason = if f.t - start >= self.collection_hold.unwrap_or(HOLD) {
            "pickup-complete"
        } else if f.grounded()
            || scene.hp <= 0
            || scene.rush >= 0
            || out.rush
            || if self.collection_hold.is_some() {
                !self
                    .swing
                    .as_ref()
                    .is_some_and(|s| safe_trajectory(scene, &out, s))
            } else {
                f.face.is_none() || f.feet.is_none() || !clear_path(scene, ROOT_X)
            }
        {
            "pickup-interrupted"
        } else {
            return Some(out.set(State::Grappling, Action::Hold, "pickup-flight"));
        };
        Some(self.release(out, State::Falling, reason))
    }
}

// Keep the original sampling restriction solely for pinned replays.
// A measured or projected height can be outside the training data.
fn launch_height(schema: u32, y: f64) -> bool {
    y.is_finite() && (schema >= crate::model::FREE_HEIGHT || (250. ..=420.).contains(&y))
}

#[cfg(test)]
#[path = "../../../tests/unit/control/collection.rs"]
mod tests;
