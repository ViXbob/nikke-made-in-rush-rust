//! The same support and release conditions apply to a measured latch
//! and a possible future continuation. No fitted curve supplies terrain.
use super::{
    Prediction,
    fast::{self, SwingFit},
    reference::{self, CALIBRATED},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unsupported {
    Speed,
    Hook,
    Schedule,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    pub curve: Prediction,
    pub margin_s: f64,
}

impl Flight {
    /// Initial grapple timing uses vertical motion alone. Projecting a
    /// contact horizontally is a separate operation with its own error.
    pub fn jump() -> Self {
        Self {
            curve: super::jump::CALIBRATED.predict(None, None).unwrap(),
            margin_s: super::jump::MARGIN,
        }
    }

    /// Original joint ground-route fit, including historical replays.
    pub fn ground_route(speed: f64) -> Result<Self, Unsupported> {
        if !reference::JUMP_SPEED.contains(&speed) {
            return Err(Unsupported::Speed);
        }
        Ok(Self {
            curve: CALIBRATED
                .predict(Some(speed), None)
                .ok_or(Unsupported::Speed)?,
            margin_s: reference::JUMP_MARGIN,
        })
    }

    /// `delay` measures time from the shot to the *fit origin*. Rush
    /// and unowned latches supply no release schedule for a fast fit.
    pub fn swing(
        speed: f64,
        hook: i32,
        fit: Option<SwingFit>,
        delay: Option<f64>,
    ) -> Result<Self, Unsupported> {
        if reference::SWING_SPEED.contains(&speed) {
            let hook = f64::from(hook);
            if !reference::HOOK.contains(&hook) {
                return Err(Unsupported::Hook);
            }
            return Ok(Self {
                curve: CALIBRATED
                    .predict(Some(speed), Some(hook))
                    .ok_or(Unsupported::Speed)?,
                margin_s: reference::SWING_MARGIN,
            });
        }
        let fit = fit
            .filter(|fit| fit.supports(speed))
            .ok_or(Unsupported::Speed)?;
        if !(fit.hook[0]..=fit.hook[1]).contains(&hook) {
            return Err(Unsupported::Hook);
        }
        let delay = delay.filter(|t| *t >= 0.).ok_or(Unsupported::Schedule)?;
        let (curve, margin_s) = fit
            .predict(speed, hook, fast::HOLD - delay)
            .ok_or(Unsupported::Schedule)?;
        Ok(Self { curve, margin_s })
    }

    pub fn parts(self) -> (Prediction, f64) {
        (self.curve, self.margin_s)
    }

    /// A landing is uncertain in both time and position. The center
    /// remains a continuous prediction until it reaches raster geometry.
    pub fn contact(self, elapsed: f64, speed: f64) -> Option<Contact> {
        let seconds = self.curve.seconds - elapsed;
        if !seconds.is_finite() || !speed.is_finite() || speed <= 0. || seconds < -self.margin_s {
            return None;
        }
        Some(Contact {
            travel_px: speed * seconds.max(0.),
            pad_px: (speed * self.margin_s).ceil() as i32,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    pub travel_px: f64,
    pub pad_px: i32,
}

#[cfg(test)]
#[path = "../../tests/unit/physics/forecast.rs"]
mod tests;
