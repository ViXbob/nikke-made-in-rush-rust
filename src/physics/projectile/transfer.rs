//! Measured high passes on the final outward steps of a released swing.
//! Keep the old model outside the observed phase and latency support.
use super::{CORE, Hit, Intercept, OUTER, segment};
use crate::{
    model::Profile,
    physics::{ROOT_X, launch::Pose},
};
use serde::{Deserialize, Serialize};

/// Independent switches for replaying a calibration study on one snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Study {
    pub geometry: bool,
    pub contact: bool,
    pub descent: bool,
    pub opportunities: bool,
}

impl Study {
    pub const ALL: Self = Self {
        geometry: true,
        contact: true,
        descent: true,
        opportunities: true,
    };
}

// Live-23..40 and manual 1..4. Two shoe animation phases with a measured
// sixth sample. Offsets from the face at dispatch, one-tick responses.
// Missing samples and post-snap positions were excluded independently.
const OFFSETS: [[f64; 6]; 2] = [
    [-60., -86., -112., -136., -159., -180.],
    [-54., -80., -104., -127., -149., -169.],
];

pub(crate) fn phase(face: f64) -> Option<usize> {
    (382.0..=401.)
        .contains(&face)
        .then_some(usize::from(face >= 393.))
}

/// Modal release X changes with the pose. A forward displacement of
/// the sprite shifts the first outward hook by the same number of pixels.
pub(crate) fn offset(face: f64, x: Option<i32>) -> i32 {
    match (phase(face), x) {
        // X 268..274 includes ordinary pose animation. Only a forward
        // shift beyond that envelope moves the launch origin.
        (Some(i), Some(u)) if u > 274 => u - [274, 268][i],
        _ => 0,
    }
}

/// Distance left of and above the lamp at the sixth sample. These are
/// the non-dominated pairs among 96 held catches. Avoid inferring joint
/// support from the independent horizontal and vertical extrema.
const FRONTIER: [[f64; 2]; 3] = [
    [22.0098587475, 85.],
    [28.9539482933, 84.],
    [45.1523133433, 58.],
];
// p90 absolute terminal-position errors (27 measured sixth samples).
const X_ERROR: f64 = 2.89237326;
const Y_ERROR: f64 = 1.;
// Both identified high misses clear the lamp by 82 px at slot five.
const HIGH: f64 = 82.;
fn outside(left: f64, high: f64) -> f64 {
    FRONTIER
        .into_iter()
        .map(|[x, y]| (left - x).max(high - y))
        .fold(f64::INFINITY, f64::min)
        .max(0.)
}

/// Only the high side has observed negative examples. Descents with
/// ordinary support retain their calibrated timing comparison.
pub(crate) fn upper_pass(lamp: (i32, i32), face: f64, speed: f64, p: Profile) -> bool {
    let Some(i) = phase(face) else {
        return false;
    };
    let high = f64::from(lamp.1) - face - OFFSETS[i][OUTBOUND_SLOT];
    let left =
        f64::from(lamp.0 - ROOT_X) - p.launch_dx - OUTBOUND_SLOT as f64 * p.hook_dx - speed / 10.;
    high >= HIGH - Y_ERROR && outside(left, high) > 0.
}
const OUTBOUND_SLOT: usize = 5;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    pub dwell: f64,
    pub separation: f64,
    pub excess: f64,
    high: f64,
    residual: f64,
}

impl Contact {
    // Blend only on the unsupported high side of a brief crossing. The
    // two nearest misses give a Jeffreys posterior Beta(2.5,0.5). Vary
    // its rate by one posterior deviation in the paired sensitivity runs.
    pub fn adjust(self, prior: f64) -> f64 {
        let a = 2.5;
        let b = 0.5;
        let mean: f64 = a / (a + b);
        let dev = (mean * (1. - mean) / (a + b + 1.)).sqrt();
        let miss = (mean - self.residual * dev).clamp(0., 1.);
        // Convert p90 absolute error to a Gaussian scale, taper across
        // the measured edge and back off away from the observed misses.
        let z = self.excess * 1.645 / X_ERROR;
        let tail = 1. - (-0.5 * z * z).exp();
        let height = ((HIGH - self.high) / Y_ERROR).max(0.);
        let weight = tail
            * (-0.5 * height * height).exp()
            * (1. - self.dwell.min(1.).powi(2) / (1. + self.separation));
        prior + weight * ((1. - miss).min(prior) - prior)
    }
}

/// Evaluate the measured outward polyline in lamp-relative coordinates.
/// first includes a possible delay before the press. The table itself
/// starts at the first response, so world travel is counted only once.
pub(crate) fn refine(
    path: &mut Intercept,
    lamp: (i32, i32),
    speed: f64,
    pose: Pose,
    [first, available, residual]: [f64; 3],
    p: Profile,
    study: Study,
) {
    let (Some(phase), Some(fit)) = (phase(pose.face), p.launch) else {
        return;
    };
    let scroll = speed / 60.;
    if !(study.geometry || study.contact)
        || pose.lag != 1
        || path.unsupported
        || f64::from(lamp.0) - scroll * (first - 1.) <= 610.
        || available - first < OUTBOUND_SLOT as f64
    {
        return;
    }
    let dx = p.hook_dx + scroll;
    let origin = f64::from(ROOT_X - lamp.0) + p.launch_dx + scroll * first;
    let offsets = OFFSETS[phase];
    let point = |i: usize| {
        let y = if study.geometry {
            pose.face + offsets[i] + residual
        } else {
            let (y, rise) = fit.predict(pose);
            y - rise * i as f64 + residual * fit.error[fit.phase(pose.face)]
        };
        [origin + i as f64 * dx, y - f64::from(lamp.1)]
    };
    let [x, y] = point(OUTBOUND_SLOT);
    let excess = outside(-x, -y);
    let mut separation = f64::INFINITY;
    let mut dwell = 0.;
    let mut entered = None;
    // The terminal segment can still cross between samples. Extrapolate
    // only until the end of the physical outward leg or the time budget.
    for i in 0..=OUTBOUND_SLOT {
        let a = point(i);
        let [l, r, t, b] = CORE;
        separation = separation.min((l - a[0]).max(a[0] - r).max(t - a[1]).max(a[1] - b).max(0.));
        let end = if i == OUTBOUND_SLOT {
            (available - first - i as f64).min(7. - i as f64)
        } else {
            1.
        };
        let vy = if i == OUTBOUND_SLOT {
            a[1] - point(i - 1)[1]
        } else {
            point(i + 1)[1] - a[1]
        };
        let v = [dx, vy];
        if let Some((start, stop)) = segment(a, v, CORE, end) {
            dwell += stop - start;
        }
        if let Some((at, _)) = segment(a, v, OUTER, end) {
            entered.get_or_insert(first + i as f64 + at);
        }
    }
    if study.geometry {
        path.hit = if separation == 0. {
            Hit::Core
        } else if entered.is_some() {
            Hit::Marginal
        } else {
            Hit::Miss
        };
        path.ticks = entered.unwrap_or(0.);
        path.swept_inner = dwell > 0.;
    }
    if study.contact {
        path.edge = Some(Contact {
            dwell,
            separation,
            excess,
            high: -y,
            residual,
        });
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/physics/transfer.rs"]
mod tests;
