//! Rush entry evidence survives the transition flash, never a focus or
//! clock failure. It cannot create a generic pose, attachment or landing.
use super::{Decision, Flight, route};
use crate::vision::{Scene, kind::*};
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "../../tests/unit/control/rush_entry.rs"]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Study {
    pub entry: bool,
    pub lane: bool,
    pub face: bool,
    pub guard: bool,
}

impl Study {
    pub const ALL: Self = Self {
        entry: true,
        lane: true,
        face: true,
        guard: true,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Filling,
    Opening,
    Launched,
    Closed,
}

#[derive(Clone, Default)]
pub(super) struct Entry {
    phase: Phase,
    lanes: u8,
    faces: u8,
    airborne: u8,
    cue_frames: u8,
    prior_runner: bool,
    stroke: Option<i32>,
}

impl Entry {
    fn clear_samples(&mut self) {
        self.lanes = 0;
        self.faces = 0;
        self.stroke = None;
        self.cue_frames = 0;
        self.prior_runner = false;
    }

    pub(super) fn interrupt(&mut self, reason: &str) {
        if reason == "lost-terrain" {
            self.clear_samples();
        } else {
            *self = Self::default();
        }
    }

    pub(super) fn dispatched(&mut self) {
        self.phase = Phase::Launched;
        self.clear_samples();
        self.airborne = 0;
    }

    pub(super) fn ready(&self, flight: &Flight, d: &Decision) -> bool {
        self.phase != Phase::Launched
            && flight.held.is_none()
            && flight.swing.is_none()
            && flight.ready(d.frame.t)
            && !d.evidence.latch
            && !d.evidence.projectile
    }

    pub(super) fn observe(
        &mut self,
        scene: &Scene,
        d: &Decision,
        study: Study,
    ) -> Option<&'static str> {
        if !d.rush || study == Study::default() {
            *self = Self::default();
            return None;
        }
        let f = d.frame;
        if self.phase == Phase::Launched {
            // A missing pose may reset Flight. Only measured rising
            // landmarks can unlock the ordinary later-lane jump policy.
            if f.face.is_some_and(|(_, y)| y < 500) && f.feet.is_some_and(|(_, y)| y < 550) {
                if f.motion.step.is_some_and(|n| n > 0) {
                    self.airborne += 1;
                }
                if self.airborne >= 2 {
                    self.phase = Phase::Closed;
                }
            } else {
                self.airborne = 0;
            }
            return None;
        }
        if self.phase == Phase::Closed || scene.fragments != 4 {
            self.clear_samples();
            return None;
        }
        if self.phase == Phase::Idle {
            // Attaching to a recording or resuming mid-lane cannot
            // establish an opening from a full gauge alone.
            if scene.rush >= 95 {
                return None;
            }
            self.phase = Phase::Filling;
        }
        if self.phase == Phase::Filling && scene.rush == 100 {
            self.phase = Phase::Opening;
        }
        if self.phase == Phase::Opening && scene.rush < 95 {
            self.phase = Phase::Closed;
        }
        if self.phase != Phase::Opening {
            return None;
        }
        let compatible = f
            .face
            .is_none_or(|(x, y)| (287..=317).contains(&x) && (532..=552).contains(&y))
            && f.feet.is_none_or(|(_, y)| (550..=602).contains(&y));
        if !compatible
            || f.hook.is_some()
            || !route::rush_lane(scene)
            || !scene
                .objects()
                .iter()
                .any(|m| m.kind == FLOOR && m.quality > 0 && m.left <= 220 && m.right >= 740)
        {
            self.clear_samples();
            return None;
        }
        self.lanes = self.lanes.saturating_add(1);
        self.faces = if f.face.is_some() || d.rush_face {
            self.faces.saturating_add(1)
        } else {
            0
        };
        let stroke = route::rush_stroke(scene);
        let moving = self
            .stroke
            .zip(stroke)
            .is_some_and(|(a, b)| (8..=38).contains(&(a - b)));
        self.stroke = stroke;
        let cue = d.anchor.map_or(stroke.is_some(), |x| x >= 620);
        let runner = route::rush_runner(&f);
        let tracking = runner || self.prior_runner;
        self.prior_runner = runner;
        self.cue_frames = if cue {
            self.cue_frames.saturating_add(1)
        } else {
            0
        };
        if !cue || self.lanes < 3 || d.evidence.latch || d.evidence.projectile {
            return None;
        }
        // Keep the usual three-pose launch when the tracker is already
        // acquiring the runner. Two missing poses can exhaust that window.
        if tracking && self.cue_frames <= 3 {
            return None;
        }
        let advance = f.motion.step.is_some_and(|n| n > 0);
        // Phase-specific substitutes for a temporarily unavailable
        // three-frame runner. The ordinary path still handles re-entry.
        if study.entry && runner && advance {
            Some("rush-entry-runner")
        } else if study.face && self.faces >= 3 && (advance || moving) {
            Some("rush-entry-face")
        } else if study.lane && moving {
            Some("rush-entry-lane")
        } else {
            None
        }
    }
}
