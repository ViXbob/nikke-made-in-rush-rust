//! Quantities fitted from reviewed motion pairs and hazard images.
//! The two motion classes describe visible contact, not the chance
//! that an unobserved future shot will succeed.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// A prior for a dispatched shot under the recorded firing policy.
/// It never supplies contact evidence or authorizes another attempt.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Attachment {
    pub mean: f64,
    pub lower: f64,
    pub upper: f64,
    pub reviewed: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Motion {
    pub swing: Option<crate::physics::fast::SwingFit>,
    pub catches: [Option<Attachment>; 2],
}

impl Motion {
    pub fn attachment(self, transfer: bool) -> Option<Attachment> {
        self.catches[usize::from(transfer)]
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(swing) = self.swing {
            swing.validate()?;
        }
        for a in self.catches.iter().flatten() {
            ensure!(
                a.reviewed > 1
                    && (0.0..=a.mean).contains(&a.lower)
                    && (a.mean..=1.).contains(&a.upper),
                "invalid attachment prior"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Measured {
    pub outward_error: [f64; 2],
    pub relative_error: f64,
    pub contacts: [[u32; 2]; 2],
    // Per class (laser, obstacle), true positive, missed, false positive, true negative.
    pub hazards: [[u32; 4]; 2],
    pub hazard_lead: [f64; 2],
    pub hp_silver: f64,
    pub magnet_silver: f64,
    pub rush_silver: f64,
    pub pickup_y: [f64; 2],
}

impl Measured {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.outward_error.iter().all(|x| (0.0..=120.).contains(x))
                && (0.0..=120.).contains(&self.relative_error)
                && self.contacts.iter().all(|r| r.iter().any(|n| *n > 0))
                && self.hazards.iter().all(|r| r[0] > 0 && r[3] > 0)
                && self.hazard_lead.iter().all(|v| (0.0..=150.).contains(v))
                && [self.hp_silver, self.magnet_silver, self.rush_silver]
                    .into_iter()
                    .all(|v| (0.0..=1e5).contains(&v))
                && self.pickup_y.iter().all(|v| (-240.0..=240.).contains(v))
                && self.pickup_y[0] < self.pickup_y[1],
            "invalid measured motion, hazard or reward calibration"
        );
        ensure!(
            self.contact(0.) > self.contact(f64::INFINITY),
            "unseparated attachment evidence"
        );
        Ok(())
    }

    pub fn contact(&self, relative_error: f64) -> f64 {
        let [fly, settled] = self.contacts[usize::from(relative_error <= self.relative_error)];
        (f64::from(settled) + 0.5) / (f64::from(settled) + f64::from(fly) + 1.)
    }

    pub fn reliability(&self, obstacle: bool) -> f64 {
        let [hit, miss, false_positive, _] = self.hazards[usize::from(obstacle)];
        (f64::from(hit) + 0.5) / (f64::from(hit) + f64::from(miss) + f64::from(false_positive) + 1.)
    }
}

pub(crate) fn relative_motion(a: (i32, i32, i32), b: (i32, i32, i32)) -> f64 {
    // Translation along with the lamp and constant vertical position
    // both distinguish a settled hook from a rising crossing.
    f64::from((b.0 - b.2) - (a.0 - a.2)).hypot(f64::from(b.1 - a.1))
}
