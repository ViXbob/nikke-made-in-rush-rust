//! Response latency and conditional contact. Only pre-press observations
//! are available here. Historical dispatch and attachment belong to fitting.
use super::{Intercept, shot::ShotKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub capture_offset_us: i64,
    pub interval_us: u64,
    pub capture_interval_us: u64,
    pub progress: Option<u8>,
    pub previous_progress: Option<u8>,
}

impl Timing {
    pub(crate) fn valid(self) -> bool {
        self.interval_us > 0
            && self.capture_interval_us > 0
            && [self.progress, self.previous_progress]
                .into_iter()
                .flatten()
                .all(|v| v <= 3)
    }

    pub(crate) fn features(
        self,
        manual: bool,
        kind: ShotKind,
        rush: bool,
        speed: f64,
    ) -> [f64; 11] {
        // A repeat and a skipped tick shift the presentation phase in
        // opposite directions. Center intervals on a single 60 Hz step.
        let interval = |us| (us as f64 * 60e-6 - 1.).clamp(-1., 2.);
        [
            1.,
            f64::from(manual),
            f64::from(matches!(kind, ShotKind::Transfer)),
            f64::from(rush),
            ((speed - 800.) / 200.).clamp(-2., 2.),
            f64::from(self.progress == Some(0)),
            f64::from(matches!(self.progress, Some(2..))),
            f64::from(self.previous_progress == Some(0)),
            f64::from(matches!(self.previous_progress, Some(2..))),
            (self.capture_offset_us as f64 * 60e-6).clamp(-1., 1.),
            interval(self.interval_us) - interval(self.capture_interval_us),
        ]
    }
}

/// Pinned separately so either change can be replayed against schema 11.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) enum GapPolicy {
    Paired,
    Forward,
    Both,
}

/// Cumulative ablations for reproducible schema 16 replay.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GrapplePolicy {
    Vertical,
    Descent,
    Projectile,
    Ranked,
    #[default]
    Full,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fit {
    pub first: [f64; 11],
    /// Automatic then manual, first grapple then transfer in each.
    pub counts: [[u32; 3]; 4],
    /// Future automatic transfers after one or several observed steps.
    pub advances: [[u32; 3]; 2],
    pub contact: Contact,
    pub outcomes: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<GapPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grapple: Option<GrapplePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_study: Option<super::transfer::Study>,
}

pub(crate) fn logistic<const N: usize>(x: [f64; N], coefficients: [f64; N]) -> f64 {
    let z: f64 = x.iter().zip(coefficients).map(|(a, b)| a * b).sum();
    1. / (1. + (-z).exp())
}

pub(crate) fn group(manual: bool, kind: ShotKind) -> usize {
    2 * usize::from(manual) + usize::from(matches!(kind, ShotKind::Transfer))
}

fn distribution(counts: [u32; 3]) -> [f64; 3] {
    let total = counts.map(f64::from).iter().sum::<f64>() + 1.5;
    counts.map(|c| (f64::from(c) + 0.5) / total)
}

impl Fit {
    pub fn valid(&self) -> bool {
        self.counts
            .iter()
            .chain(&self.advances)
            .all(|row| row[0] > 0 && row[1] > 0)
            && self.outcomes.iter().all(|&n| n > 0)
            && self
                .first
                .iter()
                .chain(&self.contact.coefficients)
                .all(|c| c.abs() <= 100.)
            && self.contact.coefficients[1] < 0.
            && self.contact.coefficients[6..].iter().all(|&v| v <= 0.)
    }

    pub fn delay(
        &self,
        manual: bool,
        kind: ShotKind,
        rush: bool,
        speed: Option<f64>,
        timing: Option<Timing>,
    ) -> [f64; 3] {
        let row = distribution(self.counts[group(manual, kind)]);
        let Some((t, v)) = timing
            .zip(speed)
            .filter(|(t, v)| t.valid() && t.progress.is_some() && *v > 0.)
        else {
            return row;
        };
        let one = logistic(t.features(manual, kind, rush, v), self.first);
        // Third responses are scarce. Estimate their fraction among
        // delayed shots from the pooled mode and action counts.
        let three = (1. - one) * row[2] / (row[1] + row[2]);
        [one, (1. - one) - three, three]
    }

    pub fn grapple(&self, speed: f64, timing: Option<Timing>) -> Grapple {
        let delay = |t| self.delay(false, ShotKind::Grapple, false, Some(speed), t);
        Grapple {
            policy: self.grapple.unwrap_or_default(),
            now: delay(timing),
            future: std::array::from_fn(|i| {
                // The next observation reveals its advance class. Its
                // capture jitter is still unobserved, so center it on zero.
                delay(timing.map(|t| Timing {
                    progress: Some(i as u8 + 1),
                    previous_progress: t.progress,
                    interval_us: 16667,
                    capture_interval_us: 16667,
                    capture_offset_us: 0,
                }))
            }),
            support: self.counts[0].iter().map(|&v| f64::from(v)).sum(),
            contact: self.contact,
        }
    }

    pub fn study(&self, schema: u32) -> super::transfer::Study {
        if schema >= 17 {
            let mut study = self.transfer_study.unwrap_or(super::transfer::Study::ALL);
            if schema >= 18 {
                study.rescue.get_or_insert(super::transfer::Rescue::ALL);
            }
            study
        } else {
            super::transfer::Study::default()
        }
    }

    pub fn transfer(&self, speed: f64, timing: Option<Timing>, schema: u32) -> Transfer {
        Transfer {
            study: self.study(schema),
            gap: self.gap,
            support: self.advances.map(|row| row.map(f64::from).iter().sum()),
            now: self.delay(false, ShotKind::Transfer, false, Some(speed), timing),
            future: self.advances.map(distribution),
            contact: self.contact,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Grapple {
    pub policy: GrapplePolicy,
    pub now: [f64; 3],
    pub future: [[f64; 3]; 2],
    pub support: f64,
    pub contact: Contact,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Transfer {
    pub study: super::transfer::Study,
    pub gap: Option<GapPolicy>,
    pub support: [f64; 2],
    pub now: [f64; 3],
    pub future: [[f64; 3]; 2],
    pub contact: Contact,
}

impl Transfer {
    pub fn paired(self) -> bool {
        matches!(self.gap, Some(GapPolicy::Paired | GapPolicy::Both))
    }

    pub fn forward(self) -> bool {
        matches!(self.gap, Some(GapPolicy::Forward | GapPolicy::Both))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Contact {
    pub coefficients: [f64; 8],
}

impl Contact {
    pub(crate) fn features(path: Intercept, kind: ShotKind) -> Option<[f64; 8]> {
        let [high, low] = path.excess?;
        Some([
            1.,
            high.max(low) / 10.,
            f64::from(high > low),
            f64::from(matches!(kind, ShotKind::Transfer)),
            path.height_error,
            // A close grapple can settle before two outward samples
            // are visible. Keep the correction local to that interval.
            if matches!(kind, ShotKind::Grapple) {
                (2. - path.steps_to_lamp).clamp(0., 2.)
            } else {
                0.
            },
            path.center_error[1],
            // Long flights provide less horizontal margin on a high pass.
            path.center_error[0] * (path.steps_to_lamp - 4.).max(0.),
        ])
    }

    pub fn probability(self, path: Intercept, kind: ShotKind) -> f64 {
        let prior = Self::features(path, kind).map_or(0., |x| logistic(x, self.coefficients));
        path.edge.map_or(prior, |k| k.adjust(prior))
    }
}
