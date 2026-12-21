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

// Medians by distinct step from the same clean jumps used by FALL.
// Indices extend the descent table backwards through the two apex poses.
// Values are (face Y, shoe Y) in reference pixels.
const ASCENT: [(i32, i32); 9] = [
    (411, 442),
    (413, 443),
    (416, 446),
    (420, 450),
    (425, 456),
    (431, 462),
    (439, 470),
    (448, 479),
    (457, 489),
];

fn pose(remaining: usize) -> (i32, i32) {
    if remaining < FALL.len() {
        FALL[remaining]
    } else {
        ASCENT[remaining - FALL.len()]
    }
}

/// Planning-only posterior. Never write inferred shoes to a Frame.
pub(crate) struct LaunchPose {
    pub phases: Vec<(Descent, f64)>,
    pub center: usize,
    pub radius: usize,
}

impl LaunchPose {
    pub fn face_only(elapsed: f64, y: i32, height: f64, spread: f64) -> Option<Self> {
        if !elapsed.is_finite() || elapsed < 0. || !height.is_finite() || !spread.is_finite() {
            return None;
        }
        let expected = (CALIBRATED.jump_time - elapsed) * 60.;
        let sigma = MARGIN * 60. / 2.;
        let bin = expected.round() as i32;
        let last = FALL.len() + ASCENT.len() - 1;
        if !(0..=last as i32).contains(&bin) {
            return None;
        }
        let mut phases = Vec::with_capacity(5);
        let mut sum = 0.;
        let mut center = 0;
        let mut peak = 0.;
        let radius = (2. * sigma).ceil() as i32;
        for tick in (bin - radius).max(0)..=(bin + radius).min(last as i32) {
            let floor = tick as usize;
            let (face, feet) = pose(floor);
            // The filtered height already includes the measured face.
            // Use it as a consistency check only, never a second likelihood.
            if (height - f64::from(feet)).abs() > 2. * spread.max(1.) {
                continue;
            }
            let time = (tick as f64 - expected) / sigma;
            let delta = f64::from(y - face);
            let step =
                f64::from((pose((floor + 1).min(last)).0 - pose(floor.saturating_sub(1)).0).abs())
                    .max(2.);
            if delta.abs() > step {
                continue;
            }
            let w = (-0.5 * (time * time + (delta / (step / 2.)).powi(2))).exp();
            if w > peak {
                peak = w;
                center = floor;
            }
            sum += w;
            phases.push((
                Descent {
                    floor,
                    error: sigma,
                    face: f64::from(y),
                },
                w,
            ));
        }
        if sum <= 0. {
            return None;
        }
        let mut radius = 0;
        for (phase, w) in &mut phases {
            *w /= sum;
            radius = radius.max(phase.floor.abs_diff(center));
        }
        Some(Self {
            phases,
            center,
            radius,
        })
    }
}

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
        let delta = pose(self.floor.saturating_sub(wait)).0 - pose(self.floor).0;
        self.face + f64::from(delta)
    }

    pub fn rising(self, wait: usize) -> bool {
        self.floor.saturating_sub(wait) >= FALL.len()
    }

    // A snap at floor height is possible. The terminal unhooked falls
    // remain visible for up to three further ticks. Treat this as interval
    // censoring: use a uniform sensitivity model, not a known game timeout.
    pub fn timely(self, ticks: f64, shift: f64) -> f64 {
        ((self.floor as f64 + 3. + shift * self.error - ticks) / 3.).clamp(0., 1.)
    }
}
