//! Per-attempt causal estimates. A repeat contributes to cadence but
//! never creates a second contact, hook sample or hazard observation.
use super::{Decision, belief};
use crate::model::{self, Mode, ModelSnapshot, Profile, batch::Event};
use crate::physics::Frame;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Forecast {
    pub handoff: crate::model::Handoff,
    pub grapple: Option<crate::physics::projectile::probability::Grapple>,
    pub transfer: Option<crate::physics::projectile::probability::Transfer>,
    pub schema: u32,
    pub profile: Profile,
    pub cadence: [f64; 4],
    pub after_repeat: [f64; 4],
    pub after_step: [[f64; 4]; 2],
    pub repeat_us: u32,
    pub interval_us: u32,
    pub same_lamp: bool,
    pub lamp_age_us: u32,
    pub speed: f64,
    pub noise: f64,
    pub cross_offset: f64,
    pub fast_supported: bool,
    pub event: Option<Event>,
    pub brier: Option<f64>,
}

impl Forecast {
    pub fn rescue(self) -> crate::physics::projectile::transfer::Rescue {
        self.transfer
            .and_then(|m| m.study.rescue)
            .unwrap_or_default()
    }
    pub fn recent(self, age: f64) -> bool {
        age >= 0. && age * 1e6 <= f64::from(self.repeat_us) + 0.5
    }
}

#[derive(Clone, Copy)]
struct Prior {
    t: f64,
    row: usize,
    prediction: [f64; 4],
}

#[cfg_attr(test, derive(Clone))]
pub(crate) struct Online {
    pub(super) base: Arc<ModelSnapshot>,
    adapt: bool,
    previous: Option<Prior>,
    lamp: Option<(f64, i32)>,
    recent: model::Distribution,
    cross: Option<f64>,
    speed_error: f64,
    noise: f64,
    context: Option<bool>,
}

impl Online {
    pub fn new(base: Arc<ModelSnapshot>, mode: Mode) -> Self {
        Self {
            adapt: mode != Mode::Frozen,
            previous: None,
            lamp: None,
            recent: [[0.; 4]; model::ROWS],
            cross: None,
            speed_error: 0.,
            noise: base.physics.scroll_error,
            context: None,
            base,
        }
    }
    pub fn reset(&mut self) {
        self.previous = None;
        self.lamp = None;
        self.cross = None;
        self.speed_error = 0.;
        self.noise = self.base.physics.scroll_error;
        self.context = None;
        self.recent = [[0.; 4]; model::ROWS];
    }
    fn forecast(&self, row: usize) -> [f64; 4] {
        let n = self.base.prior_strength;
        let x = self.recent[row];
        let total = x.iter().sum::<f64>() + n;
        std::array::from_fn(|i| (self.base.cadence[row][i] * n + x[i]) / total)
    }
    pub fn observe(&mut self, f: Frame, e: &belief::Estimate, rush: bool) -> Forecast {
        if self.context.is_some_and(|old| old != rush) {
            self.reset();
        }
        self.context = Some(rush);
        let p = self.base.physics;
        let v = f.motion.speed.unwrap_or(0.);
        let c = model::context(v, rush, self.base.cutoff_px_s);
        let prev = self.previous.take();
        let dt = prev.map_or(0., |b| f.t - b.t);
        let mut event = None;
        let mut brier = None;
        let next = e.progress.filter(|&s| s <= 3 && !e.ambiguous && v > 0.);
        if let (Some(old), Some(k)) = (prev, next)
            && dt > 0.
            && dt * 1e6 <= super::STALE_US as f64 + 0.5
        {
            // Score the previous forecast before this observation enters
            // any estimator. There is no lookahead in the next prediction.
            brier = Some(
                old.prediction
                    .iter()
                    .enumerate()
                    .map(|(j, x)| (x - f64::from(j == k as usize)).powi(2))
                    .sum(),
            );
            event = Some(Event {
                row: old.row as u8,
                step: k,
                dt_us: (dt * 1e6).round() as u32,
            });
            if self.adapt {
                let horizon = self.base.decay_seconds;
                let decay = (-dt / horizon).exp();
                for v in self.recent.iter_mut().flatten() {
                    *v *= decay;
                }
                self.recent[old.row][k as usize] += 1.;
                if k > 0
                    && let Some(dx) = f.motion.step
                    && dx > 0
                {
                    let predicted = v * f64::from(k) / 60.;
                    let err = f64::from(dx) - predicted;
                    // Bound a single noisy observation to an eighth of the
                    // correction, independently of timing prior strength.
                    let gain = 1. / self.base.prior_strength.max(8.);
                    let bound = p.scroll_error.max(1.);
                    self.speed_error +=
                        gain * (err.clamp(-bound, bound) / f64::from(k) - self.speed_error);
                    self.noise += gain * (err.abs().min(bound) - self.noise);
                }
                if let (Some((_, y)), Some(m)) = (f.feet, f.healing_y)
                    && f.face.is_some()
                    && e.motion.is_none_or(|m| m.reliable_feet)
                    && e.support.distinct
                {
                    let delta = f64::from(y - m);
                    if (delta - p.cross_offset).abs() <= p.cross_spread {
                        let old = self.cross.unwrap_or(p.cross_offset);
                        self.cross = Some(old + (delta - old) / self.base.prior_strength.max(8.));
                    }
                }
            }
        }
        if f.healing_y.is_none() {
            self.cross = None;
        }
        let row = c * 3 + usize::from(next.unwrap_or(1).min(2));
        let cadence = self.forecast(row);
        if next.is_some() {
            self.previous = Some(Prior {
                t: f.t,
                row,
                prediction: cadence,
            });
        }
        let support = &self.base.support;
        let same_lamp = self.lamp.zip(f.anchor).is_some_and(|((t, x), u)| {
            let elapsed = f.t - t;
            elapsed > 0.
                && x > u
                && (f64::from(x - u) - elapsed * v).abs()
                    <= p.recovery
                        .map_or(p.hook_width / 2., |r| r.lamp_error + self.noise)
        });
        if self.lamp.map(|p| p.1) != f.anchor {
            self.lamp = f.anchor.map(|x| (f.t, x));
        }
        let lamp_age_us = self
            .lamp
            .map_or(u32::MAX, |(t, _)| ((f.t - t) * 1e6).round() as u32);
        Forecast {
            handoff: self.base.handoff.unwrap_or_default(),
            grapple: None,
            transfer: None,
            schema: self.base.schema,
            profile: p,
            cadence,
            after_repeat: self.forecast(c * 3),
            after_step: [self.forecast(c * 3 + 1), self.forecast(c * 3 + 2)],
            same_lamp,
            lamp_age_us,
            interval_us: self.base.interval_us[c],
            repeat_us: self.base.repeat_us[c],
            speed: if v > 0. {
                v + self.speed_error * 60.
            } else {
                0.
            },
            noise: self.noise,
            cross_offset: self.cross.unwrap_or(p.cross_offset),
            fast_supported: support.fast_train > 0
                && support.fast_validation > 0
                && support.fast_covered == support.fast_validation,
            event,
            brier,
        }
    }
}

/// One policy owns the proposal. An optional shadow always has an
/// independent trajectory and can neither dispatch nor update the gate.
pub(crate) struct Player {
    pub active: super::Controller,
    shadow: Option<Box<super::Controller>>,
}

impl Player {
    pub(crate) fn needs_rush_face(&self) -> bool {
        self.shadow
            .as_deref()
            .unwrap_or(&self.active)
            .online
            .as_ref()
            .is_some_and(|o| o.base.uses_rush_face())
    }
    pub fn new(incumbent: super::Policy, model: Option<(Arc<ModelSnapshot>, Mode)>) -> Self {
        let mut active = super::Controller::new(incumbent);
        let mut shadow = None;
        if let Some((m, mode)) = model {
            let mut next = super::Controller::new(super::Policy::predictive(true));
            next.online = Some(Box::new(Online::new(m, mode)));
            if mode == Mode::Shadow {
                active = super::Controller::new(super::Policy::predictive(true));
                shadow = Some(Box::new(next));
            } else {
                active = next;
            }
        }
        Self { active, shadow }
    }
    pub fn step(
        &mut self,
        scene: &crate::vision::Scene,
        capture: u64,
        observed: u64,
        focus: bool,
    ) -> (Decision, Option<Decision>) {
        self.step_with_face(scene, capture, observed, focus, false)
    }
    pub(crate) fn step_with_face(
        &mut self,
        scene: &crate::vision::Scene,
        capture: u64,
        observed: u64,
        focus: bool,
        rush_face: bool,
    ) -> (Decision, Option<Decision>) {
        let d = self
            .active
            .step_with_face(scene, capture, observed, focus, rush_face);
        let other = self
            .shadow
            .as_mut()
            .map(|c| c.step_with_face(scene, capture, observed, focus, rush_face));
        (d, other)
    }
}
