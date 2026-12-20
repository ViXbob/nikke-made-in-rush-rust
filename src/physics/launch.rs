//! Non-Rush transfer trajectory. The origin is the pose at the press.
//! Response lag is a feature, so descent before visibility is counted once.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

const N: usize = 11;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pose {
    pub face: f64,
    pub feet: f64,
    pub descent: f64,
    pub lag: usize,
}

impl Pose {
    fn features(self) -> [f64; N] {
        // Center and scale the polynomial near the middle of the playfield.
        let z = (self.face - 370.) / 50.;
        let speed = (self.descent - 15.) / 10.;
        let pose = (self.feet - self.face - 35.) / 20.;
        let late = f64::from(self.lag > 1);
        [
            1.,
            z,
            z * z,
            speed,
            pose,
            late,
            late * z,
            pose * z,
            pose * pose,
            speed * z,
            z * z * z,
        ]
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fit {
    pub through: u32,
    pub attempts: u32,
    pub face: [f64; 2],
    pub height: [f64; 2],
    pub descent: [f64; 2],
    pub rise: [f64; 2],
    pub offset_coeff: [f64; N],
    pub rise_coeff: [f64; N],
    /// Face-height tertiles and held-out trajectory error by tertile.
    pub cuts: [f64; 2],
    pub error: [f64; 3],
    pub samples: u32,
}

impl Fit {
    pub fn valid(self) -> bool {
        let span = |[a, b]: [f64; 2], max| a > 0. && a < b && b <= max;
        self.through > 0
            && self.attempts > 1
            && self.samples >= N as u32
            && span(self.face, 740.)
            && span(self.height, 740.)
            && span(self.descent, 100.)
            && span(self.rise, 100.)
            && self.face[0] <= self.cuts[0]
            && self.cuts[0] < self.cuts[1]
            && self.cuts[1] <= self.face[1]
            && self.error.iter().all(|e| (0.0..=100.).contains(e))
            && self
                .offset_coeff
                .iter()
                .chain(&self.rise_coeff)
                .all(|c| c.abs() <= 740.)
    }

    pub fn phase(self, y: f64) -> usize {
        self.cuts.partition_point(|&cut| cut < y)
    }

    pub fn predict(&self, mut p: Pose) -> (f64, f64) {
        p.descent = p.descent.clamp(self.descent[0], self.descent[1]);
        let x = p.features();
        let dot = |b: [f64; N]| x.iter().zip(b).map(|(u, v)| u * v).sum::<f64>();
        (
            p.face + dot(self.offset_coeff),
            dot(self.rise_coeff).clamp(self.rise[0], self.rise[1]),
        )
    }
}

/// Two simultaneous least-squares fits. Give each identified launch
/// one vote regardless of the number of visible or repeated positions.
pub(crate) fn coefficients(
    samples: impl Iterator<Item = (Pose, f64, f64)>,
) -> Result<[[f64; N]; 2]> {
    let mut a = [[0.; N + 2]; N];
    for (pose, y, rise) in samples {
        let x = pose.features();
        for (row, &u) in a.iter_mut().zip(&x) {
            for (v, &w) in row.iter_mut().zip(&x) {
                *v += u * w;
            }
            row[N] += u * (y - pose.face);
            row[N + 1] += u * rise;
        }
    }
    for i in 0..N {
        let pivot = (i..N)
            .max_by(|&j, &k| a[j][i].abs().total_cmp(&a[k][i].abs()))
            .unwrap();
        a.swap(i, pivot);
        let scale = a[i][i];
        ensure!(
            scale.abs() > 1e-9,
            "insufficient independent transfer trajectories"
        );
        for v in &mut a[i] {
            *v /= scale;
        }
        let base = a[i];
        for (j, row) in a.iter_mut().enumerate() {
            if j == i {
                continue;
            }
            let factor = row[i];
            for (v, b) in row.iter_mut().zip(base) {
                *v -= factor * b;
            }
        }
    }
    Ok([a.map(|r| r[N]), a.map(|r| r[N + 1])])
}

#[cfg(test)]
#[path = "../../tests/unit/physics/launch.rs"]
mod tests;
