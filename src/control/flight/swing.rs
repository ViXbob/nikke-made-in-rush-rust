//! Confirmed swing trajectory, descent samples and release timing.
use super::{Flight, HEALING_TRACE_SECONDS, Swing};
use crate::physics::{self, Frame};
use crate::vision::{Scene, kind::GAP};

pub(super) const MAX_SWING_HOLD: f64 = 0.820;
// Rush uses a shorter fixed schedule in seconds, even on an entry
// during a swing. See docs/phase-5.5/healing.md for the held-key limits.
pub(super) const RUSH_HOLD: f64 = 0.455;

impl Swing {
    // A repeated capture provides no new velocity measurement. Keep the
    // original time of each pose. Hook confirmation and stop checks still
    // consume every callback through Controller::recent.
    pub(in crate::control) fn observe(&mut self, frame: Frame, rush: bool) -> bool {
        self.during_rush |= rush;
        if frame.hook.is_none()
            && frame.face.is_some()
            && let (Some((_, foot)), Some(y)) = (frame.feet, frame.healing_y)
            && foot.abs_diff(y) <= 30
            && self
                .overlap
                .is_none_or(|p| p.feet != frame.feet || p.healing_y != Some(y))
        {
            self.overlap = Some(frame);
        }
        let last = self.descent[2];
        let pose = frame.face.is_some() && frame.feet.is_some();
        let crosses = self.following_heal
            && frame.face.is_none()
            && frame.feet.is_none()
            && frame.healing_y.is_some();
        if !(pose || crosses) || frame.hook.is_some() || frame.anchor.is_none() {
            self.descent = [Frame::default(); 3];
            return false;
        }
        if last.face == frame.face
            && last.anchor == frame.anchor
            && (pose || last.healing_y == frame.healing_y)
        {
            return false;
        }
        self.descent.rotate_left(1);
        self.descent[2] = frame;
        true
    }

    pub(super) fn hold_time(&self, start: f64, rush: bool) -> f64 {
        if let Some(deadline) = self.release_by {
            return deadline - start;
        }
        // Median release-to-contact was 462 ms. Bound the hold even
        // when the hook was outside the calibrated range.
        if rush {
            RUSH_HOLD
        } else {
            self.prediction.map_or(physics::fast::HOLD, |(p, _)| {
                if p.fast() {
                    // The high-speed fit is conditional on the existing
                    // release policy. It must not move its own deadline.
                    return physics::fast::HOLD;
                }
                (self.fit_time - start + p.seconds - 0.462)
                    .clamp(crate::control::planner::MIN_RELEASE, MAX_SWING_HOLD)
            })
        }
    }

    // When coins cover the crosses for a few images, compare their
    // reappearance to the last real overlap and the intervening pose.
    pub(super) fn resumed_ascent(&self, scene: &Scene, prev: Frame, f: Frame) -> bool {
        let Some(last) = self.overlap else {
            return false;
        };
        let (Some((_, a)), Some((_, b)), Some(first), Some(y)) =
            (last.feet, prev.feet, last.healing_y, f.healing_y)
        else {
            return false;
        };
        f.t - last.t <= HEALING_TRACE_SECONDS
            && last.t < prev.t
            && f.hook.is_none()
            && prev.hook.is_none()
            && prev.healing_y.is_none()
            && last.face.zip(prev.face).is_some_and(|(u, v)| u.1 > v.1)
            && b < a
            && y < first
            && y.abs_diff(b) <= 30
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= 746)
    }

    // The first two crosses cannot yet supply a three-sample trace. Bridge
    // only the transition from a high, visible pose to a matching flash.
    // This describes the observation only. The swing transition owns
    // the release deadline even when the flash straddles it.
    pub(in crate::control) fn apex_flash(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        tracking: bool,
    ) -> bool {
        let [a, mut b, f] = *recent;
        // When the cross first overlaps a measured rising foot, use
        // that foot as the prior pose without erasing the raw marker.
        if tracking
            && let (Some((_, foot)), Some(y), Some(now)) = (b.feet, b.healing_y, f.healing_y)
            && b.face.is_some()
            && foot.abs_diff(y) <= 30
            && (0..=35).contains(&(y - now))
        {
            b.healing_y = None;
        }
        let (Some((_, face)), Some((_, feet)), Some(y)) = (a.face, a.feet, f.healing_y) else {
            return false;
        };
        if !self.hook_at_edge
            || self.prediction.is_none()
            || f.face.is_some()
            || f.feet.is_some()
            || scene.hp <= 0
            || scene.rush > 0
            || f.t - a.t > 0.080
            || a.healing_y.is_some()
            || recent.iter().any(|r| r.hook.is_some())
            || !f
                .motion
                .speed
                .is_some_and(|v| (400.0..=1150.0).contains(&v))
            || face > 305
            || feet.abs_diff(y) > 30
            || !scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && (m.left..m.right).contains(&physics::ROOT_X))
        {
            return false;
        }
        match (b.face, b.feet, b.healing_y) {
            (Some((_, prev)), Some((_, foot)), None) => prev <= face && foot.abs_diff(y) <= 30,
            (None, None, Some(prev)) => self.following_heal && prev.abs_diff(y) <= 15,
            _ => false,
        }
    }
}

impl Flight {
    pub(super) fn attached(&self, recent: &[Frame; 3]) -> bool {
        if self.evidence.policy.tracking {
            self.evidence.latch
        } else {
            physics::attached(recent)
        }
    }

    pub(in crate::control) fn latch(&mut self, f: Frame, rush: bool) {
        self.airborne = true;
        self.incoming = None;
        let origin = self
            .fit_sample
            .take()
            .filter(|a| {
                f.t - a.t <= 0.080
                    && a.hook
                        .zip(f.hook)
                        .is_some_and(|(u, v)| (0..=55).contains(&(u.0 - v.0)))
            })
            .unwrap_or(f);
        self.swing = Some(Swing {
            latched_at: f.t,
            owned: self.held.is_some_and(|(a, _)| {
                matches!(
                    a,
                    crate::control::Action::Grapple | crate::control::Action::Transfer
                )
            }),
            release_by: None,
            marker_support: None,
            handoff: None,
            rise: None,
            fit_time: origin.t,
            prediction: origin
                .hook
                .zip(origin.motion.speed)
                .and_then(|((x, _), v)| {
                    physics::trajectory(v, Some(x)).or_else(|| {
                        let (
                            crate::control::Action::Grapple | crate::control::Action::Transfer,
                            start,
                        ) = self.held?
                        else {
                            return None;
                        };
                        let fit = self.evidence.learned?.profile.motion?.swing?;
                        if rush || f.t < start || origin.t < start {
                            return None;
                        }
                        fit.predict(v, x, physics::fast::HOLD - (origin.t - start))
                    })
                }),
            highest: f.face.map(|p| p.1),
            hook_at_edge: false,
            following_heal: false,
            overlap: None,
            during_rush: false,
            descent: [Frame::default(); 3],
        });
        self.attempted = false;
    }
}
