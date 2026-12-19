//! All owned, confirmed swings use one hold/release transition. Pose,
//! hook and marker observations supply evidence without sending input.
use super::{
    Action, Bridge, Decision, Flight, Frame, Scene, State, Swing, belief::Visibility, planner,
};
use crate::control::history;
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
    MarkerLost,
    Apex,
    Marker,
    Grace,
    Height(i32),
    Bridge,
}

impl Swing {
    // A short run of measured leftward motion can sustain a known catch
    // while the lamp-relative tracker warms up or Rush hides the lamp.
    // No frame in this window may predate the shot. A duplicate can
    // consume the last measurement's grace, never renew it.
    fn moving_hook(recent: &[Frame; 3], start: f64) -> bool {
        let [a, b, f] = *recent;
        if !physics::tracking_hook(recent) || a.t < start {
            return false;
        }
        if !(a.t < b.t && b.t < f.t) || (b.hook == f.hook && !within_tick(f.t - b.t)) {
            return false;
        }
        // When the same lamp is visible twice, check relative motion. Clipping
        // biases the hook center near the left boundary.
        if let (Some(l), Some(x), Some((u, _)), Some((v, _))) = (b.anchor, f.anchor, b.hook, f.hook)
        {
            let tolerance = if v <= 240 { 9 } else { 5 };
            if (l - x).abs_diff(u - v) > tolerance || x.abs_diff(v) > 75 {
                return false;
            }
        }
        true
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
        // A disappearing shield is neither loss of contact nor evidence
        // of a catch. Follow the observed rotation across the screen edge.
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
        let following = self.marker_support.is_some_and(|t| f.t - t <= 0.080);
        let compatible =
            e.aligned || (self.prediction.is_none() && e.rising && (e.overlap || following));
        if compatible && (following || (exposed && e.rising)) && f.healing_y.is_some() && e.distinct
        {
            return Some(SwingEvidence::Marker);
        }
        let last = self.marker_support?;
        Some(if !e.distinct && within_tick(f.t - last) {
            SwingEvidence::Grace
        } else {
            SwingEvidence::MarkerLost
        })
    }
}

impl Flight {
    pub(in crate::control) fn freeze_release(&mut self, d: &Decision) {
        let rush = d.rush;
        if let (Some(s), Some((Action::Grapple | Action::Transfer, start))) =
            (&mut self.swing, self.held)
            && (s.release_by.is_some() || s.following_heal || d.frame.healing_y.is_some())
        {
            let due = start + s.hold_time(start, rush);
            s.release_by = Some(if rush { due.min(start + 0.455) } else { due });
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
            Visibility::Exited if scene.hp > 0 && scene.rush < 0 => {
                if let Some(marker) = s.marker_evidence(scene, recent, d, estimate) {
                    return Some(marker);
                }
            }
            Visibility::Missing if Swing::moving_hook(recent, start) => {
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
            || recent.iter().all(|p| p.grounded() && p.hook.is_none())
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
        let s = self.swing.as_mut()?;
        let f = d.frame;
        // A confirmed break invalidates the trajectory even on the
        // release frame. A visible body remains the ordinary pose source.
        if signal != Some(SwingEvidence::Pose)
            && d.evidence.support.hook == Visibility::Contradiction
        {
            self.swing = None;
            self.attempted = true;
            return Some(self.release(d, State::Falling, "hook-separated"));
        }
        let held = f.t - start;
        let due = s.hold_time(start, d.rush) - held;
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
        let evidence = signal?;
        let reason = match evidence {
            SwingEvidence::Pose => {
                if !d.rush
                    && let Some(v) = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v))
                    && s.prediction.is_some()
                {
                    let min = (0.45 - held).max(0.);
                    d.plan = planner::airborne(
                        scene,
                        d,
                        v,
                        f.t - s.fit_time,
                        s.prediction,
                        None,
                        Some((min, due)),
                    );
                    if d.plan.is_some_and(|p| p.now() == Action::Release) {
                        return Some(self.release(d, State::Releasing, "planned-release"));
                    }
                }
                "attached"
            }
            SwingEvidence::MarkerLost => {
                s.following_heal = false;
                s.marker_support = None;
                let reason = if d.evidence.support.distinct {
                    "marker-separated"
                } else {
                    "marker-expired"
                };
                return Some(self.release(d, State::Releasing, reason));
            }
            SwingEvidence::Hook => {
                s.hook_at_edge |= f.hook.is_some_and(|(x, _)| x <= 240);
                "tracking-hook"
            }
            SwingEvidence::Grace => "healing-grace",
            SwingEvidence::Marker
            | SwingEvidence::Apex
            | SwingEvidence::Height(_)
            | SwingEvidence::Bridge => {
                s.following_heal = true;
                if evidence == SwingEvidence::Marker {
                    s.marker_support = Some(f.t);
                } else if let SwingEvidence::Height(y) = evidence {
                    let _ = self.record_motion(scene, recent, &mut d, y);
                }
                "healing-swing"
            }
        };
        Some(d.set(State::Grappling, Action::Hold, reason))
    }
}
