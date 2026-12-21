//! Model coasting and an instantaneous magnetic pull on the observed
//! items. Keep delay hypotheses separate until each item has been
//! credited at most once. Never generate new items from future frames.
use super::{Cast, Mark, Profile, ROOT_X, Reward, Scene, Study};
use crate::vision::kind::*;

#[derive(Clone, Copy, Default)]
struct Pulse {
    probability: f64,
    time: f64,
    y: f64,
}

impl Pulse {
    fn consider(&mut self, cast: &Cast, probability: f64, time: f64) {
        if probability > self.probability {
            let offset = (cast.curve.feet_y(cast.elapsed) - cast.face) / 2.;
            *self = Self {
                probability,
                time,
                y: cast.curve.feet_y(cast.elapsed + time) - offset,
            };
        }
    }

    fn pull(self, dx: f64, y: f64, speed: f64) -> f64 {
        let x = dx - speed * self.time;
        if self.probability <= 0. || x < 0. || x.hypot(y - self.y) > 466. {
            return 0.;
        }
        // First-step attraction proxy in 98 training events. The farthest
        // positive is an evidence limit, not a measured game boundary.
        self.probability * (603. / 849.)
    }
}

#[derive(Default)]
struct Fields {
    hook: [Pulse; 3],
    coast: Pulse,
    replacement_s: Option<f64>,
}

impl Cast {
    fn crossing(&self, item: Mark) -> (f64, f64) {
        let (x, y) = item.center();
        (f64::from(x - ROOT_X) / self.speed, f64::from(y))
    }

    fn coast(&self, cross: f64, y: f64, p: Profile) -> f64 {
        let band = p.measured.unwrap().pickup_y;
        let low = band[0].min(-18.);
        let high = band[1].max(74.);
        let dy = |t: f64| self.curve.feet_y(self.elapsed + t.max(0.)) - y;
        // Keep the original ordinary-body exclusion. In addition, sweep
        // the contact interval under early, nominal and late swing timing.
        if (low..=high).contains(&dy(cross)) {
            return 1.;
        }
        if !p.collection.is_some_and(|s| s.coast) {
            return 0.;
        }
        let half = p.pickup_radius / self.speed;
        let overlap = |shift: f64| {
            let a = dy(cross - half + shift);
            let b = dy(cross + half + shift);
            f64::from(a.min(b) <= high && a.max(b) >= low)
        };
        (overlap(-p.swing_error) + 2. * overlap(0.) + overlap(p.swing_error)) / 4.
    }

    fn fields(&self, scene: &Scene, p: Profile, wait: f64, study: Study) -> Fields {
        let mut fields = Fields::default();
        if !study.magnet && !study.shield {
            return fields;
        }
        for &mark in scene.objects() {
            if mark.quality <= 0 || !matches!(mark.kind, MAGNET | SHIELD) {
                continue;
            }
            let (cross, y) = self.crossing(mark);
            if cross <= 0. {
                continue;
            }
            let body = self.coast(cross, y, p);
            if mark.kind == SHIELD {
                if body == 1. {
                    let time = (cross - wait).max(0.);
                    fields.replacement_s = Some(time.min(fields.replacement_s.unwrap_or(time)));
                }
                continue;
            }
            if !study.magnet {
                continue;
            }
            if study.coast {
                fields.coast.consider(self, body, cross);
            }
            if body == 1. || (cross - wait) * self.speed <= p.pickup_radius {
                continue;
            }
            for (i, pulse) in fields.hook.iter_mut().enumerate() {
                let (chance, tick) = self.contact(mark, i + 1, p, wait);
                pulse.consider(self, chance * (1. - body), wait + tick as f64 / 60.);
            }
        }
        fields
    }

    pub(super) fn marginal(&self, scene: &Scene, p: Profile, wait: f64, study: Study) -> Reward {
        let mut r = Reward::default();
        let fields = self.fields(scene, p, wait, study);
        let values = self.values(
            scene,
            p,
            fields.replacement_s.unwrap_or(f64::INFINITY),
            &mut r,
        );
        let mut direct = [0.0_f64; 4];
        let mut combined = direct;
        for &mark in scene.objects() {
            if !is_pickup(mark.kind) || mark.quality <= 0 || (study.magnet && mark.kind == MAGNET) {
                continue;
            }
            let (cross, y) = self.crossing(mark);
            let dx = f64::from(mark.center().0 - ROOT_X);
            if dx - self.speed * wait <= p.pickup_radius {
                continue;
            }
            let remaining =
                (1. - self.coast(cross, y, p)) * (1. - fields.coast.pull(dx, y, self.speed));
            if remaining <= 0. {
                continue;
            }
            let mut rope = 0.;
            let mut extra = 0.;
            for (i, weight) in self.response.iter().enumerate() {
                let (hit, _) = self.contact(mark, i + 1, p, wait);
                let pull = fields.hook[i].pull(dx, y, self.speed);
                rope += weight * hit;
                extra += weight * (1. - hit) * pull;
            }
            let base = rope * remaining;
            let added = extra * remaining;
            let total = base + added;
            let prop = match mark.kind {
                GOLD => {
                    r.gold += total;
                    r.magnet_coins += added * p.gold;
                    continue;
                }
                SILVER => {
                    r.silver += total;
                    r.magnet_coins += added * p.silver;
                    continue;
                }
                CHOCOLATE => 0,
                SHIELD => 1,
                MAGNET => 2,
                FRAGMENT => 3,
                _ => continue,
            };
            direct[prop] = direct[prop].max(base);
            combined[prop] = combined[prop].max(total);
        }
        r.coins = p.gold * r.gold + p.silver * r.silver;
        // Preserve the exact multiplication order of an unchanged term.
        // One ULP can otherwise reverse the original >= comparison on ties.
        let fit = p.measured.unwrap();
        if study.health {
            r.heal = direct[0] * values.heal;
            r.shield = direct[1] * values.shield;
        } else {
            let healed = p.heal.min(f64::from((100 - self.hp).max(0)));
            r.heal = p.silver * direct[0] * healed * fit.hp_silver;
            r.shield = p.silver * direct[1] * p.damage * fit.hp_silver * r.shield_effect;
        }
        r.fragment = if !study.rush && (0..4).contains(&scene.fragments) {
            p.silver * direct[3] * (fit.rush_silver / 4.)
        } else {
            direct[3] * values.fragment
        };
        // Magnet coins already enter the HUD estimate. Only its marginal
        // prop benefit belongs here. No nested magnet credit.
        r.magnet = if study.magnet {
            (combined[0] - direct[0]) * values.heal
                + (combined[1] - direct[1]) * values.shield
                + (combined[3] - direct[3]) * values.fragment
        } else {
            p.silver * direct[2] * fit.magnet_silver
        };
        r.props = r.heal + r.shield + r.magnet + r.fragment;
        r
    }
}
