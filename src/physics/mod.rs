//! Predict from a ground press or the first confirmed hook position.
//! Distances use the 960 x 740 image. Time is in seconds, Y increases down.
mod calibration;
pub(crate) mod descent;
pub(crate) mod fast;
mod fit;
pub(crate) mod forecast;
pub(crate) mod launch;
mod motion;
mod observations;
pub(crate) mod projectile;
mod reference;

pub use calibration::{Options, calibrate};
pub(crate) use motion::Scroll;
pub(crate) use observations::{
    Action, Frame, Press, REFERENCE, ROOT_X, attached, label, tracking_hook,
};
pub use projectile::{
    probability::Timing,
    shot::{ProjectileForecast, ProjectileInput, ShotKind, ShotPredictor, forecast_shot},
};

use anyhow::{Result, ensure};
use clap::Args;

const KNOTS: usize = 17;

#[derive(Clone, Copy, Debug)]
struct Model {
    floor_y: f64,
    delay: f64,
    jump_time: f64,
    gravity: f64,
    swing_tail: f64,
    swing_x: f64,
    // At each fraction of a completed swing, fitted feet Y at hook x=400
    // and its change per horizontal pixel of the observed hook.
    swing: [[f64; 2]; KNOTS],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Prediction {
    pub seconds: f64,
    hook: Option<f64>,
    residual: Option<[i16; fast::KNOTS]>,
}

impl Prediction {
    pub fn feet_y(self, elapsed: f64) -> f64 {
        reference::CALIBRATED.feet_y(self, elapsed)
            + self
                .residual
                .map_or(0., |v| fast::interpolate(v, elapsed / self.seconds))
    }

    pub fn fast(self) -> bool {
        self.residual.is_some()
    }
}

pub(crate) const INPUT_DELAY: f64 = reference::CALIBRATED.delay;

impl Model {
    fn launch_velocity(&self) -> f64 {
        -0.5 * self.gravity * (self.jump_time - self.delay)
    }

    fn predict(&self, speed: Option<f64>, hook: Option<f64>) -> Option<Prediction> {
        let seconds = match hook {
            None => self.jump_time,
            Some(x) => {
                self.swing_tail + (x - self.swing_x) / speed.filter(|v| v.is_finite() && *v > 0.)?
            }
        };
        if !seconds.is_finite() || seconds <= 0. {
            return None;
        }
        Some(Prediction {
            seconds,
            hook,
            residual: None,
        })
    }

    fn feet_y(&self, prediction: Prediction, elapsed: f64) -> f64 {
        let t = elapsed.clamp(0., prediction.seconds);
        let Some(x) = prediction.hook else {
            let u = (t - self.delay).max(0.);
            return self.floor_y + u * (self.launch_velocity() + 0.5 * self.gravity * u);
        };
        let phase = (KNOTS - 1) as f64 * t / prediction.seconds;
        let k = (phase as usize).min(KNOTS - 2);
        let y = |[base, slope]: [f64; 2]| base + slope * (x - 400.);
        let start = y(self.swing[k]);
        start + (phase - k as f64) * (y(self.swing[k + 1]) - start)
    }
}

#[derive(Args)]
pub struct Forecast {
    /// Positive horizontal world travel in reference pixels per second.
    #[arg(long)]
    speed: f64,
    /// X on the third settled hook observation. Omit for a ground press.
    #[arg(long)]
    hook_x: Option<f64>,
}

/// Apply the same support limits and timing margins to control and the CLI.
fn forecast(speed: f64, hook: Option<f64>) -> Result<(Prediction, f64)> {
    use reference::*;
    let (margin, range) = if let Some(x) = hook {
        ensure!(
            HOOK.contains(&x),
            "hook outside the calibrated range {HOOK:?}"
        );
        (SWING_MARGIN, SWING_SPEED)
    } else {
        (JUMP_MARGIN, JUMP_SPEED)
    };
    ensure!(
        range.contains(&speed),
        "speed outside the calibrated range {range:?}"
    );
    let p = CALIBRATED
        .predict(Some(speed), hook)
        .ok_or_else(|| anyhow::anyhow!("invalid prediction"))?;
    Ok((p, margin))
}

pub(crate) fn trajectory(speed: f64, hook: Option<i32>) -> Option<(Prediction, f64)> {
    match hook {
        Some(x) => forecast::Flight::swing(speed, x, None, None),
        None => forecast::Flight::jump(speed),
    }
    .ok()
    .map(forecast::Flight::parts)
}

pub(crate) fn swing_supported(speed: f64) -> bool {
    reference::SWING_SPEED.contains(&speed)
}

pub(crate) fn landing(speed: f64, hook: Option<i32>) -> Option<(f64, f64)> {
    trajectory(speed, hook).map(|(p, margin)| (p.seconds, margin))
}

pub fn predict(options: Forecast) -> Result<()> {
    let Forecast {
        speed,
        hook_x: hook,
    } = options;
    let model = reference::CALIBRATED;
    let (p, margin) = forecast(speed, hook)?;
    let start = if hook.is_some() {
        "confirmed attachment"
    } else {
        "ground press"
    };
    println!(
        "From {start}, estimated landing in {:.0} ms after {:.1} px of travel",
        p.seconds * 1000.,
        p.seconds * speed
    );
    println!(
        "Timing allowance +/-{:.0} ms, equivalent to +/-{:.1} px at this speed",
        margin * 1000.,
        margin * speed
    );
    println!("elapsed_ms,travel_px,feet_y");
    for j in 0..KNOTS {
        let t = p.seconds * j as f64 / (KNOTS - 1) as f64;
        println!(
            "{:.1},{:.1},{:.1}",
            1000. * t,
            t * speed,
            model.feet_y(p, t)
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/physics/model.rs"]
mod tests;
