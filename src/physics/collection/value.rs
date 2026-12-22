//! Marginal prop values from live-23..38. The replay study holds later
//! sessions out of the estimates. See docs/phase-6.0/README.md.
use super::{Cast, Profile, Reward, Scene};
use serde::{Deserialize, Serialize};

/// Serialized with schema 20 so each ablation has its own replay identity.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Study {
    pub health: bool,
    pub shield: bool,
    pub magnet: bool,
    pub rush: bool,
    pub coast: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditional: Option<super::PickupFit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<super::conditional::HeightEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<super::trajectory::Projection>,
}

/// Schema 21 independently pins the wait forecast and landing policy.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Timing {
    pub weighted_wait: bool,
    pub trajectory: bool,
}

impl Study {
    pub const ALL: Self = Self {
        health: true,
        shield: true,
        magnet: true,
        rush: true,
        coast: true,
        timing: None,
        conditional: None,
        height: None,
        projection: None,
    };

    pub const TIMED: Self = Self {
        timing: Some(Timing {
            weighted_wait: true,
            trajectory: true,
        }),
        ..Self::ALL
    };

    #[cfg(test)]
    pub const FIXED_HEIGHT: Self = Self {
        conditional: Some(super::PickupFit::ORIGINAL),
        ..Self::TIMED
    };

    pub const HEIGHT: Self = Self {
        conditional: Some(super::PickupFit::PREVIOUS),
        height: Some(super::conditional::HeightEvidence::PREVIOUS),
        ..Self::TIMED
    };

    pub const CURRENT: Self = Self {
        conditional: Some(super::PickupFit::FITTED),
        height: Some(super::conditional::HeightEvidence::FITTED),
        projection: Some(super::trajectory::Projection::Distribution),
        ..Self::TIMED
    };
}

// Median world speed, gross score per HP and seconds per HP, from
// non-overlapping five-point passive losses. Clamp beyond support.
const HEALTH: [(f64, f64, f64); 5] = [
    (596., 3779., 1.677),
    (702., 3887., 1.526),
    (810., 4157., 1.400),
    (864., 4304., 1.328),
    (977., 4493., 1.310),
];

// Median pre-Rush speed, score gain vs the previous equal-time
// interval (distance and coins), and observed Rush duration.
const RUSH: [(f64, f64, f64); 3] = [
    (664.5, 14545., 6.868),
    (746., 12705., 6.910),
    (864.75, 8665., 6.934),
];

fn interpolate(rows: &[(f64, f64, f64)], v: f64) -> (f64, f64) {
    let mut prev = rows[0];
    for &next in &rows[1..] {
        if v <= next.0 {
            let t = ((v - prev.0) / (next.0 - prev.0)).clamp(0., 1.);
            return (
                prev.1 + t * (next.1 - prev.1),
                prev.2 + t * (next.2 - prev.2),
            );
        }
        prev = next;
    }
    (prev.1, prev.2)
}

fn health_band(hp: i32) -> usize {
    (hp.clamp(0, 99) / 25) as usize
}

// A fragment adds one completed set if (inventory + future pickups)
// would otherwise finish at three modulo four. Pool future pickup
// counts by HP, independently of current inventory. The four columns
// are the current counts 0, 1, 2, 3. No future frame is read online.
const EXTRA_RUSH: [[f64; 4]; 4] = [
    [0.0364, 0.1491, 0.1538, 0.6608],
    [0.1300, 0.1973, 0.3655, 0.3072],
    [0.2152, 0.2065, 0.2724, 0.3060],
    [0.2039, 0.2579, 0.2323, 0.3060],
];

/// Conditional on a shield pickup during a safe coast. A hazard
/// ahead would already veto the shot. Only unseen terrain can damage
/// Ade before expiry. Natural replacement and Rush censor exposure.
fn shield_effect(speed: f64, replacement_s: f64, hp_seconds: f64) -> f64 {
    let lifetime: f64 = 6.33;
    let clear = 464. / speed;
    let exposed = lifetime.min(replacement_s).min(hp_seconds) - clear;
    if exposed <= 0. || clear >= lifetime {
        return 0.;
    }
    let (hits, windows) = if speed < 700. {
        (14., 3310.)
    } else if speed < 850. {
        (18., 2001.)
    } else {
        (11., 1411.)
    };
    let full: f64 = (hits + 0.5) / (windows + 1.);
    1. - (1. - full).powf(exposed / (lifetime - clear))
}

#[derive(Clone, Copy)]
pub(super) struct Values {
    pub heal: f64,
    pub shield: f64,
    pub fragment: f64,
}

impl Cast {
    pub(super) fn values(
        &self,
        scene: &Scene,
        p: Profile,
        replacement_s: f64,
        r: &mut Reward,
    ) -> Values {
        let study = p.collection.unwrap_or_default();
        let fit = p.measured.expect("collection requires measured physics");
        let band = health_band(self.hp);
        let (gross, seconds) = interpolate(&HEALTH, self.speed);
        let healed = p.heal.min(f64::from((100 - self.hp).max(0)));
        // Fraction ending near depletion rather than losing the run
        // with unused health. Near full HP a later heal can erase the gain.
        let useful = [0.8498, 0.5162, 0.3736, 0.3112][band];
        let hp_value = if study.health {
            gross * useful
        } else {
            p.silver * fit.hp_silver
        };
        let heal = if study.health && band == 3 {
            let retained = if healed <= 5. {
                useful + (0.2759 - useful) * ((healed - 1.) / 4.).max(0.)
            } else {
                0.2759 + (0.2425 - 0.2759) * ((healed - 5.) / 5.).min(1.)
            };
            gross * retained * healed
        } else {
            hp_value * healed
        };
        r.hp_value = hp_value;
        r.shield_effect = if self.shield {
            0.
        } else if study.shield {
            shield_effect(self.speed, replacement_s, f64::from(self.hp) * seconds)
        } else {
            1.
        };
        let fragment = if !(0..4).contains(&scene.fragments) {
            0.
        } else if study.rush {
            r.extra_rush = EXTRA_RUSH[band][scene.fragments as usize];
            let (net, duration) = interpolate(&RUSH, self.speed);
            // Compare equal time intervals, then price paused drain once.
            r.extra_rush * (net + duration / seconds * hp_value)
        } else {
            p.silver * fit.rush_silver / 4.
        };
        Values {
            heal,
            shield: r.shield_effect * p.damage * hp_value,
            fragment,
        }
    }
}
