//! Recover height and swing continuity from measured healing markers.
use super::{Flight, HEALING_TRACE_SECONDS};
use crate::control::{Action, Decision, State, history, route, route::next_anchor};
use crate::physics::{self, Frame};
use crate::vision::{Scene, kind::GAP};

impl Flight {
    pub(in crate::control) fn healing_trace(
        scene: &Scene,
        recent: &[Frame; 3],
    ) -> Option<[i32; 3]> {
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
    pub(in crate::control) fn bridge(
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
    pub(in crate::control) fn healing_height(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
    ) -> Option<i32> {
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
}
