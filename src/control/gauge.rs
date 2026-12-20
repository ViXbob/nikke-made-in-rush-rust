//! One causal view of HP for planning, calibration and clip triggering.
//! The raw detector record remains an exact observation of the gauge.
use crate::vision::{
    Scene,
    kind::{FEET, PLAYER},
};

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Gauge {
    rush: Option<i32>,
    entering: bool,
    recovering: bool,
    previous: Option<Reading>,
}

#[cfg_attr(test, derive(Clone))]
struct Reading {
    hp: i32,
    metres: i32,
    face: Option<(i32, i32)>,
    feet: Option<(i32, i32)>,
}

impl Gauge {
    /// A rising Rush meter replaces the HP gauge during entry. A zero
    /// Rush value is the last part of the wipe, never zero health.
    pub fn entering(&self) -> bool {
        self.entering
    }
    pub fn observe(&mut self, s: &Scene) -> Option<i32> {
        if s.rush >= 0 {
            self.entering = match self.rush {
                None => s.rush > 0,
                Some(last) => self.entering && s.rush >= last && s.rush > 0,
            };
            self.rush = Some(s.rush);
            self.previous = None;
            self.recovering = true;
            return None;
        }
        self.rush = None;
        self.entering = false;
        if s.hp < 0 {
            self.previous = None;
            return None;
        }
        if !self.recovering {
            return Some(s.hp);
        }
        // The returning gauge sweeps upward. Repeated 7%, 30% or 54%
        // images cannot confirm a stable value. Require a changed pose
        // or distance and no upward sweep between successive samples.
        let current = Reading {
            hp: s.hp,
            metres: s.metres,
            face: s.find(PLAYER).map(|p| p.center()),
            feet: s.find(FEET).map(|p| p.center()),
        };
        let stable = self.previous.as_ref().is_some_and(|p| {
            (p.metres != current.metres || p.face != current.face || p.feet != current.feet)
                && (0..=1).contains(&(p.hp - s.hp))
        });
        self.previous = (!stable).then_some(current);
        self.recovering = !stable;
        stable.then_some(s.hp)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/control/gauge.rs"]
mod tests;
