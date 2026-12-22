//! One trajectory per owned press. Observe it on visible frames too,
//! so occluding the pose cannot send an outbound leg back to launch.
use super::{Action, Decision, Flight, Frame, Pending, Scene};
use crate::vision::kind::{ANCHOR, HOOK};

#[cfg(test)]
#[path = "../../../tests/unit/control/contact_recovery.rs"]
mod tests;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecoveryTrace {
    pub reason: &'static str,
    pub age: Option<f64>,
    pub support_age: Option<f64>,
    pub remaining: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    Outbound,
    Settling,
}

#[derive(Clone, Copy)]
pub(in crate::control) struct Progress {
    launch: Frame,
    action: Action,
    id: Option<u32>,
    pub(super) limit: f64,
    during_rush: bool,
    stage: Stage,
    interrupted: bool,
    reacquired: Option<u32>,
    last: Option<Frame>,
    // One alternate contact during the transition from flying to settled.
    // It cannot establish a latch, move the trusted sample, or extend time.
    candidate: Option<Frame>,
    rebased: bool,
    support: Option<Pending>,
}

impl Progress {
    pub(super) fn launch(d: &Decision, action: Action) -> Option<Self> {
        d.evidence.learned?.profile.recovery?;
        if !matches!(action, Action::Grapple | Action::Transfer) {
            return None;
        }
        // The hard timeout belongs to the entire shot. The approach
        // window ends sooner and cannot be reset by another observation.
        Some(Self {
            launch: Frame {
                anchor: d.anchor.or(d.frame.anchor),
                ..d.frame
            },
            action,
            id: d.evidence.target,
            limit: 0.260,
            during_rush: d.rush,
            stage: Stage::Waiting,
            interrupted: false,
            reacquired: None,
            last: None,
            candidate: None,
            rebased: false,
            support: None,
        })
    }

    fn observe(
        &mut self,
        scene: &Scene,
        d: &Decision,
        allow_first: bool,
    ) -> (&'static str, Option<Pending>) {
        let f = d.frame;
        let e = d.evidence;
        let candidate = self.candidate.take();
        let Some(m) = e.learned else {
            return ("no-model", None);
        };
        let Some(r) = m.profile.recovery else {
            return ("no-profile", None);
        };
        let elapsed = f.t - self.launch.t;
        let k = usize::from(self.action == Action::Transfer);
        let p = m.profile;
        let hold = Some(Pending::Hold(if k == 0 {
            "pending-grapple"
        } else {
            "pending-transfer"
        }));
        let missed = |why| (why, None);
        if !(elapsed > 0. && elapsed < self.limit) {
            return missed("shot-expired");
        }
        if scene.hp == 0 || self.during_rush != d.rush || scene.rush == 0 {
            return missed("gauge-transition");
        }
        if self.id.is_none() || (e.ambiguous && !e.latch) {
            return missed("target-changed");
        }
        let changed = e.target.is_some() && e.target != self.id && e.target != self.reacquired;
        let prev = self.last.unwrap_or(self.launch);
        let dt = f.t - prev.t;
        let delay = (elapsed * 1e6).round();
        let time_to_next = f64::from(m.interval_us);
        let last_step = r.progress_us[k] + f64::from(m.repeat_us);
        if dt <= 0. {
            return missed("stale-progress");
        }
        let Some(lamp) = f.anchor else {
            // One occluded lamp is not a new track. Only a measured
            // rising leg may spend the remaining progress budget.
            if scene.find(ANCHOR).is_none() && !changed && self.stage == Stage::Outbound {
                self.interrupted = true;
                if dt * 1e6 <= r.progress_us[k]
                    && delay < r.settling_us[k]
                    && let (Some((u, v)), Some((x, y))) = (prev.hook, f.hook)
                    && x > u
                    && y < v
                    && prev.anchor.is_some_and(|l| x < l)
                    && scene
                        .objects()
                        .iter()
                        .filter(|h| h.kind == HOOK && h.quality > 0)
                        .count()
                        == 1
                {
                    return ("occluded-target", hold);
                }
            }
            return missed("lamp-hidden");
        };
        let Some(before) = prev.anchor else {
            return missed("no-origin");
        };
        if !scene
            .objects()
            .iter()
            .any(|v| v.kind == ANCHOR && v.quality > 0 && v.center().0 == lamp)
        {
            return missed("unmeasured-lamp");
        }
        let shift = before - lamp;
        let ticks = (f64::from(shift) * 60. / m.speed).round().max(1.);
        let travel_error = (f64::from(shift) - m.speed * ticks / 60.).abs();
        if !m.speed.is_finite()
            || m.speed <= 0.
            || shift < 0
            || ticks > (dt * 60.).ceil() + 1.
            || (shift > 0 && travel_error > r.lamp_error + m.noise + p.scroll_error * ticks.sqrt())
        {
            return missed("lamp-motion");
        }
        let contact = f.hook.is_some_and(|(x, y)| {
            (f64::from(y) - p.hook_row).abs() <= p.row_error
                && f64::from(x.abs_diff(lamp)) <= p.hook_offset + p.hook_drift
        });
        let unique = scene
            .objects()
            .iter()
            .filter(|h| h.kind == ANCHOR && h.quality > 0)
            .count()
            == 1;
        // The selected launch target and the next forward lamp can
        // differ once the current contact moves behind acquisition
        // range. Reconcile only a measured continuing pair, never a
        // solitary outgoing point on another target.
        let follows = self.stage == Stage::Settling
            && contact
            && shift > 0
            && prev.hook.zip(f.hook).is_some_and(|((u, _), (v, _))| {
                u > v && f64::from((u - v).abs_diff(shift)) <= p.hook_drift * ticks
            });
        let recovered = self.interrupted
            && unique
            && contact
            && shift > 0
            && dt * 1e6 <= crate::control::STALE_US as f64
            && delay <= r.confirmation_us[k];
        if e.ambiguous && !follows {
            return missed("target-changed");
        }
        // A gap in the lamp track can recycle its annotation ID. Accept a
        // new ID only at measured contact on the same projected path.
        // Never rewrite the shot identity or infer a catch from this.
        if changed {
            if !recovered && !follows {
                return missed("target-changed");
            }
            if recovered {
                self.reacquired = e.target;
            }
        }
        self.interrupted = false;
        if self.last.is_some()
            && dt * 1e6 > last_step
            && !(unique && contact && shift > 0 && (e.latch || self.stage == Stage::Outbound))
        {
            return missed("stale-progress");
        }
        // If a fresh contact has already been measured it no longer needs
        // a forecast for the next observation.
        if e.latch
            && contact
            && !e.projectile
            && shift > 0
            && e.progress != Some(0)
            && scene
                .objects()
                .iter()
                .any(|v| v.kind == HOOK && v.quality > 0 && Some(v.center()) == f.hook)
        {
            return ("measured-catch", Some(Pending::Caught));
        }
        if self.stage != Stage::Settling && delay > 135_000. {
            return missed("approach-expired");
        }
        if delay + time_to_next > self.limit * 1e6 || delay > r.confirmation_us[k] + time_to_next {
            return missed("no-observation-left");
        }
        let Some((x, y)) = f.hook else {
            if scene.find(HOOK).is_some() {
                return missed("rejected-component");
            }
            if self.stage == Stage::Waiting
                && allow_first
                && delay <= (r.first_us[k] + time_to_next).min(60_000.)
            {
                return ("first-measurement", hold);
            }
            // A single missed leg consumes the time of the last measured
            // component. It cannot move the lamp, extend the hold or latch.
            if self.stage == Stage::Outbound
                && e.target == self.id
                && dt * 1e6 <= r.progress_us[k]
                && shift > 0
                && prev.hook.is_some_and(|(u, _)| u < lamp)
                && delay < r.settling_us[k]
            {
                return ("short-occlusion", hold);
            }
            return missed("no-projectile");
        };
        let mut hooks = scene.objects().iter().filter(|v| v.kind == HOOK);
        if hooks
            .next()
            .is_none_or(|v| v.quality <= 0 || v.center() != (x, y))
            || hooks.next().is_some()
        {
            return missed("ambiguous-hook");
        }
        if shift == 0 {
            return if self.last.is_some()
                && prev.hook == f.hook
                && e.progress == Some(0)
                && m.recent(dt)
            {
                ("repeated-measurement", hold)
            } else {
                missed("no-progress")
            };
        }
        if prev.hook == f.hook || e.progress == Some(0) {
            return missed("inconsistent-repeat");
        }
        // The upstream association checks launch geometry and the per-tick
        // trajectory. Even on the lamp row a closing projectile is flying.
        if e.projectile
            && self.stage != Stage::Settling
            && x < lamp
            && e.target == self.id
            && delay <= (r.settling_us[k] + time_to_next).min(135_000.)
            && prev
                .hook
                .is_none_or(|(u, v)| x > u && y < v && lamp - x < before - u)
        {
            self.stage = Stage::Outbound;
            self.last = Some(f);
            return ("approaching", hold);
        }
        // This is support to wait for the regular distinct-contact test,
        // never confirmation. Both offsets are measured center to center.
        let offset = lamp - x;
        if (f64::from(y) - p.hook_row).abs() > p.row_error
            || f64::from(offset.abs()) > p.hook_offset + p.hook_drift
        {
            return missed("outside-contact");
        }
        if e.projectile {
            return missed("contradictory-ascent");
        }
        if self.stage == Stage::Settling
            && prev.hook.is_none_or(|(u, _)| {
                u <= x || f64::from((before - u).abs_diff(offset)) > p.hook_drift * ticks
            })
        {
            if m.handoff.contact
                && self.action == Action::Transfer
                && !self.rebased
                && unique
                && !changed
                && !e.ambiguous
                && e.target == self.id
                && let Some(advance @ 1..) = e.progress
                && delay + time_to_next <= r.confirmation_us[k]
                && f64::from(offset.abs()) <= r.contact_offset[k]
            {
                // A displaced sample with a visible body costs no extra
                // hold. Require a second independent, co-moving contact
                // before it can bridge a missing pose.
                if let Some(c) = candidate {
                    if let (Some(l), Some((u, _))) = (c.anchor, c.hook)
                        && c.t < f.t
                        && (f.t - c.t) * 1e6 <= r.progress_us[k]
                        && l > lamp
                        && u > x
                        && f64::from((l - u).abs_diff(offset)) <= p.hook_drift * f64::from(advance)
                    {
                        self.rebased = true;
                        self.last = Some(f);
                        return ("contact-reacquired", Some(Pending::Hold("settling-hook")));
                    }
                } else if f.face.is_some() && f.feet.is_some() {
                    self.candidate = Some(f);
                }
            }
            return missed("contact-drift");
        }
        if self.stage != Stage::Settling && delay > r.settling_us[k] + time_to_next {
            return missed("late-contact");
        }
        self.stage = Stage::Settling;
        self.last = Some(f);
        ("settling", Some(Pending::Hold("settling-hook")))
    }
}

impl Flight {
    pub(in crate::control) fn tracks_shot(&self) -> bool {
        self.pending.is_some()
    }

    pub(in crate::control) fn pending_expired(&self, recent: &[Frame; 3]) -> bool {
        self.pending.is_some_and(|p| {
            self.swing.is_none() && Self::hook_timeout(recent[2].t - p.launch.t, recent)
        })
    }

    pub(super) fn measured_pending(&self, attached: bool) -> Option<Pending> {
        let outcome = self.pending?.support;
        if attached != matches!(outcome, Some(Pending::Caught)) {
            return None;
        }
        outcome
    }

    pub(in crate::control) fn observe_shot(
        &mut self,
        scene: &Scene,
        recent: &[Frame; 3],
        d: &mut Decision,
    ) {
        let Some(mut state) = self.pending else {
            return;
        };
        if self.swing.is_some() || self.held != Some((state.action, state.launch.t)) {
            self.pending = None;
            return;
        }
        let age = d.frame.t - state.launch.t;
        // Only the existing blind-launch safeguards can bridge the
        // latency before a projectile has ever been seen. Never use
        // that exception after a measurement or to restart a lost track.
        let first = state.stage == Stage::Waiting
            && d.frame.hook.is_none()
            && if state.action == Action::Grapple {
                self.pending_grapple(scene, recent, age)
            } else {
                (self.healing_transfer && self.flying_transfer(scene, recent, age))
                    || self.pending_height(scene, recent).is_some()
            };
        let (reason, support) =
            if !self.airborne || !self.attempted || self.shot != Some((state.launch.t, state.id)) {
                ("unowned", None)
            } else if Self::hook_timeout(age, recent) {
                ("hook-timeout", None)
            } else {
                state.observe(scene, d, first)
            };
        // Keep the approach clock after a full-pose transfer becomes
        // hidden. The original shot time and hard deadline never change.
        if state.action == Action::Transfer
            && state.stage == Stage::Outbound
            && (d.frame.face.is_none() || d.frame.feet.is_none())
            && support.is_some()
        {
            self.healing_transfer = true;
        }
        state.support = support;
        d.recovery = RecoveryTrace {
            reason,
            age: Some(age),
            support_age: state.last.map(|s| d.frame.t - s.t),
            remaining: self.deadline(d).map(|due| due - d.frame.t),
        };
        self.pending = Some(state);
    }
}
