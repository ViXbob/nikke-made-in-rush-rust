//! Measurements belong to one real swing. Estimated heights stay out
//! of Frame and cannot update the ground, latch, or release clocks.
use super::{Decision, Frame, HEALING_TRACE_SECONDS, Scene};
use crate::{
    control::{learning::Forecast, route},
    physics,
    vision::kind::{ANCHOR, HEALING},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Phase {
    origin: Option<i32>,
    last: Option<i32>,
    pixels: i32,
    ticks: u32,
}

impl Phase {
    pub(super) fn new(origin: Frame, latch: Frame) -> Self {
        Self {
            origin: origin.hook.map(|p| p.0),
            last: latch.hook.map(|p| p.0),
            ..Self::default()
        }
    }

    pub(super) fn observe(&mut self, d: &Decision, m: &Forecast) {
        let Some((x, y)) = d.frame.hook else {
            self.last = None;
            return;
        };
        let Some(n @ 1..) = d.evidence.progress else {
            if self.last != Some(x) {
                self.last = None;
            }
            return;
        };
        if d.evidence.ambiguous
            || d.evidence.projectile
            || !d.evidence.latch
            || x <= 240
            || (f64::from(y) - m.profile.hook_row).abs() > m.profile.row_error
        {
            self.last = None;
            return;
        }
        let Some(prev) = self.last.replace(x) else {
            return;
        };
        let dx = prev - x;
        if (1..=55).contains(&dx) {
            self.pixels += dx;
            self.ticks += u32::from(n);
        }
    }

    pub(super) fn supports(
        &self,
        m: Forecast,
        origin: f64,
        first: (f64, i32),
        last: (f64, i32),
        now: (f64, i32),
    ) -> bool {
        let (Some(x), Some(r)) = (self.origin, m.profile.recovery) else {
            return false;
        };
        if self.ticks < 2
            || self.pixels <= 0
            || first.0 < origin
            || first.0 >= last.0
            || last.0 >= now.0
            || now.0 - first.0 > HEALING_TRACE_SECONDS
            || first.1 <= last.1
            || last.1 <= now.1
        {
            return false;
        }
        let scale = 60. / f64::from(self.ticks);
        let speed = f64::from(self.pixels) * scale;
        let error = m.profile.hook_drift * scale;
        // Require both endpoints of the measured travel interval to
        // explain the current location, the same three distinct crosses
        // that failed the original alignment, and the last step.
        [speed - error, speed + error].into_iter().all(|v| {
            let Ok(flight) = physics::forecast::Flight::swing(v, x, None, None) else {
                return false;
            };
            let curve = flight.curve;
            let position = |t: f64| curve.feet_y(t - origin);
            let y = position(now.0);
            let change = y - position(last.0);
            let phase = usize::from(change > 0.);
            let measured = f64::from(now.1) + r.cross_offset[phase];
            now.0 - origin < curve.seconds
                && (measured - y).abs() <= r.cross_spread[phase]
                && (f64::from(now.1 - first.1) - (y - position(first.0))).abs()
                    <= m.profile.cross_step
                && (f64::from(now.1 - last.1) - change).abs() <= m.profile.cross_step
                && f64::from(now.1.abs_diff(last.1))
                    <= r.cross_speed[0] * (now.0 - last.0 + 1. / 60.)
        })
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/control/landmarks.rs"]
mod tests;

#[derive(Clone, Copy, Default)]
struct Track([Frame; 3]);

impl Track {
    fn push(&mut self, f: Frame) {
        let prev = self.0[2];
        if f.t <= prev.t || f.t - prev.t > HEALING_TRACE_SECONDS {
            self.0 = Default::default();
        } else if prev.anchor == f.anchor {
            return;
        }
        self.0.rotate_left(1);
        self.0[2] = f;
    }
    fn current(&self, f: Frame) -> bool {
        self.0[2].active && self.0[2].t == f.t && self.0[2].anchor == f.anchor
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct History {
    lamp: Option<u32>,
    faces: Track,
    feet: Track,
    markers: Track,
}

impl History {
    pub(super) fn observe(&mut self, scene: &Scene, d: &Decision) {
        let f = d.frame;
        if self.lamp != d.evidence.target {
            *self = Self {
                lamp: d.evidence.target,
                ..Self::default()
            };
        }
        if !f.active
            || d.rush
            || f.hook.is_some()
            || f.grounded()
            || d.evidence.ambiguous
            || d.evidence.blink
            || self.lamp.is_none()
            || f.anchor != d.anchor
            || !scene
                .objects()
                .iter()
                .any(|m| m.kind == ANCHOR && m.quality > 0 && Some(m.center().0) == f.anchor)
        {
            *self = Self::default();
            return;
        }
        if !matches!(d.evidence.progress, Some(1..)) {
            return;
        }
        if f.face.is_some() {
            self.faces.push(f);
        }
        if f.feet.is_some() {
            self.feet.push(f);
        }
        if let Some(y) = f.healing_y {
            let mut marks = scene.objects().iter().filter(|m| m.kind == HEALING);
            if marks
                .next()
                .is_some_and(|m| m.quality > 0 && m.center().1 + 22 == y)
                && marks.next().is_none()
            {
                self.markers.push(f);
            } else {
                self.markers = Track::default();
            }
        }
    }

    pub(super) fn marker_descent(&self, scene: &Scene, d: &Decision) -> bool {
        let [a, b, f] = self.markers.0;
        // A laser over solid floor has its own exposure and damage model.
        // Do not grant an additional gap transfer on that evidence.
        let Some((center, false)) = d.landing else {
            return false;
        };
        let Some(m) = d.evidence.learned else {
            return false;
        };
        let pad = (m.speed * m.profile.swing_error + d.evidence.sigma + m.profile.hazard_margin)
            .ceil() as i32;
        route::forward_coast(scene, center, pad) == route::Coast::FatalGap
            && !d.evidence.ambiguous
            && matches!(d.evidence.progress, Some(1..))
            && self.markers.current(d.frame)
            && a.active
            && b.active
            && f.active
            && a.t < b.t
            && b.t < f.t
            && a.anchor
                .zip(b.anchor)
                .is_some_and(|(u, v)| (1..=55).contains(&(u - v)))
            && route::healing_descent(scene, &self.markers.0, d.anchor)
    }

    pub(super) fn partial(
        &self,
        scene: &Scene,
        d: &Decision,
        recent: &[Frame; 3],
    ) -> Option<physics::descent::Partial> {
        let m = d.evidence.learned?;
        let f = d.frame;
        if !m.handoff.partial_risk
            || !f.active
            || d.evidence.projectile
            || d.evidence.ambiguous
            || d.evidence.blink
            || !matches!(d.evidence.progress, Some(1..))
            || f.hook.is_some()
            || f.anchor != d.anchor
            || d.evidence.target_samples < 3
            || m.speed <= 0.
            || scene.objects().iter().filter(|v| v.kind == HEALING).count() != 1
            || !scene.objects().iter().any(|v| {
                v.kind == HEALING && v.quality > 0 && Some(v.center().1 + 22) == f.healing_y
            })
        {
            return None;
        }
        let pair = if m.handoff.landmarks {
            if !self.markers.current(f) {
                return None;
            }
            self.markers.0[1]
        } else {
            recent[1]
        };
        let rate = |a: Frame, old: i32, y: i32| -> Option<f64> {
            let dt = f.t - a.t;
            let dx = a.anchor? - f.anchor?;
            let ticks = (f64::from(dx) * 60. / m.speed).round();
            if !a.active
                || a.hook.is_some()
                || !(0. < dt && dt <= HEALING_TRACE_SECONDS)
                || !(1..=55).contains(&dx)
                || !(1..=55).contains(&(y - old))
                || ticks < 1.
                || ticks > (dt * 60.).ceil() + 1.
                || (f64::from(dx) - ticks * m.speed / 60.).abs()
                    > m.profile.scroll_error * ticks.sqrt() + m.noise
            {
                return None;
            }
            let dy = f64::from(y - old) / ticks;
            (5. ..=25.).contains(&dy).then_some(dy)
        };
        let mut dy = rate(pair, pair.healing_y?, f.healing_y?)?;
        // A partial pose can independently corroborate the marker rate.
        // A missing face or foot cannot erase the other channel.
        if m.handoff.landmarks {
            for (track, face) in [(&self.faces, true), (&self.feet, false)] {
                if !track.current(f) {
                    continue;
                }
                let b = track.0[1];
                let point = |q: Frame| if face { q.face } else { q.feet };
                if let Some(r) = point(b).zip(point(f)).and_then(|(a, z)| rate(b, a.1, z.1)) {
                    dy = (dy + r) / 2.;
                }
            }
        }
        physics::descent::Partial::healing(f, dy)
    }
}
