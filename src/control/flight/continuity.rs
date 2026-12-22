//! All owned, confirmed swings use one hold/release transition. Pose,
//! hook and marker observations supply evidence without sending input.
use super::{
    Action, Bridge, Decision, Flight, Frame, Scene, State, Swing, belief::Visibility, planner,
};
use crate::control::{history, learning::Forecast};
use crate::physics::{self, ROOT_X};
use crate::vision::kind::{GAP, LASER};

// Both clocks are integer microseconds. A 60 Hz interval can be
// either 16,666 or 16,667 microseconds after quantization.
fn within_tick(elapsed: f64) -> bool {
    (0.0..=16_667.).contains(&(elapsed * 1e6).round())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SwingEvidence {
    Pose,
    Hook,
    MarkerLost(&'static str),
    MarkerExpired,
    Apex,
    Marker,
    PhaseMarker,
    FirstMarker,
    Grace,
    Height(i32),
    Bridge,
}

/// A marker acquired during a measured swing. The height bias is in
/// pixels relative to the original fitted trajectory, frozen on exit.
/// A visibility change must never turn a predicted point into a sample.
#[derive(Clone, Copy)]
pub(super) struct MarkerTrack {
    t: f64,
    bias: f64,
    paired: bool,
}

/// Without a fitted swing, keep the last measured pose and its cross.
/// A pair requires distinct, rising observations of all three landmarks.
#[derive(Clone, Copy)]
pub(super) struct MeasuredRise {
    t: f64,
    face: i32,
    foot: i32,
    cross: i32,
    paired: bool,
}

// A distinct sample can arrive after one duplicate. The context-specific
// p95 observation interval and p99 repeat interval (µs) come from
// calibration/fit.rs. Only the latter can justify holding on a duplicate.
fn within_observation(last: f64, now: f64, m: Forecast) -> bool {
    now > last && (now - last) * 1e6 <= f64::from(m.interval_us + m.repeat_us)
}

impl Swing {
    // The corrected speed is a local estimate. It cannot supply a
    // calibrated trajectory for an unsupported launch. Instead, track
    // the measured rotation before and after the hook clips, leaving
    // the original release schedule and landing support untouched.
    fn observe_rise(&mut self, d: &Decision, m: Forecast) {
        let f = d.frame;
        let e = d.evidence.support;
        if !self.owned || d.rush || self.during_rush || e.hook == Visibility::Contradiction {
            self.rise = None;
            return;
        }
        let (Some((_, face)), Some((_, foot))) = (f.face, f.feet) else {
            return;
        };
        if !e.distinct {
            // A repeated marker cannot refresh an observation. If the
            // full body moves back down, retire the old ascent as well.
            if self.rise.is_some_and(|p| foot > p.foot || face > p.face) {
                self.rise = None;
            }
            return;
        }
        let last = self.rise.take();
        let Some(cross) = f.healing_y else { return };
        if !matches!(
            e.hook,
            Visibility::Measured | Visibility::Clipped | Visibility::Exited
        ) || !e.overlap
            || !e.rising
            || f.grounded()
            || (f64::from(foot - cross) - m.cross_offset).abs() > m.profile.cross_spread
        {
            return;
        }
        let paired = last.is_some_and(|p| {
            within_observation(p.t, f.t, m)
                && face < p.face
                && foot < p.foot
                && cross < p.cross
                && f64::from(p.cross - cross) <= m.profile.cross_step
        });
        self.rise = Some(MeasuredRise {
            t: f.t,
            face,
            foot,
            cross,
            paired,
        });
    }

    // Only an observed exit can pass support to a marker. A fresh pair
    // is needed to begin, then every distinct cross must keep rising
    // within measured p99 travel (px). Repeats consume time only.
    fn rise_evidence(&self, d: &Decision, prev: Frame) -> Option<SwingEvidence> {
        let m = d.evidence.learned.filter(|m| m.schema >= 4)?;
        let pair = self.rise.filter(|p| p.paired)?;
        let f = d.frame;
        let e = d.evidence.support;
        let ongoing = self.marker_support.filter(|&t| t > pair.t);
        let last = ongoing.unwrap_or(pair.t);
        let previous = if ongoing.is_some() {
            prev.healing_y
        } else {
            Some(pair.cross)
        };
        let Some(y) = f.healing_y else {
            return Some(SwingEvidence::MarkerLost("marker-missing"));
        };
        // A surviving landmark must stay near the last measured body
        // offset, even if the marker itself repeated. This check uses
        // the fitted overlap spread (px) and never estimates a landing.
        let agrees = |old: i32, now: i32| {
            now < old && f64::from((old - now).abs_diff(pair.cross - y)) <= m.profile.cross_spread
        };
        if f.hook.is_some()
            || f.face.is_some_and(|(_, v)| !agrees(pair.face, v))
            || f.feet.is_some_and(|(_, v)| !agrees(pair.foot, v))
        {
            return Some(SwingEvidence::MarkerLost("marker-height"));
        }
        if !e.distinct {
            return Some(
                if ongoing.is_some() && previous == Some(y) && m.recent(f.t - last) {
                    SwingEvidence::Grace
                } else {
                    SwingEvidence::MarkerExpired
                },
            );
        }
        if !within_observation(last, f.t, m) || (ongoing.is_none() && !e.overlap) {
            return Some(SwingEvidence::MarkerExpired);
        }
        Some(
            if e.rising
                && previous.is_some_and(|v| v > y && f64::from(v - y) <= m.profile.cross_step)
            {
                SwingEvidence::Marker
            } else {
                SwingEvidence::MarkerLost("marker-motion")
            },
        )
    }

    // Estimate support for waiting after key-up. The projected heights
    // cannot renew a measurement or supply a launch position.
    fn released_bridge(
        &self,
        recent: &[Frame; 3],
        d: &Decision,
        estimate: &history::Estimate,
    ) -> Option<Bridge> {
        let m = d.evidence.learned?;
        let f = d.frame;
        // A marker can expire for holding before the next distinct
        // image. Only preserve a coast while that observation is due.
        if m.schema >= 3
            && self
                .marker_support
                .is_some_and(|t| within_observation(t, f.t, m))
            && let Some(expected) = estimate.healing
        {
            return match f.healing_y {
                None => Some(Bridge::Pose),
                Some(y) if f64::from(expected.abs_diff(y)) <= m.profile.cross_step => {
                    Some(Bridge::Healing)
                }
                _ => None,
            };
        }
        // A pickup or blink can mask the entire pose before the cross
        // or next lamp enters view. Age against a real full pose.
        if !(d.evidence.recent_heal || (m.schema >= 3 && d.evidence.blink)) {
            return None;
        }
        let last = recent[..2]
            .iter()
            .rfind(|r| r.face.is_some() && r.feet.is_some())?;
        if last.t < self.latched_at || !within_observation(last.t, f.t, m) {
            return None;
        }
        let foot = estimate.feet?;
        if let Some(y) = f.healing_y {
            let err = f64::from(y - foot) + m.cross_offset;
            return (err.abs() <= m.profile.cross_spread + m.profile.cross_step)
                .then_some(Bridge::Healing);
        }
        if f.face.is_none() && f.feet.is_none() {
            return ((f.t - last.t) * 1e6 <= f64::from(m.interval_us)).then_some(Bridge::Pose);
        }
        // During a partial blink, the surviving landmark must agree
        // with both the last measured body offset and the extrapolation.
        // Until enough blink labels exist, use the cross-to-shoe spread
        // in pixels as a conservative tolerance for a wait only.
        let body = last.feet?.1 - last.face?.1;
        (m.schema >= 3
            && f.feet
                .is_none_or(|(_, y)| f64::from(foot.abs_diff(y)) <= m.profile.cross_spread)
            && f.face.is_none_or(|(_, y)| {
                f64::from((foot - y).abs_diff(body)) <= m.profile.cross_spread
            }))
        .then_some(Bridge::Pose)
    }

    // Track the cross even while a visible hook or pose wins the hold.
    // Seed from a true overlap. After the shoes disappear, only distinct
    // observations agreeing with the hook and curve can carry it forward.
    fn pair_marker(&mut self, d: &Decision) {
        let Some(m) = d.evidence.learned.filter(|m| m.schema >= 3) else {
            return;
        };
        if m.schema >= 4 && self.prediction.is_none() {
            self.observe_rise(d, m);
            return;
        }
        let e = d.evidence.support;
        let t = d.frame.t;
        // Once the body itself is visible after exit, a later occlusion
        // must use that fresh pose, not the pre-exit hook residual.
        let visible_after_exit =
            e.hook == Visibility::Exited && d.frame.face.is_some() && d.frame.feet.is_some();
        if !self.owned
            || self.prediction.is_none()
            || d.rush
            || e.hook == Visibility::Contradiction
            || visible_after_exit
        {
            self.handoff = None;
            return;
        }
        if !matches!(e.hook, Visibility::Measured | Visibility::Clipped)
            || d.frame.hook.is_none()
            || !e.distinct
        {
            return;
        }
        let previous = self
            .handoff
            .take()
            .filter(|p| within_observation(p.t, t, m));
        let Some(bias) = e.height_error else { return };
        let p = m.profile;
        // The fit exports p97.5 absolute overlap error and p99 marker
        // travel in pixels. Allow one such step on first acquisition.
        // Require a second distinct sample before trusting the residual.
        if e.aligned
            && d.frame.healing_y.is_some()
            && bias.abs() <= p.cross_spread + p.cross_step
            && e.motion_error.is_some_and(|err| err.abs() <= p.cross_step)
            && (e.overlap || previous.is_some())
        {
            self.handoff = Some(MarkerTrack {
                t,
                bias,
                paired: previous.is_some_and(|last| (bias - last.bias).abs() <= p.cross_spread),
            });
        }
    }

    // The visible-hook residual is a local reference for the rotating
    // sprite. It must not drift toward a different cross after clipping.
    fn handoff_evidence(&self, d: &Decision) -> Option<SwingEvidence> {
        let m = d.evidence.learned.filter(|m| m.schema >= 3)?;
        let track = self.handoff.filter(|p| p.paired)?;
        let f = d.frame;
        let e = d.evidence.support;
        let continuing = self.marker_support.filter(|&t| t > track.t);
        let last = continuing.unwrap_or(track.t);
        // A stale or absent cross cannot start this handoff. In that
        // case the independent short pose bridge still gets its normal
        // check (live-26 run 4). Once engaged, expiry requires key-up.
        if continuing.is_none() && (!e.distinct || !within_observation(last, f.t, m)) {
            return None;
        }
        if !e.distinct {
            return Some(if m.recent(f.t - last) {
                SwingEvidence::Grace
            } else {
                SwingEvidence::MarkerExpired
            });
        }
        let p = m.profile;
        Some(if !within_observation(last, f.t, m) {
            SwingEvidence::MarkerExpired
        } else if f.healing_y.is_none()
            || f.hook.is_some()
            || self
                .prediction
                .is_none_or(|(curve, _)| f.t - self.fit_time >= curve.seconds)
        {
            SwingEvidence::MarkerLost("marker-missing")
        } else if e
            .motion_error
            .is_none_or(|err| !err.is_finite() || err.abs() > p.cross_step)
            || !(e.rising || (continuing.is_some() && e.aligned))
        {
            SwingEvidence::MarkerLost("marker-motion")
        } else if e
            .height_error
            .is_none_or(|err| !err.is_finite() || (err - track.bias).abs() > p.cross_spread)
            || (continuing.is_none() && !e.aligned)
        {
            SwingEvidence::MarkerLost("marker-height")
        } else {
            SwingEvidence::Marker
        })
    }

    // A short run of measured leftward motion can sustain a known catch
    // while the lamp-relative tracker warms up or Rush hides the lamp.
    // No frame in this window may predate the shot. A duplicate can
    // consume the last measurement's grace, never renew it.
    fn moving_hook(recent: &[Frame; 3], start: f64, d: &Decision) -> bool {
        let [a, b, f] = *recent;
        if !physics::tracking_hook(recent) || a.t < start {
            return false;
        }
        let credible = d.evidence.learned.map_or_else(
            || within_tick(f.t - b.t),
            |m| {
                // A repeat consumes real time, but an unchanged measured
                // attachment does not expire at a nominal tick boundary.
                let age =
                    if !d.evidence.support.hook_age.is_finite() || (d.rush && f.anchor.is_none()) {
                        // Three raw hooks bound this sequence even when the Rush
                        // wipe removes every lamp from the attachment tracker.
                        f.t - b.t
                    } else {
                        d.evidence.support.hook_age.max(f.t - b.t)
                    };
                m.recent(age) && b.anchor == f.anchor && !d.evidence.ambiguous
            },
        );
        if !(a.t < b.t && b.t < f.t) || (b.hook == f.hook && !credible) {
            return false;
        }
        // When the same lamp is visible twice, check relative motion.
        // Legacy fallback for unfitted profiles: X <= 240 px approaches
        // the left crop at X 209. Allow 9 px of centroid error there
        // versus 5 px centrally and a 75 px maximum attachment offset.
        if let (Some(l), Some(x), Some((u, y0)), Some((v, y1))) =
            (b.anchor, f.anchor, b.hook, f.hook)
        {
            let tolerance = if v <= 240 { 9 } else { 5 };
            let side = d.evidence.learned.is_some_and(|m| {
                let p = m.profile;
                a.hook.zip(a.anchor).is_some_and(|((ax, ay), al)| {
                    (f64::from(ay) - p.hook_row).abs() <= p.row_error
                        && f64::from((ax - al).abs_diff(u - l)) <= p.hook_drift
                        && f64::from((u - l).abs_diff(v - x)) <= p.hook_drift
                        && f64::from(x.abs_diff(v)) <= p.hook_offset + p.hook_drift
                        && !d.evidence.ambiguous
                })
            });
            let aligned = d
                .evidence
                .learned
                .and_then(|m| m.profile.measured.map(|fit| (m, fit)))
                .map_or_else(
                    || (l - x).abs_diff(u - v) <= tolerance && (x.abs_diff(v) <= 75 || side),
                    |(m, fit)| {
                        let drift = crate::model::measured::relative_motion((u, y0, l), (v, y1, x));
                        fit.contact(drift) > 0.5
                            && f64::from(x.abs_diff(v))
                                <= m.profile.hook_offset + m.profile.hook_drift
                    },
                );
            if !aligned {
                return false;
            }
        }
        true
    }

    // A heal may begin after a witnessed exit. Register the first
    // marker against the last two real poses and their fitted travel.
    // Neither a particular apex height nor the floor determines whether
    // the attachment is still plausible.
    fn first_marker(&self, d: &Decision, recent: &[Frame; 3]) -> Option<SwingEvidence> {
        let m = d.evidence.learned?;
        let p = m.profile.recovery?;
        let (curve, _) = self.prediction?;
        let [a, b, f] = *recent;
        let e = d.evidence.support;
        if !self.owned
            || self.during_rush
            || d.rush
            || !d.evidence.recent_heal
            || e.hook != Visibility::Exited
            || !e.distinct
            || f.hook.is_some()
            || a.t < self.latched_at
            || !within_observation(b.t, f.t, m)
            || !within_observation(a.t, b.t, m)
            || b.healing_y.is_some()
            || a.face?.1 <= b.face?.1
            || a.feet.is_none()
            || b.grounded()
            || f.t - self.fit_time >= curve.seconds
            || self.marker_support.is_some()
            || !d.evidence.progress.is_some_and(|n| n > 0)
        {
            return None;
        }
        let shoe = f64::from(b.feet?.1);
        let delta = curve.feet_y(f.t - self.fit_time) - curve.feet_y(b.t - self.fit_time);
        let measured = f64::from(f.healing_y?) + p.cross_offset[0];
        if delta > 0.
            || (measured - shoe - delta).abs() > p.cross_spread[0]
            || (measured - curve.feet_y(f.t - self.fit_time)).abs()
                > p.cross_spread[0] + m.profile.cross_spread
        {
            return None;
        }
        Some(SwingEvidence::FirstMarker)
    }

    fn marker_evidence(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        d: Decision,
        estimate: &history::Estimate,
    ) -> Option<SwingEvidence> {
        let e = d.evidence.support;
        let f = d.frame;
        if let Some(signal) = self.handoff_evidence(&d) {
            return Some(signal);
        }
        if self.prediction.is_none()
            && let Some(signal) = self.rise_evidence(&d, recent[1])
        {
            return Some(signal);
        }
        if let Some(signal) = self.first_marker(&d, recent) {
            return Some(signal);
        }
        // Compatibility fallback without paired measurements. A gap to
        // within 5 px of the right crop, or a shielded beam extending
        // 100 px ahead, permits the older 30 px shoe-overlap check.
        let exposed = scene.objects().iter().any(|m| {
            m.left <= ROOT_X
                && ((m.kind == GAP && m.right >= 746)
                    || (m.kind == LASER
                        && m.right >= ROOT_X + 100
                        && estimate.recently_shielded
                        && e.overlap
                        && recent[1]
                            .feet
                            .zip(recent[1].healing_y)
                            .is_some_and(|(foot, y)| foot.1.abs_diff(y) <= 30)))
        });
        let following = self
            .marker_support
            .is_some_and(|t| f.t - t <= super::HEALING_TRACE_SECONDS);
        let compatible =
            e.aligned || (self.prediction.is_none() && e.rising && (e.overlap || following));
        // Attachment is conditional on pose continuity. Hazard and
        // shield value are separate inputs to route scoring.
        let tracked = d.evidence.learned.is_some_and(|m| {
            let p = m.profile;
            e.rising
                && e.overlap
                && e.aligned
                && e.height_error
                    .is_some_and(|x| x.abs() <= p.cross_spread + p.cross_step)
                && e.motion_error.is_some_and(|x| x.abs() <= p.cross_step)
                && recent[1].feet.zip(f.healing_y).is_some_and(|(a, b)| {
                    (f64::from(a.1 - b) - m.cross_offset).abs() <= p.cross_spread + p.cross_step
                })
        });
        if compatible
            && (following || (exposed && e.rising) || tracked)
            && f.healing_y.is_some()
            && e.distinct
        {
            return Some(SwingEvidence::Marker);
        }
        let last = self.marker_support?;
        // At the apex, raw rise may slow well before the initial swing
        // fit predicts. A post-latch speed observation can support the
        // marker, but it never changes the hold or landing deadline.
        if following
            && e.distinct
            && e.rising
            && !e.aligned
            && !d.evidence.blink
            && scene
                .objects()
                .iter()
                .filter(|v| v.kind == crate::vision::kind::HEALING)
                .count()
                == 1
            && scene
                .find(crate::vision::kind::HEALING)
                .is_some_and(|v| v.quality > 0)
            && let Some(first) = e.first_cross
            && let Some(m) = d.evidence.learned.filter(|m| m.handoff.phase)
            && within_observation(last, f.t, m)
            && let Some(((t, prior), y)) = e.previous_cross.zip(f.healing_y)
            && t == last
            && prior > y
            && f.hook.is_none()
            && self.prediction.is_some_and(|(p, _)| !p.fast())
            && self
                .phase
                .supports(m, self.fit_time, first, (last, prior), (f.t, y))
        {
            return Some(SwingEvidence::PhaseMarker);
        }
        // Between the first marker and a complete three-sample trace,
        // require fresh observed movement compatible with the fitted rise.
        if let Some(m) = d.evidence.learned
            && let Some(r) = m.profile.recovery
            && let Some((curve, _)) = self.prediction
            && within_observation(last, f.t, m)
            && e.distinct
            && let Some(((t, a), b)) = e.previous_cross.zip(f.healing_y)
            && t == last
            && e.height_error.is_none()
            && a > b
            && f.hook.is_none()
        {
            let travel = curve.feet_y(last - self.fit_time) - curve.feet_y(f.t - self.fit_time);
            if travel >= 0.
                && (f64::from(a - b) - travel).abs() <= r.cross_spread[0]
                && f64::from(a - b) <= r.cross_speed[0] * (f.t - last + 1. / 60.)
            {
                return Some(SwingEvidence::Marker);
            }
        }
        let age = f.t - last;
        Some(
            if !e.distinct
                && d.evidence
                    .learned
                    .map_or_else(|| within_tick(age), |m| m.recent(age))
            {
                SwingEvidence::Grace
            } else if e.distinct {
                SwingEvidence::MarkerLost("marker-separated")
            } else {
                SwingEvidence::MarkerExpired
            },
        )
    }
}

impl Flight {
    pub(in crate::control) fn freeze_release(&mut self, d: &Decision) {
        let rush = d.rush;
        if let (Some(s), Some((Action::Grapple | Action::Transfer, start))) =
            (&mut self.swing, self.held)
            && (d.evidence.learned.is_some()
                || s.release_by.is_some()
                || s.following_heal
                || d.frame.healing_y.is_some())
        {
            let due = start + s.hold_time(start, rush);
            s.release_by = Some(if rush {
                due.min(start + super::swing::RUSH_HOLD)
            } else {
                due
            });
        }
    }

    /// Once Space is up, only a measured height can re-enter route
    /// planning. A pose bridge alone can keep a coast, never a hold.
    pub(in crate::control) fn coast_hidden(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        d: Decision,
        estimate: history::Estimate,
    ) -> Option<Decision> {
        if self.held.is_some() {
            return None;
        }
        if self.tracking_marker() {
            return self.coast_measured(scene, recent, d);
        }
        // A deliberate floor release at the first marker need not erase
        // an already verified flight. This path can only coast. Never
        // renew the release deadline or the clock of a repeated marker.
        if let Some(m) = d.evidence.learned
            && let Some(r) = m.profile.recovery
            && !self.attempted
            && scene.hp > 0
            && scene.rush < 0
            && d.frame.hook.is_none()
            && let Some(s) = self.swing.as_mut()
            && s.owned
            && s.following_heal
            && let (Some(up), Some(last)) = (self.released, s.marker_support)
            && last >= up
            && s.release_by.is_some_and(|t| d.frame.t < t)
            && let (Some(y), Some(z)) = (recent[1].healing_y, d.frame.healing_y)
            && within_observation(last, d.frame.t, m)
            && (if y == z {
                m.recent(d.frame.t - last)
            } else {
                f64::from(z.abs_diff(y))
                    <= r.cross_speed[usize::from(z > y)] * (d.frame.t - last + 1. / 60.)
            })
        {
            if y != z {
                s.marker_support = Some(d.frame.t);
            }
            return Some(d.set(State::Releasing, Action::Wait, "coast"));
        }
        if d.evidence
            .learned
            .is_some_and(|m| m.profile.measured.is_some())
            && !self.attempted
            && scene.hp > 0
            && scene.rush < 0
            && d.frame.hook.is_none()
            && d.frame.active
            && let Some(s) = self.swing.as_mut()
            && s.owned
            && !s.following_heal
            && s.hook_at_edge
            && self.released.is_some_and(|up| up >= s.latched_at)
            && let Some((curve, _)) = s.prediction
            && d.frame.t - s.fit_time < curve.seconds
            && let Some(bridge) = s.released_bridge(recent, &d, &estimate)
        {
            s.following_heal = bridge == Bridge::Healing;
            return Some(d.set(State::Releasing, Action::Wait, "coast"));
        }
        if let Some(y) = self.healing_height(scene, recent) {
            return Some(self.update(scene, recent, d, y));
        }
        if self.bridge_support(scene, recent, &estimate)? == Bridge::Healing {
            self.swing.as_mut()?.following_heal = true;
        }
        Some(d.set(State::Releasing, Action::Wait, "coast"))
    }

    // Measurements can support continuity but cannot change the shot,
    // its release schedule or the logical key here.
    fn hidden_support(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        d: Decision,
        estimate: &history::Estimate,
        start: f64,
    ) -> Option<SwingEvidence> {
        let s = self.swing.as_ref()?;
        let e = d.evidence.support;
        match e.hook {
            Visibility::Contradiction => return None,
            Visibility::Measured | Visibility::Clipped => return Some(SwingEvidence::Hook),
            Visibility::Repeated => {
                // The support age is measured from the last distinct
                // hook/lamp pair. A second duplicate cannot reset it.
                return d
                    .evidence
                    .learned
                    .filter(|m| m.schema >= 6 && m.recent(e.hook_age))
                    .filter(|_| !d.evidence.ambiguous && d.frame.hook.is_some())
                    .map(|_| SwingEvidence::Hook);
            }
            Visibility::Exited if scene.hp > 0 && scene.rush < 0 => {
                if let Some(marker) = s.marker_evidence(scene, recent, d, estimate) {
                    return Some(marker);
                }
            }
            Visibility::Missing if Swing::moving_hook(recent, start, &d) => {
                return Some(SwingEvidence::Hook);
            }
            _ => {}
        }
        if s.apex_flash(scene, recent, self.evidence.policy.tracking) {
            return Some(SwingEvidence::Apex);
        }
        if let Some(y) = self.healing_height(scene, recent) {
            return Some(SwingEvidence::Height(y));
        }
        self.bridge_support(scene, recent, estimate)
            .map(|_| SwingEvidence::Bridge)
    }

    pub(in crate::control) fn reconcile(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        d: Decision,
        estimate: history::Estimate,
    ) -> Option<Decision> {
        let (Action::Grapple | Action::Transfer, start) = self.held? else {
            return None;
        };
        let s = self.swing.as_mut()?;
        if !s.owned
            || s.latched_at < start
            || !self.airborne
            || d.evidence.landing_confirmed(recent)
        {
            return None;
        }
        if matches!(
            d.evidence.support.hook,
            Visibility::Exited | Visibility::Clipped
        ) {
            s.hook_at_edge = true;
        }
        let signal = self.hidden_support(scene, recent, d, &estimate, start);
        if d.evidence.support.hook == Visibility::Clipped
            && d.frame.healing_y.is_none()
            && estimate
                .healing
                .zip(estimate.feet)
                .is_some_and(|(y, foot)| y.abs_diff(foot) <= 45)
        {
            self.swing.as_mut()?.following_heal = true;
        }
        self.continue_swing(scene, recent, d, start, signal)
    }

    // Visible poses and every source of occlusion evidence converge
    // here. No evidence can renew the latch or advance its fit clock.
    pub(super) fn continue_swing(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        mut d: Decision,
        start: f64,
        signal: Option<SwingEvidence>,
    ) -> Option<Decision> {
        // Rush can shorten a previously frozen schedule on this very
        // observation. Do not wait until the post-decision trace update.
        if d.evidence.learned.is_some() && d.rush {
            self.freeze_release(&d);
        }
        let s = self.swing.as_mut()?;
        let f = d.frame;
        let v3 = d.evidence.learned.is_some_and(|m| m.schema >= 3);
        s.pair_marker(&d);
        // A contradictory hook retires the swing, even on the release
        // frame. During Rush the wipe clips the lamp independently of
        // a visible body. Preserve the established full-pose path there.
        if d.evidence.support.hook == Visibility::Contradiction
            && (signal != Some(SwingEvidence::Pose) || (v3 && !d.rush))
        {
            self.swing = None;
            self.attempted = true;
            return Some(self.release(d, State::Falling, "hook-separated"));
        }
        let held = f.t - start;
        let limit = s.hold_time(start, d.rush);
        let release_by = s.release_by.unwrap_or(start + limit);
        let fixed_release = s.prediction.is_some_and(|(p, _)| p.fast());
        let due = limit - held;
        let apex = signal == Some(SwingEvidence::Apex);
        if apex {
            s.following_heal = true;
        }
        // Only the Phase 5 comparison policy allows a two-tick apex
        // flash. A frozen deadline and the absolute cap always win.
        let grace = if apex && !d.evidence.policy.continuity {
            2. / 60.
        } else {
            0.
        };
        let expired = due + grace <= 0.
            || held >= super::swing::MAX_SWING_HOLD
            || s.release_by.is_some_and(|t| f.t >= t);
        // Phase 5 includes the final measured landing on the key-up row.
        // Phase 5.5 ends forecasting before the due observation.
        if expired {
            if !d.evidence.policy.continuity
                && let Some(SwingEvidence::Height(y)) = signal
            {
                s.following_heal = true;
                let _ = self.record_motion(scene, recent, &mut d, y);
            }
            return Some(self.release(d, State::Releasing, "swing-release"));
        }
        if d.evidence.learned.is_some_and(|m| m.schema >= 7) && signal != Some(SwingEvidence::Pose)
        {
            d.recovery = super::RecoveryTrace {
                reason: match signal {
                    Some(SwingEvidence::FirstMarker) => "first-marker",
                    Some(SwingEvidence::Marker) => "marker-track",
                    Some(SwingEvidence::PhaseMarker) => "phase-marker",
                    Some(SwingEvidence::Hook) => "attached-hook",
                    Some(SwingEvidence::MarkerExpired) => "marker-expired",
                    Some(SwingEvidence::MarkerLost(reason)) => reason,
                    Some(SwingEvidence::Grace) => "marker-repeat",
                    _ => "swing-support",
                },
                age: Some(held),
                remaining: Some(due),
                support_age: Some(if signal == Some(SwingEvidence::Hook) {
                    d.evidence.support.hook_age
                } else {
                    d.evidence.support.cross_age
                })
                .filter(|v| v.is_finite()),
            };
        }
        let evidence = signal?;
        let reason = match evidence {
            SwingEvidence::Pose => {
                if !d.rush
                    && let Some(v) = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v))
                    // The extended curve was fitted only with the fixed
                    // high-speed hold. An earlier release has no support.
                    && s.prediction.is_some_and(|(p,_)|!p.fast())
                {
                    let min = (planner::MIN_RELEASE - held).max(0.);
                    d.plan = planner::airborne(
                        scene,
                        d,
                        v,
                        f.t - s.fit_time,
                        s.prediction,
                        None,
                        Some((min, due)),
                    );
                    if !v3 && d.plan.is_some_and(|p| p.now() == Action::Release) {
                        return Some(self.release(d, State::Releasing, "planned-release"));
                    }
                }
                "attached"
            }
            SwingEvidence::FirstMarker => {
                s.marker_support = Some(f.t);
                s.following_heal = true;
                // Releasing on an unobstructed floor was safe at live-39/2
                // 2358. Score the remaining landing interval separately.
                // Keep the flight, its evidence and its original deadline.
                if !fixed_release
                    && held >= planner::MIN_RELEASE
                    && let (Some(speed), Some((curve, margin))) = (f.motion.speed, s.prediction)
                    && d.anchor.is_none()
                    && !scene
                        .objects()
                        .iter()
                        .any(|v| matches!(v.kind, GAP | LASER | crate::vision::kind::OBSTACLE))
                {
                    let remaining = curve.seconds - (f.t - s.fit_time);
                    let landing = super::route::project(scene, speed, remaining, margin);
                    let early = super::route::project(scene, speed, remaining - due, margin);
                    if early.clear
                        && landing.clear
                        && f.support
                            .is_some_and(|(l, r)| l <= ROOT_X && r >= landing.x)
                    {
                        d.landing = Some((early.x, true));
                        d.recovery.reason = "marker-clear-floor";
                        return Some(self.release(d, State::Releasing, "planned-release"));
                    }
                }
                "healing-swing"
            }
            SwingEvidence::MarkerExpired => {
                s.following_heal = false;
                // Only a timeout may carry the last measured timestamp
                // into a wait after release. A contradiction revokes it.
                if !v3 {
                    s.marker_support = None;
                }
                return Some(self.release(d, State::Releasing, "marker-expired"));
            }
            SwingEvidence::MarkerLost(reason) => {
                s.following_heal = false;
                s.marker_support = None;
                return Some(self.release(d, State::Releasing, reason));
            }
            SwingEvidence::Hook => {
                s.hook_at_edge |= f.hook.is_some_and(|(x, _)| x <= 240);
                "tracking-hook"
            }
            SwingEvidence::Grace => "healing-grace",
            SwingEvidence::Marker
            | SwingEvidence::PhaseMarker
            | SwingEvidence::Apex
            | SwingEvidence::Height(_)
            | SwingEvidence::Bridge => {
                s.following_heal = true;
                if matches!(evidence, SwingEvidence::Marker | SwingEvidence::PhaseMarker) {
                    s.marker_support = Some(f.t);
                } else if let SwingEvidence::Height(y) = evidence {
                    let _ = self.record_motion(scene, recent, &mut d, y);
                }
                "healing-swing"
            }
        };
        let mut hold = d.set(State::Grappling, Action::Hold, reason);
        if v3 && !fixed_release && planner::rank::attached(scene, &mut hold, start, release_by) {
            return Some(self.release(hold, State::Releasing, "planned-release"));
        }
        Some(hold)
    }
}
