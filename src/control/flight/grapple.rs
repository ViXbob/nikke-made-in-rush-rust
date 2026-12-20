//! Keep a dispatched shot alive only while hook and lamp evidence agree.
use super::Flight;
use crate::control::{Action, belief, route};
use crate::physics::{self, Frame};
use crate::vision::{
    Scene,
    kind::{ANCHOR, GAP, HEALING, HOOK, LASER},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::control) enum Pending {
    Hold(&'static str),
    Caught,
}

impl Flight {
    pub(super) fn hook_timeout(held: f64, recent: &[Frame; 3]) -> bool {
        // Two observations on the lamp row allow three more game ticks.
        let settling = recent[1..].iter().all(Frame::hook_in_range);
        held >= 0.260 || (held >= 0.210 && !settling)
    }

    // A repeated first observation can conserve an already owned shot.
    // The launch frame must still be in the three-frame history, so
    // another repeat cannot renew this evidence.
    fn healing_launch(&self, scene: &Scene, recent: &[Frame; 3]) -> bool {
        let [launch, b, f] = *recent;
        let Some(m) = self.evidence.learned.filter(|m| m.schema >= 6) else {
            return false;
        };
        let Some((start, Some(target))) = self.shot else {
            return false;
        };
        let (Some((_, foot)), Some(first), Some(x)) = (launch.feet, launch.anchor, f.anchor) else {
            return false;
        };
        let Some([launch_cross, previous, cross]) = Self::healing_trace(scene, recent) else {
            return false;
        };
        let p = m.profile;
        if !self.airborne
            || !self.attempted
            || self.held != Some((Action::Grapple, start))
            || self.evidence.target != Some(target)
            || self.evidence.ambiguous
            || !self.evidence.policy.tracking
            || launch.t != start
            || !(launch.t < b.t && b.t < f.t)
            || f.t - start > 0.060
            || scene.rush >= 0
            || scene.find(HEALING).is_none()
            || recent.iter().any(|r| !r.active)
            || launch.hook.is_some()
            || launch.face.is_none()
            || !(1..=55).contains(&(first - x))
            || scene
                .find(ANCHOR)
                .is_none_or(|l| l.quality == 0 || l.center().0 != x)
            || scene.objects().iter().filter(|l| l.kind == ANCHOR).count() != 1
            || (f64::from(foot - launch_cross) - m.cross_offset).abs() > p.cross_spread
            || f64::from(launch_cross.abs_diff(cross)) > p.cross_step
        {
            return false;
        }
        if self.evidence.progress != Some(0)
            || !m.recent(f.t - b.t)
            || b.support != f.support
            || b.face != f.face
            || b.feet != f.feet
            || b.anchor != f.anchor
            || b.hook != f.hook
            || previous != cross
        {
            return false;
        }
        // The same selected HOOK must still be on its measured outgoing
        // path. A rejected component is never a missing-hook grace case.
        match f.hook {
            Some((u, _)) => {
                self.evidence.projectile
                    && u < x
                    && scene
                        .objects()
                        .iter()
                        .any(|v| v.kind == HOOK && Some(v.center()) == f.hook)
            }
            None => scene.find(HOOK).is_none() && self.evidence.recent_heal,
        }
    }

    // The flash can hide the pose before the first hook pixel arrives.
    // Bridge input latency only with a moving lamp and a measured marker.
    // Beyond that require the hook on the lamp row. The normal three
    // observations are still needed to latch.
    pub(in crate::control) fn pending_grapple(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        held: f64,
    ) -> bool {
        let [_, b, f] = *recent;
        let (Some(prev), Some(x)) = (b.anchor, f.anchor) else {
            return false;
        };
        if held <= 0.060 && prev == x && self.healing_launch(scene, recent) {
            return true;
        }
        // One repeated healing image may follow two distinct contacts
        // on this shot. It consumes the original deadline and cannot
        // supply the third contact needed for attachment.
        let a = recent[0];
        if self.evidence.policy.tracking
            && held <= 0.135
            && f.t - a.t <= held
            && f.anchor == b.anchor
            && f.hook == b.hook
            && f.healing_y == b.healing_y
            && f.hook_in_range()
            && belief::follows_lamp(a, b, 2)
            && Self::healing_trace(scene, recent).is_some()
        {
            return true;
        }
        // A blink can cover the next observation immediately after
        // dispatch. The lamp keeps moving past the firing boundary.
        let beam = self.laser_jump
            && x >= 330
            && f.laser_top.is_some()
            && scene.hp > 0
            && scene.rush < 0
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == LASER && m.left <= physics::ROOT_X && m.right >= x);
        let gap = self.gap_blink
            && self.evidence.blink
            && x >= 330
            && scene.hp > 0
            && scene.rush < 0
            && scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= x);
        if held > 0.135
            || !(1..=55).contains(&(prev - x))
            || (!beam
                && !gap
                && Self::healing_trace(scene, recent).is_none()
                && route::blink_ascent(scene, recent).is_none())
        {
            return false;
        }
        match f.hook {
            None => {
                held <= 0.060
                    && b.hook.is_none()
                    && !(self.evidence.learned.is_some_and(|m| m.schema >= 6)
                        && scene.find(HOOK).is_some())
            }
            Some((u, y)) => {
                let outbound = if self.evidence.learned.is_some_and(|m| m.schema >= 6) {
                    self.evidence.projectile && !self.evidence.ambiguous && u < x
                } else {
                    // Old archived measurements have already passed the
                    // checkpoint detector's component selection.
                    (330..=x + 75).contains(&u) && y >= 238
                };
                (held <= 0.060 && outbound) || (f.hook_in_range() && u.abs_diff(x) <= 75)
            }
        }
    }

    // On a long transfer the projectile rises to the right for several
    // ticks before it settles and starts moving left with the chandelier.
    pub(in crate::control) fn flying_transfer(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        held: f64,
    ) -> bool {
        let [a, b, f] = *recent;
        let (Some(lamp), Some(last)) = (f.anchor, b.anchor) else {
            return false;
        };
        if held > 0.135 || Self::healing_trace(scene, recent).is_none() {
            return false;
        }
        // One duplicate can follow a measured advance. It buys no time
        // beyond the same input and projectile deadlines.
        let duplicate = last == lamp
            && b.hook == f.hook
            && b.healing_y == f.healing_y
            && a.anchor.is_some_and(|x| (1..=55).contains(&(x - last)));
        let Some((x, y)) = f.hook else {
            let resumed = a.anchor == b.anchor
                && a.healing_y == b.healing_y
                && b.hook.is_none()
                && (1..=55).contains(&(last - lamp))
                && matches!((b.healing_y, f.healing_y), (Some(u), Some(v)) if v > u);
            return held <= 0.060 && (duplicate || resumed);
        };
        if !duplicate && !(1..=55).contains(&(last - lamp)) {
            return false;
        }
        if let Some(m) = self.evidence.learned.filter(|m| m.schema >= 6) {
            return (f.hook_in_range() && x.abs_diff(lamp) <= 75)
                || (held <= 0.100
                    && self.evidence.projectile
                    && !self.evidence.ambiguous
                    && x < lamp
                    && (!duplicate || m.recent(f.t - b.t)));
        }
        (f.hook_in_range() && x.abs_diff(lamp) <= 75)
            || (held <= 0.100
                && (330..lamp).contains(&x)
                && y >= 238
                && (duplicate
                    || b.hook.map_or(held <= 0.060, |(u, v)| {
                        (1..=80).contains(&(x - u)) && (1..=55).contains(&(v - y))
                    })))
    }

    // On a steep throw the measured projectile can exit the top of the
    // search region before snapping to its lamp. Bound that gap by the
    // flight deadline. For settling, require two distinct hook positions
    // on the same moving lamp. Only the third can confirm a catch.
    pub(in crate::control) fn transfer_progress(
        &self,
        scene: &Scene,
        recent: &[Frame; 3],
        held: f64,
    ) -> bool {
        let [a, b, f] = *recent;
        let (Some(x), Some(prev), Some(start)) = (f.anchor, b.anchor, a.anchor) else {
            return false;
        };
        if held >= 0.210
            || Self::healing_trace(scene, recent).is_none()
            || !(0..=55).contains(&(start - prev))
            || !(0..=55).contains(&(prev - x))
            || start <= x
            || !(route::laser_crossing(scene, x)
                || scene
                    .objects()
                    .iter()
                    .any(|m| m.kind == GAP && m.left <= physics::ROOT_X && m.right >= x))
        {
            return false;
        }
        if f.hook.is_none() {
            let last = if b.hook.is_some() { b } else { a };
            return held <= 0.100
                && f.t - last.t <= 0.050
                && last.hook.is_some_and(|(u, y)| {
                    if let Some(m) = self.evidence.learned.filter(|m| m.schema >= 6) {
                        // Only bridge an observed leg above the target.
                        // Even in the fastest plausible approach there
                        // must still be time for a measured contact.
                        let p = m.profile;
                        let speed = f.motion.speed.unwrap_or_default();
                        let travel = f64::from(x - u);
                        let available = (0.135 - held) * (p.hook_dx * 60. + speed);
                        !self.evidence.ambiguous
                            && f64::from(y) < p.hook_row - p.row_error
                            && travel > 0.
                            && travel <= available + p.hook_offset
                    } else {
                        y < 238 && (330..x).contains(&u) && x - u <= 150
                    }
                })
                && a.healing_y < f.healing_y;
        }
        // The first settling sample must arrive within 135 ms of launch.
        // A duplicate may consume wall time, but adds no latch evidence.
        let paired = |p: Frame| {
            p.hook
                .zip(p.anchor)
                .is_some_and(|((u, y), v)| y.abs_diff(288) <= 2 && u.abs_diff(v) <= 75)
        };
        recent.iter().copied().all(paired)
            && held - (f.t - a.t) <= 0.135
            && recent.windows(2).all(|pair| {
                let (u, v) = (pair[0].hook.unwrap().0, pair[1].hook.unwrap().0);
                let shift = pair[0].anchor.unwrap() - pair[1].anchor.unwrap();
                (0..=55).contains(&(u - v)) && shift.abs_diff(u - v) <= 5
            })
    }

    // Probe an in-flight shot with an incomplete pose. Only a measured
    // catch can hand it over to the swing transition, on this same frame.
    pub(in crate::control) fn pending_shot(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
    ) -> Option<Pending> {
        let (action @ (Action::Grapple | Action::Transfer), start) = self.held? else {
            return None;
        };
        let [_, b, f] = *recent;
        let held = f.t - start;
        if self.swing.is_some() || !self.airborne || Self::hook_timeout(held, recent) {
            return None;
        }
        let attached = self.attached(recent);
        if self.tracks_shot() {
            return self.measured_pending(attached);
        }
        if action == Action::Grapple && !attached && self.pending_grapple(scene, recent, held) {
            return Some(Pending::Hold("pending-grapple"));
        }
        // Healing can start with a fully visible pose at dispatch.
        // Switch to recovery only on a measured outgoing projectile.
        if action == Action::Transfer && !attached {
            let flying = self.flying_transfer(scene, recent, held);
            if self.evidence.policy.tracking && held <= 0.060 && f.hook.is_some() && flying {
                self.healing_transfer = true;
            }
            if self.healing_transfer
                && (flying
                    || (self.evidence.policy.tracking
                        && self.transfer_progress(scene, recent, held)))
            {
                return Some(Pending::Hold("pending-transfer"));
            }
        }
        let (x, y) = f.hook?;
        // Observed chandelier centers were -73 to +65 px from the hook.
        let lamp = f.anchor?;
        // A side contact can have a stable offset beyond the usual
        // center tolerance. Two measured moving components may preserve
        // a pending hold. Only the existing settling test can latch it.
        let side_contact = self.evidence.learned.is_some_and(|m| {
            let p = m.profile;
            action == Action::Transfer
                && b.t >= start
                && !self.evidence.ambiguous
                && scene
                    .objects()
                    .iter()
                    .filter(|m| m.kind == crate::vision::kind::ANCHOR)
                    .count()
                    == 1
                && scene
                    .find(crate::vision::kind::HOOK)
                    .is_some_and(|h| f64::from(h.right - h.left) >= p.hook_width - p.scroll_error)
                && b.hook.zip(b.anchor).is_some_and(|((u, v), l)| {
                    let drift = f64::from((u - l).abs_diff(x - lamp));
                    let attached = p.measured.map_or(drift <= p.hook_drift, |fit| {
                        fit.contact(crate::model::measured::relative_motion(
                            (u, v, l),
                            (x, y, lamp),
                        )) > 0.5
                    });
                    let row = |a: i32| (f64::from(a) - p.hook_row).abs() <= p.row_error;
                    row(y)
                        && row(v)
                        && l > lamp
                        && u > x
                        && attached
                        && f64::from((x - lamp).abs().max((u - l).abs()))
                            <= p.hook_offset + p.hook_drift
                })
        });
        let ordinary = self
            .evidence
            .learned
            .filter(|m| m.profile.measured.is_some())
            .map_or_else(
                || y.abs_diff(288) <= 2 && lamp.abs_diff(x) <= 75,
                |m| {
                    (f64::from(y) - m.profile.hook_row).abs() <= m.profile.row_error
                        && f64::from(lamp.abs_diff(x)) + m.profile.hook_width / 2.
                            <= m.profile.hook_offset
                },
            );
        if !ordinary && !side_contact {
            return None;
        }
        let visible = |p: &Frame| p.face.is_some() && p.feet.is_some();
        if action == Action::Grapple || !visible(&b) {
            // On a first shot the last visible pose must already
            // show the hook settling. Reject a single fly-by, even
            // if the projectile happens to cross the lamp row.
            let dx = b.hook?.0 - x;
            let shift = b.anchor? - lamp;
            if !(-2..=55).contains(&dx) || shift.abs_diff(dx) > 5 {
                return None;
            }
            if action == Action::Grapple
                && (!b.hook_in_range() || b.t < start || (visible(&b) && (dx < 5 || shift < 5)))
            {
                return None;
            }
        }
        if attached {
            return Some(Pending::Caught);
        }
        // A fly-by can cross the lamp row. Allow at most two hidden
        // observations before requiring a confirmed latch.
        let last = recent[..2].iter().rfind(|p| visible(p))?;
        (f.t - last.t <= 0.080 && recent[1..].iter().any(Frame::hook_in_range))
            .then_some(Pending::Hold("settling-hook"))
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/control/pending.rs"]
mod tests;
