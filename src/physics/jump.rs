//! Vertical phase of an initial jump. Scroll does not enter this fit.
//! The original joint fit is retained for pinned ground-route decisions.
use super::{Frame, Model, reference};

// Live-23..46, 921 isolated jumps with a measured first touch pose.
// Median press-to-lift and press-to-contact, median per-flight curvature
// over the central 60% of the arc. See docs/PHYSICS.md.
pub(super) const CALIBRATED: Model = Model {
    jump_time: 0.500900,
    delay: 0.020556,
    gravity: 5233.487943,
    ..reference::CALIBRATED
};
// p95 absolute time error (15.55 ms) plus one presentation tick.
pub(super) const MARGIN: f64 = 2. / 60.;

// Face and shoe medians indexed by remaining world steps to floor height.
// The late animation switches from a tucked to an extended pose. A parabola
// fitted directly through that change would mistake it for acceleration.
const FALL: [(i32, i32); 15] = [
    (531, 583),
    (514, 566),
    (498, 550),
    (481, 534),
    (465, 520),
    (461, 494),
    (452, 484),
    (443, 475),
    (436, 466),
    (428, 459),
    (422, 453),
    (418, 448),
    (414, 445),
    (412, 443),
    (411, 442),
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Descent {
    pub floor: usize,
    pub error: f64,
    face: f64,
}

impl Descent {
    pub fn observe(recent: &[Frame; 3], elapsed: f64) -> Option<Self> {
        let [a, b, f] = *recent;
        let y = f.face?.1;
        let feet = f.feet?.1;
        let earlier = [b, a]
            .into_iter()
            .find(|p| p.active && p.t < f.t && p.face.is_some_and(|(_, v)| v != y))?;
        if earlier.face?.1 >= y
            || earlier.feet?.1 >= feet
            || earlier.hook.is_some()
            || f.t - earlier.t > MARGIN * 2.
            || elapsed < CALIBRATED.jump_time / 2.
        {
            return None;
        }
        let (floor, &(face, shoe)) = FALL
            .iter()
            .enumerate()
            .min_by_key(|&(_, &(u, v))| u.abs_diff(y) + v.abs_diff(feet))?;
        let phase = (CALIBRATED.jump_time - elapsed) * 60.;
        // A phase mismatch larger than the original timing allowance, or
        // an error larger than one pose step, is not a supported descent.
        let step =
            (FALL[floor.saturating_sub(1)].1 - FALL[(floor + 1).min(FALL.len() - 1)].1).max(2);
        if (phase - floor as f64).abs() > reference::JUMP_MARGIN * 60.
            || y.abs_diff(face) + feet.abs_diff(shoe) > step as u32
        {
            return None;
        }
        Some(Self {
            floor,
            face: f64::from(y),
            error: 1. + f64::from(feet.abs_diff(shoe) + y.abs_diff(face)) / f64::from(step),
        })
    }

    // Interpolate in observed world steps rather than callback count.
    pub fn face(self, wait: usize) -> f64 {
        let delta = FALL[self.floor.saturating_sub(wait)].0 - FALL[self.floor].0;
        self.face + f64::from(delta)
    }

    // A snap at floor height is possible. The terminal unhooked falls
    // remain visible for up to three further ticks. Treat this as interval
    // censoring: use a uniform sensitivity model, not a known game timeout.
    pub fn timely(self, ticks: f64, shift: f64) -> f64 {
        ((self.floor as f64 + 3. + shift * self.error - ticks) / 3.).clamp(0., 1.)
    }
}
