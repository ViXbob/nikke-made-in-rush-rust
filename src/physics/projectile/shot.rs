//! Contact forecast for a proposed or observed shot, independent of the
//! decision to spend it. No future observations, latch or gate fields.
use super::{Hit, Intercept, Ray, calibrated, intersect, probability::Timing};
use crate::{
    model::ModelSnapshot,
    physics::{ROOT_X, launch::Pose},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// A pinned forecast profile for bulk evaluation.
pub struct ShotPredictor(ModelSnapshot);

impl ShotPredictor {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let model = ModelSnapshot::parse(bytes)?;
        ensure!(model.shots.is_some(), "missing shot probabilities");
        Ok(Self(model))
    }

    pub fn predict(&self, input: &ProjectileInput) -> Result<ProjectileForecast> {
        forecast(input, &self.0)
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum ShotKind {
    Grapple,
    Transfer,
}

/// Coordinates are reference pixels. Speed is positive scroll in px/s.
/// Descent is face movement per observed world step, positive down.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectileInput {
    pub id: String,
    pub kind: ShotKind,
    pub lamp: Option<[i32; 2]>,
    pub speed: Option<f64>,
    pub face: Option<f64>,
    #[serde(default)]
    pub face_x: Option<i32>,
    pub feet: Option<f64>,
    pub descent: Option<f64>,
    #[serde(default)]
    pub rush: bool,
    #[serde(default)]
    pub manual: bool,
    pub timing: Option<Timing>,
}

/// Arrays are ordered by response delay in world steps, starting at one.
#[derive(Debug, Serialize)]
pub struct ProjectileForecast {
    pub id: String,
    pub hit: bool,
    pub reason: &'static str,
    pub estimated_pose: bool,
    pub delay_probabilities: [f64; 3],
    pub hit_given_delay: [f64; 3],
    pub hit_probability: f64,
    pub miss_probability: f64,
    pub outer: f64,
    pub inner: f64,
    pub sampled: f64,
    pub unsupported: f64,
    pub paths: [&'static str; 3],
}

// Live-23..29 medians of (first hook Y - face Y, rise per step).
// A clean outward pair with a lamp supplies one observation. Use no
// contact label to select it. Sparse third responses borrow lag two.
struct Rays {
    first: [f64; 2],
    second: [f64; 2],
}
const RISING: Rays = Rays {
    first: [-61., 46.],
    second: [-63., 46.],
};
const DESCENDING: Rays = Rays {
    first: [-54., 38.],
    second: [-45., 37.],
};

/// Outbound sweep of a descending first grapple. The segment solver
/// caps the outward leg at seven world steps after the first response.
pub(crate) fn descending(
    lamp: (i32, i32),
    speed: f64,
    face: f64,
    lag: usize,
    p: crate::model::Profile,
) -> Intercept {
    initial(lamp, speed, face, lag, p, false)
}

pub(crate) fn initial(
    lamp: (i32, i32),
    speed: f64,
    face: f64,
    lag: usize,
    p: crate::model::Profile,
    rising: bool,
) -> Intercept {
    let rays = if rising { RISING } else { DESCENDING };
    let [offset, rise] = if lag == 1 { rays.first } else { rays.second };
    let ray = Ray {
        y: face + offset,
        rise,
        seen: true,
        fitted: lag <= 2,
        sampled: true,
    };
    intersect(lamp, speed, ray, lag as f64, p.settle_us * 60e-6, Some(p))
}
const RUSH_TRANSFER: Rays = Rays {
    first: [-38., 30.],
    second: [-23., 29.],
};

pub fn forecast_shot(input: &ProjectileInput) -> Result<ProjectileForecast> {
    static MODEL: LazyLock<Result<ModelSnapshot>> = LazyLock::new(ModelSnapshot::builtin);
    let model = MODEL.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
    forecast(input, model)
}

pub(crate) fn forecast(
    input: &ProjectileInput,
    model: &ModelSnapshot,
) -> Result<ProjectileForecast> {
    let fit = model
        .shots
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("missing shot probabilities"))?;
    let (paths, estimated_pose) = simulate(input, model)?;
    let weights = fit.delay(
        input.manual,
        input.kind,
        input.rush,
        input.speed,
        input.timing,
    );
    let mut out = ProjectileForecast {
        id: input.id.clone(),
        hit: false,
        reason: if input.lamp.is_none() {
            "no-lamp"
        } else {
            "lamp-behind"
        },
        estimated_pose,
        delay_probabilities: weights,
        hit_given_delay: [0.; 3],
        hit_probability: 0.,
        miss_probability: 1.,
        outer: 0.,
        inner: 0.,
        sampled: 0.,
        unsupported: 0.,
        paths: ["miss"; 3],
    };
    let Some(paths) = paths else {
        return Ok(out);
    };
    for (i, (h, w)) in paths.into_iter().zip(weights).enumerate() {
        out.hit_given_delay[i] = fit.contact.probability(h, input.kind);
        out.hit_probability += w * out.hit_given_delay[i];
        if h.unsupported || out.estimated_pose {
            out.unsupported += w;
        }
        if h.hit != Hit::Miss {
            out.outer += w;
        }
        if h.swept_inner {
            out.inner += w;
        }
        if h.hit == Hit::Core {
            out.sampled += w;
        }
        out.paths[i] = match (h.hit, h.swept_inner, h.unsupported) {
            (Hit::Core, _, _) => "core",
            (Hit::Marginal, true, _) => "swept",
            (Hit::Marginal, false, _) => "outer",
            (Hit::Miss, _, true) => "unfitted",
            _ => "miss",
        };
    }
    out.hit_probability = out.hit_probability.clamp(0., 1.);
    out.miss_probability = 1. - out.hit_probability;
    out.hit = out.hit_probability >= 0.5;
    out.reason = if out.hit {
        "possible-contact"
    } else {
        "insufficient-contact"
    };
    Ok(out)
}

pub(crate) fn simulate(
    input: &ProjectileInput,
    model: &ModelSnapshot,
) -> Result<(Option<[Intercept; 3]>, bool)> {
    ensure!(
        input.timing.is_none_or(Timing::valid),
        "invalid shot timing"
    );
    let Some([x, y]) = input.lamp.filter(|lamp| lamp[0] > ROOT_X) else {
        return Ok((None, false));
    };
    let speed = input
        .speed
        .ok_or_else(|| anyhow::anyhow!("missing scroll speed"))?;
    ensure!(speed.is_finite() && speed > 0., "invalid scroll speed");
    ensure!(
        (0..960).contains(&x) && (0..740).contains(&y),
        "invalid target"
    );
    ensure!(
        input.face_x.is_none_or(|x| (0..960).contains(&x))
            && [input.face, input.feet]
                .into_iter()
                .flatten()
                .all(|v| (0.0..740.).contains(&v))
            && input.descent.is_none_or(f64::is_finite),
        "invalid launch pose"
    );
    let p = model.physics;
    let fit = p
        .launch
        .ok_or_else(|| anyhow::anyhow!("missing transfer geometry"))?;
    let (rays, default_face) = match input.kind {
        ShotKind::Grapple if input.descent.is_some_and(|v| v > 0.) => (Some(DESCENDING), 428.),
        ShotKind::Grapple => (Some(RISING), 416.),
        ShotKind::Transfer if input.rush => (Some(RUSH_TRANSFER), 318.),
        ShotKind::Transfer => (None, 368.),
    };
    let face = input.face.unwrap_or(default_face);
    let estimated_pose = input.face.is_none()
        || (rays.is_none() && (input.feet.is_none() || input.descent.is_none()));
    let paths = std::array::from_fn(|i| {
        let lag = i + 1;
        if model.schema >= 16
            && matches!(input.kind, ShotKind::Grapple)
            && !estimated_pose
            && !input.rush
            && input.descent.is_some_and(|dy| dy > 0.)
        {
            return descending((x, y), speed, face, lag, p);
        }
        let available = 0.135 * 60.;
        if let Some(ref r) = rays {
            let [offset, rise] = if i == 0 { r.first } else { r.second };
            let ray = Ray {
                y: face + offset,
                rise,
                seen: true,
                fitted: lag <= 2 && !estimated_pose,
                sampled: true,
            };
            intersect((x, y), speed, ray, lag as f64, available, Some(p))
        } else {
            let pose = Pose {
                face,
                feet: input.feet.unwrap_or(face + 34.),
                descent: input.descent.unwrap_or(19.),
                lag,
            };
            let mut path = calibrated((x, y), speed, pose, lag as f64, available, p, fit);
            if !estimated_pose && let Some(contact) = &model.shots {
                super::transfer::refine(
                    &mut path,
                    (x - super::transfer::offset(face, input.face_x), y),
                    speed,
                    pose,
                    [lag as f64, available, 0.],
                    p,
                    contact.study(model.schema),
                );
            }
            path
        }
    });
    Ok((Some(paths), estimated_pose))
}

#[cfg(test)]
#[path = "../../../tests/unit/physics/shot.rs"]
mod tests;
