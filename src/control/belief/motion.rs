//! Separate visibility of the body from contact with the floor. This
//! estimate never writes inferred points back into the detector frame.
use super::{Flight, Frame};

const POSE_HISTORY: f64 = 0.080;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::control) enum Contact {
    #[default]
    Unknown,
    Observed,
    Established,
    Retained,
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control) struct Motion {
    pub contact: Contact,
    pub ascent: bool,
    pub reliable_feet: bool,
}

impl Motion {
    pub fn retained(self) -> bool {
        self.contact == Contact::Retained
    }

    pub fn landed(self) -> bool {
        self.contact == Contact::Established
    }

    pub fn measured(self) -> bool {
        matches!(self.contact, Contact::Observed | Contact::Established)
    }
}

// Historical policies keep their original observation rules. Current
// controllers make these decisions once, before the input state changes.
impl super::Estimate {
    pub(in crate::control) fn direct_contact(&self, frame: Frame) -> bool {
        self.motion
            .map_or_else(|| frame.grounded(), Motion::measured)
    }

    pub(in crate::control) fn landing_confirmed(&self, recent: &[Frame; 3]) -> bool {
        self.motion.map_or_else(
            || recent.iter().all(|r| r.grounded() && r.hook.is_none()),
            Motion::landed,
        )
    }

    pub(in crate::control) fn takeoff_observed(&self, frame: Frame, tracked_y: i32) -> bool {
        self.motion.map_or_else(
            || frame.feet.is_some_and(|(_, y)| y < 565) || tracked_y < 510,
            |m| m.ascent,
        )
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Tracker {
    samples: u8,
    distinct: u8,
    established: bool,
    // The last stable running pose. Only direct contact can refresh it.
    standing: Option<(f64, i32)>,
}

impl Tracker {
    pub(super) fn observe(
        &mut self,
        frame: Frame,
        prev: Option<Frame>,
        flight: &Flight,
        repeat: bool,
    ) -> Motion {
        let face = frame.face.map(|p| p.1);
        let feet = frame.feet.map(|p| p.1);
        let running = frame.running_face();
        let floor = frame.active && frame.support.is_some() && frame.hook.is_none();
        let contact = floor && frame.grounded();
        let commanded = flight
            .jump_pressed
            .is_some_and(|t| (0.0..=0.2).contains(&(frame.t - t)));
        // A short silhouette on a running face over floor makes the
        // bottom row a poor shoe measurement, regardless of its cause.
        let shortened = floor && running && feet.is_some_and(|y| y < 580);
        let reliable_feet = feet.is_some() && !shortened;
        let recent = prev.filter(|before| frame.t > before.t && frame.t - before.t <= POSE_HISTORY);
        if recent.is_none() {
            *self = Self::default();
        }
        let rising = recent.is_some_and(|before| {
            face.zip(before.face).is_some_and(|(y, p)| y < p.1)
                && feet.zip(before.feet).is_some_and(|(y, p)| y < p.1)
        });
        let high_face = face.is_some_and(|y| y < 510);
        let high_foot = feet.is_some_and(|y| y < 565);
        // A recent command provides independent evidence of intent.
        // For an uncommanded takeoff a displaced shoe alone is insufficient.
        let corroborated = rising
            && recent
                .and_then(|p| p.face)
                .zip(face)
                .is_some_and(|(old, y)| old.1 - y >= 5);
        let lifted = reliable_feet && (commanded || (rising && face.is_some_and(|y| y < 525)));
        let ascent = !repeat && (high_face || high_foot && (corroborated || lifted));
        let idle = !commanded
            && !flight.airborne
            && flight.launch.is_none()
            && !flight.attempted
            && flight.held.is_none()
            && flight.swing.is_none();
        if !floor || !idle || ascent || face.is_some() && !running {
            self.standing = None;
        }
        // Retain the three-observation landing window. Duplicates can
        // span it but cannot establish or refresh a landing by themselves.
        if contact {
            self.samples = (self.samples + 1).min(3);
            if !repeat {
                self.distinct = (self.distinct + 1).min(3);
                self.established = self.samples >= 3 && self.distinct >= 2;
            }
        } else {
            self.samples = 0;
            self.distinct = 0;
            self.established = false;
        }
        let contact = if self.established {
            if idle && !repeat {
                self.standing = face.map(|y| (frame.t, y));
            }
            Contact::Established
        } else if contact {
            Contact::Observed
        } else if shortened
            && !repeat
            && self.standing.is_some_and(|(t, old)| {
                (0.0..=POSE_HISTORY).contains(&(frame.t - t))
                    && face.is_some_and(|y| old.abs_diff(y) <= 12)
            })
        {
            Contact::Retained
        } else {
            Contact::Unknown
        };
        Motion {
            contact,
            ascent,
            reliable_feet,
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/control/motion.rs"]
mod tests;
