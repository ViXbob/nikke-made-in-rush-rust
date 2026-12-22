//! Unattached pickup shots after a swing. Only the pre-press view and
//! motion estimate enter the reward. Never label an observed catch here.
mod coast_fit;
mod conditional;
mod marginal;
pub(crate) mod trajectory;
mod value;
use super::{Prediction, ROOT_X};
use crate::{
    model::Profile,
    vision::{Mark, Scene, kind::*},
};
pub(crate) use conditional::PickupFit;
pub(crate) use value::Study;

pub(crate) const TICKS: usize = 9;
pub(crate) const OUTWARD: usize = 7;
pub(crate) const HOLD: f64 = TICKS as f64 / 60.;

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Reward {
    pub gold: f64,
    pub silver: f64,
    /// Points from pickups not already expected on the coast.
    pub coins: f64,
    /// Score-equivalent planning value, not points on the result card.
    pub props: f64,
    pub heal: f64,
    pub shield: f64,
    pub magnet: f64,
    /// Part of coins attributable to the pull. Never add this twice.
    pub magnet_coins: f64,
    pub hp_value: f64,
    pub shield_effect: f64,
    pub extra_rush: f64,
    pub fragment: f64,
    pub wait: f64,
    pub wait_one: f64,
    pub wait_expected: f64,
    pub wait_probability: f64,
    pub earliest: f64,
    pub ticks: usize,
    pub fire: bool,
}

impl Reward {
    pub fn total(self) -> f64 {
        self.coins + self.props
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Cast {
    /// Latest outward tick reachable before the planned release.
    pub ticks: usize,
    pub face: f64,
    /// Proposed launch height only. Preserve the observed pose for
    /// body and magnet calculations on the unaltered swing.
    pub projected: Option<f64>,
    /// Horizontal separation of the observed face and feet during the spin.
    pub pose: i32,
    pub speed: f64,
    pub elapsed: f64,
    pub curve: Prediction,
    pub response: [f64; 3],
    pub hp: i32,
    pub shield: bool,
}

fn distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1]];
    let v = [p[0] - a[0], p[1] - a[1]];
    let t = ((u[0] * v[0] + u[1] * v[1]) / (u[0] * u[0] + u[1] * u[1]).max(1.)).clamp(0., 1.);
    (v[0] - t * u[0]).hypot(v[1] - t * u[1])
}

impl Cast {
    // Manual runs 1..4, first visible outward samples before any latch.
    // As Ade descends the hand and tip move in opposite directions.
    // Check each observed game step of the extending rope, including
    // the tip. Count each pickup once over the whole cast.
    fn contact(&self, item: Mark, lag: usize, p: Profile, wait: f64) -> (f64, usize) {
        let (x, y) = item.center();
        let face = self.projected.unwrap_or_else(|| {
            self.face + self.curve.feet_y(self.elapsed + wait) - self.curve.feet_y(self.elapsed)
        });
        let continuous = p.collection.is_some_and(|s| s.projection.is_some());
        let (origin, delay, rise) = if continuous {
            trajectory::geometry(face)
        } else if face < 300. {
            (-46., 14., 32.)
        } else if face < 355. {
            (-54., 16., 30.)
        } else {
            (-60., 16., 25.)
        };
        let mut best = (0., lag);
        let fit = p.collection.and_then(|s| s.conditional);
        let mut clearance = conditional::Clearance::default();
        for tick in lag..=self.ticks {
            let time = tick as f64;
            let slot = (tick - lag) as f64;
            let target = [
                f64::from(x) - self.speed * (time / 60. + wait),
                f64::from(y),
            ];
            let root = f64::from(ROOT_X);
            let hand = [
                root + p.hook_dx,
                face - 18. + (10. + (face - 280.) * 0.08) * time + 0.5 * time * time,
            ];
            let tip = [
                root + p.launch_dx + p.hook_dx * slot,
                face + origin + delay * (lag - 1) as f64 - rise * slot + 0.5 * slot * (slot - 1.),
            ];
            let d = distance(target, hand, tip);
            if fit.is_some() {
                clearance.observe(d, tick, lag);
                continue;
            }
            // Pinned schemas 19–22 use the original gold-only calibration.
            let chance = if d < 15. {
                0.94
            } else if d < 25. {
                0.36
            } else {
                0.
            };
            if chance > best.0 {
                best = (chance, tick);
                if chance == 0.94 {
                    break;
                }
            }
        }
        if let Some(fit) = fit {
            let penalty = p
                .collection
                .and_then(|s| s.height)
                .map_or(0., |h| h.penalty(face));
            let limit = if continuous { 92. } else { 88. };
            if clearance.closest >= limit {
                return (0., clearance.tick);
            }
            return fit.predict(clearance, self.speed, face, self.pose, item.kind, penalty);
        }
        best
    }

    fn probability(&self, mark: Mark, p: Profile, wait: f64) -> f64 {
        self.response
            .iter()
            .enumerate()
            .map(|(i, w)| w * self.contact(mark, i + 1, p, wait).0)
            .sum()
    }

    pub fn reward(&self, scene: &Scene, p: Profile, wait: f64) -> Reward {
        let mut r = Reward::default();
        let Some(fit) = p.measured else {
            return r;
        };
        if let Some(study) = p.collection {
            return self.marginal(scene, p, wait, study);
        }
        // Preserve the original arithmetic and tie decisions for schema 19.
        let mut specials = [0.0_f64; 4];
        for mark in scene
            .objects()
            .iter()
            .copied()
            .filter(|m| is_pickup(m.kind) && m.quality > 0)
        {
            let (x, y) = mark.center();
            if f64::from(x - ROOT_X) - self.speed * wait <= p.pickup_radius {
                continue;
            }
            let crossing = f64::from(x - ROOT_X) / self.speed;
            let dy = self.curve.feet_y(self.elapsed + crossing) - f64::from(y);
            // Use the union of the measured and ordinary body bands.
            // Reaching these items on foot would pay the same reward.
            if (fit.pickup_y[0].min(-18.)..=fit.pickup_y[1].max(74.)).contains(&dy) {
                continue;
            }
            let chance = self.probability(mark, p, wait);
            let prop = match mark.kind {
                GOLD => {
                    r.gold += chance;
                    continue;
                }
                SILVER => {
                    r.silver += chance;
                    continue;
                }
                CHOCOLATE => 0,
                SHIELD => 1,
                MAGNET => 2,
                FRAGMENT => 3,
                _ => continue,
            };
            // Nearby power-ups may overlap. Value at most one of each.
            specials[prop] = specials[prop].max(chance);
        }
        let [heal, shield, magnet, fragment] = specials;
        let healed = p.heal.min(f64::from((100 - self.hp).max(0)));
        let absorbed = if self.shield { 0. } else { p.damage };
        let rush = if (0..4).contains(&scene.fragments) {
            fit.rush_silver / 4.
        } else {
            0.
        };
        r.heal = p.silver * heal * healed * fit.hp_silver;
        r.shield = p.silver * shield * absorbed * fit.hp_silver;
        r.magnet = p.silver * magnet * fit.magnet_silver;
        r.fragment = p.silver * fragment * rush;
        r.props = r.heal + r.shield + r.magnet + r.fragment;
        r.coins = p.gold * r.gold + p.silver * r.silver;
        r
    }
}

#[cfg(test)]
#[path = "../../tests/unit/physics/collection.rs"]
mod tests;
