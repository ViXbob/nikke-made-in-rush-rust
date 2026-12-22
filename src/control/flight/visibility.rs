//! Keep observations separate from Space ownership. Visible, hidden
//! and released are not mutually exclusive descriptions of a flight.
use super::{Action, Decision, Flight, Frame, HEALING_TRACE_SECONDS, Scene, State};
use crate::control::learning::Forecast;
use crate::vision::kind::{ANCHOR, HEALING, HOOK};

/// This belongs to one real latch. A new shot drops it, even if the
/// next chandelier is in the same place as the old one.
#[derive(Default, Clone, Copy)]
pub(super) struct Sight {
    marker: Option<(f64, i32)>,
    distinct: u8,
    current: bool,
    // A rejected handoff cannot fall back to an unrelated cross.
    acquired: bool,
}
impl Sight {
    fn observe(
        &mut self,
        f: Frame,
        m: Forecast,
        curve: crate::physics::Prediction,
        elapsed: f64,
        last_pose: Option<Frame>,
        pickup: bool,
    ) {
        self.current = false;
        let Some(r) = m.profile.recovery else { return };
        let Some(y) = f.healing_y else { return };
        if let Some((time, prev)) = self.marker {
            let dt = f.t - time;
            if !(0.0..=HEALING_TRACE_SECONDS).contains(&dt) || dt == 0. {
                *self = Self {
                    acquired: self.acquired,
                    ..Default::default()
                };
            } else if prev == y {
                // Standing still near the apex isn't independent evidence.
                return;
            } else if f64::from(y.abs_diff(prev))
                > r.cross_speed[usize::from(y > prev)] * (dt + 1. / 60.)
            {
                *self = Self {
                    acquired: self.acquired,
                    ..Default::default()
                };
                return;
            }
        }
        // Acquire against an actual same-flight body near a pickup. The
        // former linear estimate can overshoot at the swing's turning point.
        // Once acquired, compare every distinct cross to the unshifted
        // trajectory. Do not infer the next marker from that trajectory.
        let phase = usize::from(self.marker.is_some_and(|(_, old)| y > old));
        // A position at the edge of the fitted time interval can be
        // tens of pixels from its center during the fast descent.
        let margin = m.profile.swing_error;
        let positions = [elapsed - margin, elapsed, elapsed + margin].map(|t| curve.feet_y(t));
        let low = positions.into_iter().fold(f64::INFINITY, f64::min);
        let high = positions.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let center = f64::from(y) + r.cross_offset[phase];
        if center < low - r.cross_spread[phase] || center > high + r.cross_spread[phase] {
            *self = Self {
                acquired: self.acquired,
                ..Default::default()
            };
            return;
        }
        if self.marker.is_none() {
            let Some(body) = last_pose.filter(|p| {
                p.t <= f.t && (f.t - p.t) * 1e6 <= f64::from(m.interval_us + m.repeat_us)
            }) else {
                return;
            };
            let Some((_, foot)) = body.feet else { return };
            if !pickup
                || f64::from(foot.abs_diff(y)) > m.profile.cross_spread + m.profile.cross_step
            {
                return;
            }
        }
        self.acquired = true;
        self.marker = Some((f.t, y));
        self.distinct = self.distinct.saturating_add(1);
        self.current = true;
    }
}

impl Flight {
    pub(in crate::control) fn observe_visibility(&mut self, scene: &Scene, d: &Decision) {
        let Some(m) = d.evidence.learned.filter(|m| m.schema >= 8) else {
            return;
        };
        let f = d.frame;
        if f.motion.step.is_some_and(|dx| dx > 0) && d.evidence.progress.is_some_and(|n| n > 0) {
            self.last_motion = Some(f.t);
        }
        if f.face.is_some()
            && f.feet.is_some()
            && self.last_body.is_none_or(|p| {
                p.face != f.face || p.feet != f.feet || d.evidence.progress.is_some_and(|k| k > 0)
            })
        {
            self.last_body = Some(f);
        }
        let Some(s) = self.swing.as_mut() else { return };
        if m.handoff.phase && s.owned && !s.during_rush {
            s.phase.observe(d, &m);
        }
        if m.handoff.landmarks && s.owned && !s.during_rush && self.held.is_none() {
            s.landmarks.observe(scene, d);
        }
        s.sight.current = false;
        let Some((curve, _)) = s.prediction else {
            return;
        };
        if !s.owned
            || !s.hook_at_edge
            || f.hook.is_some()
            || d.rush
            || s.during_rush
            || scene.rush >= 0
            || scene.hp <= 0
            || f.grounded()
            || scene.find(HOOK).is_some()
            || f.t - s.fit_time >= curve.seconds
        {
            s.sight = Sight::default();
            return;
        }
        let mut markers = scene.objects().iter().filter(|v| v.kind == HEALING);
        let Some(mark) = markers.next() else { return };
        if markers.next().is_some()
            || mark.quality <= 0
            || Some(mark.center().1 + 22) != f.healing_y
        {
            // A conflicting measurement cannot fall through to an
            // older height-only path or refresh the acquisition clock.
            s.sight = Sight {
                acquired: true,
                ..Default::default()
            };
            return;
        }
        let last = self.last_body.filter(|b| b.t >= s.latched_at);
        s.sight
            .observe(f, m, curve, f.t - s.fit_time, last, d.evidence.recent_heal);
    }

    pub(super) fn tracking_marker(&self) -> bool {
        self.swing.as_ref().is_some_and(|s| s.sight.acquired)
    }

    // A measured descent goes through the same legal-action gate as a
    // visible descent. No target is needed simply to follow the arc.
    pub(super) fn coast_measured(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut d: Decision,
    ) -> Option<Decision> {
        let m = d.evidence.learned.filter(|m| m.schema >= 8)?;
        let s = self.swing.as_mut()?;
        let up = self.released?;
        let f = d.frame;
        let (time, y) = s.sight.marker?;
        let (curve, _) = s.prediction?;
        if !self.airborne
            || self.held.is_some()
            || self.attempted
            || !s.owned
            || up < s.latched_at
            || f.t - s.fit_time >= curve.seconds
            || f.t < up
        {
            return None;
        }
        let age = f.t - time;
        let measured = s.sight.current && s.sight.distinct >= 2 && f.healing_y == Some(y);
        if !measured && !m.recent(age) {
            return None;
        }
        d.recovery.reason = if measured {
            "released-marker"
        } else {
            "released-grace"
        };
        d.recovery.support_age = Some(age);
        d.recovery.age = Some(f.t - up);
        d.recovery.remaining = Some(curve.seconds - (f.t - s.fit_time));
        // Avoid even proposing a press from a repeated position or a
        // stale/predicted lamp. Require a distinct measured descent, a
        // current target and corroborating measured hazard in route.rs.
        if !measured {
            return Some(d.set(State::Releasing, Action::Wait, "coast"));
        }
        s.following_heal = true;
        s.highest = Some(s.highest.map_or(y, |old| old.min(y)));
        let unique = scene
            .objects()
            .iter()
            .filter(|v| {
                v.kind == ANCHOR && v.quality > 0 && v.center().0 > crate::physics::ROOT_X + 100
            })
            .count()
            == 1;
        if d.evidence.ambiguous
            || d.evidence.target.is_none()
            || !unique
            || !scene
                .objects()
                .iter()
                .any(|v| v.kind == ANCHOR && v.quality > 0 && Some(v.center().0) == d.anchor)
        {
            s.descent = [Frame::default(); 3];
            return Some(d.set(State::Releasing, Action::Wait, "coast"));
        }
        if !d.evidence.progress.is_some_and(|n| n > 0) {
            // The first sighting has no previous displacement. Retain
            // the measured pair for later comparison, never as a press.
            if d.evidence.progress.is_none() {
                s.observe(recent[2], false);
            }
            return Some(d.set(State::Releasing, Action::Wait, "coast"));
        }
        Some(self.update(scene, recent, d, y))
    }

    /// Visibility alone can never renew a hold. Keep physical context
    /// for reacquisition, with no new action on extrapolation alone.
    pub(in crate::control) fn lose_sight(&mut self, mut d: Decision) -> Decision {
        let f = d.frame;
        let m = d.evidence.learned.expect("calibrated visibility");
        let up = self.held.is_some();
        if up {
            d = self.release(d, State::Suspended, "lost-player");
        }
        let since = self.last_body.map(|b| f.t - b.t);
        if self.airborne
            && self.swing.is_none()
            && !self.attempted
            && let Some(jump) = self.jump_pressed
        {
            // Unobserved jump progress is uncertain, but the original
            // launch and key-up times are facts. Keep the longest blind
            // span for the first-shot reach test only.
            if let Some(dt) = since.filter(|_| self.last_body.is_some_and(|p| p.t >= jump)) {
                self.unseen_jump = self.unseen_jump.max(dt);
            }
        }
        let support = since
            .is_some_and(|age| age >= 0. && age * 1e6 <= f64::from(m.interval_us + m.repeat_us));
        let flight = self.swing.as_ref().is_some_and(|s| {
            s.owned
                && self.released.is_some_and(|t| t >= s.latched_at)
                && s.prediction
                    .is_some_and(|(curve, _)| f.t - s.fit_time < curve.seconds)
        });
        // Without a new body or marker, fresh world motion can keep
        // the predicted physical phase only until earliest touchdown.
        // No predictions are copied into Frame or the descent series.
        let until = if self.attempted {
            None
        } else if let Some(s) = self.swing.as_ref() {
            s.prediction
                .filter(|_| flight)
                .map(|(p, margin)| s.fit_time + p.seconds - margin)
        } else {
            self.launch
                .filter(|_| self.jump_pressed.is_some())
                .map(|t| t + m.profile.jump_duration - m.profile.jump_error)
        };
        let coast = until.is_some_and(|end| f.t < end)
            && !up
            && !d.rush
            && d.evidence.hp.is_some_and(|h| h > 0)
            && f.hook.is_none()
            && !f.grounded()
            && (self.last_motion.is_some_and(|t| m.recent(f.t - t))
                || self
                    .swing
                    .as_ref()
                    .and_then(|s| s.sight.marker)
                    .is_some_and(|(t, _)| f.t - t <= HEALING_TRACE_SECONDS));
        if self.airborne
            && ((support && (self.swing.is_none() || flight)) || coast)
            && !f.grounded()
        {
            if d.recovery.reason.is_empty() {
                d.recovery.reason = if support {
                    "pose-grace"
                } else {
                    "flight-coast"
                };
                d.recovery.support_age = since;
                d.recovery.remaining = until.map(|t| t - f.t);
            }
            if !up {
                return d.set(State::Falling, Action::Wait, "coast");
            }
        } else {
            // A failed grapple stays spent until a measured landing.
            // Keep the real key-up clock, independent of observation age.
            *self = Self {
                released: self.released,
                attempted: self.attempted,
                ..Default::default()
            };
        }
        d.reason = "lost-player";
        d
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/control/released.rs"]
mod released;
