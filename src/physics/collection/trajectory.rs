//! Optional casts only. The landing deadline and safety checks always
//! use the independent swing prediction, including in the forecast modes.
use super::{
    Cast,
    coast_fit::{MOTION, RESIDUAL, TRANSITION},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Projection {
    Geometry,
    Mean,
    Distribution,
}

#[derive(Clone, Copy)]
pub(crate) struct Motion {
    pub drop: f64,
    pub feet: i32,
}

// Robust fit to pre-live-54 outward hook samples. The six offsets are
// spaced 30 px apart. Hold the end coefficients constant outside the
// knots, while the launch itself still moves with the observed face.
pub(super) fn geometry(face: f64) -> (f64, f64, f64) {
    const TIP: [f64; 10] = [
        -46.530693381289716,
        -43.34735431891124,
        -52.19925081468793,
        -61.25638778033978,
        -65.82663240959798,
        -47.40601423875689,
        14.572258613653547,
        6.092464152143402,
        -30.9657476088245,
        3.7651640470810337,
    ];
    let u = (face - 250.).clamp(0., 150.) / 30.;
    let i = (u as usize).min(4);
    let base = TIP[i] + (TIP[i + 1] - TIP[i]) * (u - i as f64);
    let height = (face.clamp(250., 400.) - 300.) / 60.;
    (base, TIP[6] + TIP[7] * height, -TIP[8] - TIP[9] * height)
}

/// Three equal-mass residual groups. Forecast once from the observed
/// launch pose. Never recursively feed a synthetic face back as a new frame.
pub(crate) fn heights(cast: Cast, motion: Option<Motion>, margin: f64, world: usize) -> [f64; 3] {
    let baseline = |n: usize| {
        cast.curve.feet_y(cast.elapsed + n as f64 / 60.) - cast.curve.feet_y(cast.elapsed)
    };
    if world == 0 {
        return [cast.face; 3];
    }
    let lead = world.min(MOTION.len());
    let delta = baseline(lead);
    let Some(observation) = motion else {
        return [cast.face + baseline(world); 3];
    };
    let f = (cast.face - 280.) / 60.;
    let v = observation.drop.min(30.) / 10.;
    let s = f64::from(cast.pose) / 40.;
    let h = (f64::from(observation.feet) - cast.face - 32.) / 10.;
    let m = (margin - 0.2) / 0.1;
    let z = delta / lead as f64 / 10.;
    let features = [1., f, v, h, s, m, z, f * f, f * s, f * v, f * m, m * v];
    let correction: f64 = MOTION[lead - 1]
        .iter()
        .zip(features)
        .map(|(w, x)| w * x)
        .sum();
    // Long horizons have very few labels. Carry the last learned
    // displacement correction along the original swing beyond lead 16.
    let center = cast.face + correction + (baseline(world) - delta);
    RESIDUAL[lead - 1].map(|e| center + e)
}

pub(crate) fn transition(steps: usize, group: usize) -> [f64; 3] {
    let row = TRANSITION[steps - 1][group];
    let sum = row.iter().sum::<f64>();
    row.map(|x| x / sum)
}
