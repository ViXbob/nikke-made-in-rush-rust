//! Offline transfer response labels in world ticks. A later first
//! sighting can be an older projectile, even on a short callback.
use super::{Attempt, Decision, ROOT_X, recovery};
use crate::control::{STALE_US, fresh};
use anyhow::{Result, ensure};
use serde::Serialize;

pub(super) const METHOD: &str = "transfer-lag-jeffreys-v2";

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Point {
    pub lamp: i32,
    pub x: i32,
    pub y: i32,
}

pub(super) struct Pair {
    pub target: i32,
    pub speed: f64,
    pub a: Point,
    pub b: Point,
}

// Use two simultaneous hook/lamp observations to exclude a settling
// mark. Both can be later than slot zero. A repeated observation supplies
// no motion. The sample interval ends before key-up, even for a miss.
pub(super) fn pair(
    run: &Attempt,
    ds: &[Decision],
    press: usize,
    end: usize,
    first: usize,
) -> Option<Pair> {
    let origin = &run.inputs[press];
    let target = recovery::lamp(&origin.scene)?;
    let speed = ds[press].frame.motion.speed?;
    let mut previous: Option<Point> = None;
    for (j, d) in ds.iter().enumerate().take(end).skip(press + 1) {
        let sample = &run.inputs[j];
        if !sample.focus
            || !run.armed[j]
            || d.rush
            || !d.frame.active
            || sample.scene.overflow != 0
            || !fresh(sample.capture, sample.observed)
            || sample.observed <= run.inputs[j - 1].observed
            || sample.capture <= run.inputs[j - 1].capture
            || sample.observed - origin.observed > STALE_US
            || sample.capture - origin.capture > STALE_US
        {
            return None;
        }
        if j < first {
            continue;
        }
        let Some((x, y)) = recovery::hook(&sample.scene) else {
            continue;
        };
        let Some(lamp) = recovery::lamp(&sample.scene) else {
            continue;
        };
        let b = Point { lamp, x, y };
        if let Some(a) = previous {
            if a == b {
                continue;
            }
            return (b.x > a.x && b.y < a.y && b.lamp < a.lamp).then_some(Pair {
                target,
                speed,
                a,
                b,
            });
        }
        previous = Some(b);
    }
    None
}

pub(super) struct Geometry {
    pub launch_dx: f64,
    pub hook_dx: f64,
    pub hook_error: f64,
    pub scroll_error: f64,
}

impl Geometry {
    // Require two distinct measurements of the same lag. Reject
    // half-step ambiguities and out-of-range responses instead of
    // assigning their weight to the nearest supported bucket.
    pub(super) fn estimate(&self, pair: &Pair) -> Option<(usize, bool)> {
        let step = pair.speed / 60.;
        let estimate = |p: Point| {
            let world = f64::from(pair.target - p.lamp);
            let travel = f64::from(p.x - ROOT_X) - self.launch_dx;
            let ticks = (world / step).round();
            let slot = (travel / self.hook_dx).round();
            let dx = (travel - slot * self.hook_dx).abs();
            let error = (world - ticks * step).abs();
            let lag = ticks - slot;
            ((1.0..=3.).contains(&lag)
                && slot >= 0.
                && dx < self.hook_dx / 2.
                && dx <= self.hook_error * slot.max(1.).sqrt()
                && error < step / 2.
                && error <= self.scroll_error * ticks.sqrt())
            .then_some((lag as usize, slot))
        };
        let (a, first) = estimate(pair.a)?;
        let (b, second) = estimate(pair.b)?;
        (a == b && second > first).then_some((a, first > 0.))
    }
}

#[derive(Default)]
pub(super) struct Samples {
    attempts: usize,
    pairs: Vec<(Pair, bool)>,
}

impl Samples {
    pub fn observe(
        &mut self,
        run: &Attempt,
        ds: &[Decision],
        press: usize,
        end: usize,
        stages: recovery::Stages,
    ) {
        self.attempts += 1;
        if let Some(first) = stages.outbound
            && let Some(pair) = pair(run, ds, press, stages.settling.unwrap_or(end), first)
        {
            self.pairs.push((pair, stages.confirmation.is_some()));
        }
    }

    pub fn report(&self, geometry: &Geometry) -> Report {
        let mut result = Report {
            missing_pair: self.attempts - self.pairs.len(),
            ..Default::default()
        };
        for (pair, confirmed) in &self.pairs {
            if let Some((lag, skipped)) = geometry.estimate(pair) {
                result.counts[lag - 1] += 1;
                result.skipped_origin += usize::from(skipped);
                result.unconfirmed += usize::from(!confirmed);
            } else {
                result.unresolved += 1;
            }
        }
        result
    }
}

#[derive(Default, Serialize)]
pub(super) struct Report {
    counts: [u32; 3],
    skipped_origin: usize,
    unconfirmed: usize,
    unresolved: usize,
    missing_pair: usize,
}

impl Report {
    pub fn fit(&self) -> Result<[f64; 3]> {
        let total = self.counts.iter().sum::<u32>();
        ensure!(total > 0, "no measured transfer response");
        // Jeffreys half-count per supported lag, as for cadence. A
        // missing rare response must retain mass on both alternatives.
        let denom = f64::from(total) + 0.5 * self.counts.len() as f64;
        Ok(self.counts.map(|v| (f64::from(v) + 0.5) / denom))
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/calibration/transfer.rs"]
mod tests;
