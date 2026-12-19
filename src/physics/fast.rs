//! A local full-swing correction for the observed high-speed release policy.
//! Retain the existing hook-dependent basis. Each completed flight contributes
//! one time residual and one measured foot residual per phase knot.
use super::{
    Prediction,
    reference::{CALIBRATED, SWING_SPEED},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

// Every other knot of the reference spline. Integer reference pixels keep
// the residual small enough to carry inside a beam prediction.
pub(super) const KNOTS: usize = 9;
pub(crate) const HOLD: f64 = 0.640; // recorded fallback schedule for this fit

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwingFit {
    pub max_speed: f64,
    pub hook: [i32; 2],
    pub release_s: [f64; 2],
    pub duration_shift_s: f64,
    pub feet_shift_px: [i16; KNOTS],
    pub margin_s: f64,
    pub margin_px: f64,
    pub training: u32,
    pub development: u32,
    pub covered: u32,
}
#[derive(Debug)]
pub(crate) struct Landing {
    pub speed: f64,
    pub hook: i32,
    pub release: f64,
    pub duration: f64,
    /// Time after confirmation and observed foot height.
    pub samples: Vec<(f64, f64)>,
    pub session: u32,
    pub run: u32,
    pub frame: usize,
}

pub(super) fn interpolate(v: [i16; KNOTS], phase: f64) -> f64 {
    let u = phase.clamp(0., 1.) * (KNOTS - 1) as f64;
    let i = (u as usize).min(KNOTS - 2);
    let y = f64::from(v[i]);
    y + (u - i as f64) * (f64::from(v[i + 1]) - y)
}
fn quantile(mut values: Vec<f64>, q: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * q).round() as usize]
}

impl Landing {
    fn baseline(&self) -> Prediction {
        CALIBRATED
            .predict(Some(self.speed), Some(f64::from(self.hook)))
            .unwrap()
    }
    fn residual(&self, k: usize) -> Option<f64> {
        let phase = k as f64 / (KNOTS - 1) as f64;
        let target = phase * self.duration;
        let &(t, y) = self
            .samples
            .iter()
            .min_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()))?;
        // One interval of occlusion is acceptable. Do not bridge an
        // unobserved section of a flight with predicted feet.
        let p = self.baseline();
        ((t - target).abs() <= 2. / 60.).then(|| y - p.feet_y(t * p.seconds / self.duration))
    }

    pub fn errors(&self, fit: SwingFit) -> Option<(f64, f64)> {
        let (p, _) = fit.predict(self.speed, self.hook, self.release)?;
        let height = quantile(
            self.samples
                .iter()
                .map(|&(t, y)| (p.feet_y(t) - y).abs())
                .collect(),
            0.95,
        );
        Some(((p.seconds - self.duration).abs(), height))
    }
}

impl SwingFit {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.max_speed > *SWING_SPEED.end()
                && self.max_speed <= 1150.
                && self.hook[0] >= 287
                && self.hook[0] < self.hook[1]
                && self.hook[1] <= 750
                && self.release_s[0] > 0.
                && self.release_s[0] < self.release_s[1]
                && self.release_s[1] <= HOLD
                && self.duration_shift_s.abs() <= 0.25
                && self.feet_shift_px.iter().all(|v| v.unsigned_abs() <= 150)
                && (0.0..=0.25).contains(&self.margin_s)
                && self.margin_s > 0.
                && (0.0..=150.).contains(&self.margin_px)
                && self.training >= KNOTS as u32
                && self.development > 0
                && self.covered <= self.development
                && self.covered == self.development,
            "invalid high-speed swing fit"
        );
        Ok(())
    }

    pub fn supports(self, speed: f64) -> bool {
        speed > *SWING_SPEED.end() && speed <= self.max_speed
    }

    pub fn predict(self, speed: f64, hook: i32, release: f64) -> Option<(Prediction, f64)> {
        if !self.supports(speed)
            || !(self.hook[0]..=self.hook[1]).contains(&hook)
            || !(self.release_s[0]..=self.release_s[1]).contains(&release)
        {
            return None;
        }
        let mut p = CALIBRATED.predict(Some(speed), Some(f64::from(hook)))?;
        p.seconds += self.duration_shift_s;
        p.residual = Some(self.feet_shift_px);
        Some((p, self.margin_s))
    }

    /// Fit coefficients on earlier sessions only. Tune the interval on
    /// training errors plus one sampling tick and test it on development.
    /// Restrict activation to a replicated training and development fit.
    pub fn fit(train: &[&Landing], dev: &[&Landing]) -> Option<Self> {
        let independent = |v: &[&Landing]| {
            v.iter()
                .map(|l| (l.session, l.run))
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        };
        if train.len() < KNOTS || independent(train) < 2 {
            return None;
        }
        let mut offsets = [0; KNOTS];
        for (i, out) in offsets.iter_mut().enumerate() {
            let xs = train
                .iter()
                .filter_map(|p| p.residual(i))
                .collect::<Vec<_>>();
            if xs.len() * 2 < train.len() {
                return None;
            }
            *out = quantile(xs, 0.5).round() as i16;
        }
        let mut fit = Self {
            max_speed: train.iter().map(|p| p.speed).reduce(f64::max)?,
            hook: [
                train.iter().map(|p| p.hook).min()?,
                train.iter().map(|p| p.hook).max()?,
            ],
            // Observed dispatch follows the logical release by at most
            // one ordinary sample on these flights.
            release_s: [
                train.iter().map(|p| p.release).reduce(f64::min)? - 1. / 60.,
                train.iter().map(|p| p.release).reduce(f64::max)? + 1. / 60.,
            ],
            duration_shift_s: quantile(
                train
                    .iter()
                    .map(|p| p.duration - p.baseline().seconds)
                    .collect(),
                0.5,
            ),
            feet_shift_px: offsets,
            training: train.len() as u32,
            development: 0,
            covered: 0,
            margin_s: 0.,
            margin_px: 0.,
        };
        let residuals = train
            .iter()
            .filter_map(|p| p.errors(fit))
            .collect::<Vec<_>>();
        // Small sample. Retain the largest per-flight error and a tick
        // of uncertainty in the first observed grounded pose.
        fit.margin_s = residuals.iter().map(|e| e.0).reduce(f64::max)? + 1. / 60.;
        fit.margin_px = residuals.iter().map(|e| e.1).reduce(f64::max)?;
        let mut accepted = Vec::new();
        for &p in dev {
            if let Some((time, _)) = p.errors(fit) {
                fit.development += 1;
                fit.covered += u32::from(time <= fit.margin_s);
                accepted.push(p);
            }
        }
        (independent(&accepted) >= 2 && fit.validate().is_ok()).then_some(fit)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/physics/fast.rs"]
mod tests;
