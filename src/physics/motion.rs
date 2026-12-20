//! Motion in the 960 x 740 analysis image. Positive speed is forward travel.
use std::collections::VecDeque;

use super::ROOT_X;
use crate::vision::{Mark, kind::*};

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Scroll {
    previous: Vec<Mark>,
    last: Option<f64>,
    last_step: Option<i32>,
    history: VecDeque<(f64, f64, i32)>,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Motion {
    pub step: Option<i32>,
    pub speed: Option<f64>,
}

// When Ade obscures a beam, the two inner endpoints follow her silhouette.
// Keep the outer endpoints as scroll landmarks.
fn split_laser_edge(marks: &[Mark], beam: Mark, edge: i32) -> bool {
    if beam.kind != LASER || edge.abs_diff(ROOT_X) > 38 {
        return false;
    }
    marks.iter().any(|other| {
        let across_gap = if edge == beam.left {
            (ROOT_X - 38..=edge).contains(&other.right)
        } else {
            (edge..=ROOT_X + 38).contains(&other.left)
        };
        other.kind == LASER && other.top.abs_diff(beam.top) <= 2 && across_gap
    })
}

fn shift(old: &[Mark], new: &[Mark]) -> Option<i32> {
    let mut fixed = Vec::new();
    let mut long_steps = Vec::new();
    let mut pickups = Vec::new();
    let mut secondary = Vec::new();
    let mut occluded = Vec::new();
    for &b in new {
        let out = match b.kind {
            // A glow fixed to Ade can resemble a beam shorter than one
            // coin spacing. Prefer scrolling pickups over its edges.
            LASER if b.right - b.left < 38 && (b.left..b.right).contains(&ROOT_X) => &mut secondary,
            ANCHOR | FLOOR | LASER => &mut fixed,
            // Obstacle bases give us motion even on the first empty
            // platform. Their edges jitter more than the coin centers.
            OBSTACLE => &mut secondary,
            k if is_pickup(k) => &mut pickups,
            _ => continue,
        };
        for &a in old.iter().filter(|a| a.kind == b.kind) {
            let (x, y) = a.center();
            let (u, v) = b.center();
            if (y - v).abs() > 2 {
                continue;
            }
            let mut candidate = |before: i32, now: i32| {
                // Two or three ticks can travel a full coin spacing. Only
                // unambiguous terrain and lamps can resolve the grid alias.
                let dx = before - now;
                if now <= 217 || before >= 743 {
                    return;
                }
                if matches!(b.kind, FLOOR | ANCHOR) && (35..=55).contains(&dx) {
                    long_steps.push(dx);
                } else if (-1..=34).contains(&dx) {
                    if split_laser_edge(old, a, before) || split_laser_edge(new, b, now) {
                        occluded.push(dx.max(0));
                    } else {
                        out.push(dx.max(0));
                    }
                }
            };
            if matches!(b.kind, FLOOR | LASER) {
                candidate(a.left, b.left);
                candidate(a.right, b.right);
            } else {
                candidate(x, u);
            }
        }
    }
    let mut shifts = fixed;
    if shifts.is_empty() {
        shifts = long_steps;
    }
    if shifts.is_empty() {
        shifts = pickups;
    }
    if shifts.is_empty() {
        shifts = secondary;
    }
    // A repeated scene must still stop even when the split beam
    // supplies the only visible edges.
    if shifts.is_empty() {
        shifts = occluded;
    }
    shifts.sort_unstable();
    shifts.get(shifts.len() / 2).copied()
}

// A four-tick advance can exceed the short matching radius. Confirm
// the shift independently on a unique lamp and an uncropped terrain
// edge, with enough elapsed time for the motion. Coins alone have a
// 38 px alias and cannot establish an exceptional step.
fn skipped_step(old: &[Mark], new: &[Mark], elapsed: f64, speed: f64) -> Option<i32> {
    if !(3. / 60.0..=0.100).contains(&elapsed) || !speed.is_finite() || speed <= 0. {
        return None;
    }
    let anchor = |scene: &[Mark]| {
        let mut lamps = scene.iter().filter(|m| m.kind == ANCHOR && m.quality > 0);
        let a = lamps.next()?.center();
        lamps.next().is_none().then_some(a)
    };
    let (x, y) = anchor(old)?;
    let (u, v) = anchor(new)?;
    let travel = x - u;
    if travel <= 55
        || u <= 217
        || x >= 743
        || y.abs_diff(v) > 2
        || (f64::from(travel) - speed * elapsed).abs() > speed / 60. + 2.
    {
        return None;
    }
    let mut supported = false;
    for a in old.iter().filter(|m| m.kind == FLOOR && m.quality > 0) {
        for b in new
            .iter()
            .filter(|m| m.kind == FLOOR && m.quality > 0 && m.top.abs_diff(a.top) <= 2)
        {
            for (before, now) in [(a.left, b.left), (a.right, b.right)] {
                if before < 743 && now > 217 && (before - now).abs_diff(travel) <= 2 {
                    supported = true;
                }
            }
        }
    }
    supported.then_some(travel)
}

impl Scroll {
    /// Pixel error about the nearest whole tick. An image repeat carries
    /// timing information but is not a new sample of translation error.
    pub(crate) fn residual(&self, speed: f64) -> f64 {
        let tick = speed / 60.;
        let mut sum = 0.;
        let mut n = 0;
        for &(_, _, dx) in self.history.iter().rev().take(24) {
            if dx > 0 && tick > 0. {
                let error = f64::from(dx) - tick * (f64::from(dx) / tick).round().max(1.);
                sum += error.clamp(-4., 4.).powi(2);
                n += 1;
            }
        }
        ((sum + 4.) / f64::from(n + 1)).sqrt().max(0.5)
    }

    /// Causal estimate over the trailing 600 ms. Keep unsmoothed steps
    /// separately so a landing can be checked against later image motion.
    pub fn update(&mut self, marks: &[Mark], time: f64) -> Motion {
        let dt = time - self.last.replace(time).unwrap_or(time);
        if dt <= 0.0 || dt > 0.100 {
            self.previous.clear();
            self.history.clear();
            self.last_step = None;
        }
        // Magnet animation can drag whole groups of coins. Accept large
        // shifts only across a long interval or after a repeated image.
        let large = if dt >= 3. / 60. && self.history.len() >= 10 {
            let distance = self.history.iter().map(|s| s.2).sum::<i32>();
            let elapsed = self.history.iter().map(|s| s.1).sum::<f64>();
            skipped_step(&self.previous, marks, dt, f64::from(distance) / elapsed)
        } else {
            None
        };
        let step = large
            .or_else(|| shift(&self.previous, marks))
            .filter(|&dx| dx <= 20 || self.last_step == Some(0) || dt >= 0.024);
        self.previous.clear();
        self.previous.extend_from_slice(marks);
        self.last_step = step;
        if let Some(dx) = step {
            self.history.push_back((time, dt, dx));
        }
        while self.history.front().is_some_and(|s| time - s.0 > 0.6) {
            self.history.pop_front();
        }
        let speed =
            if self.history.len() >= 10 && self.history.back().is_some_and(|s| time - s.0 <= 0.1) {
                let distance = self.history.iter().map(|s| s.2).sum::<i32>();
                let elapsed = self.history.iter().map(|s| s.1).sum::<f64>();
                Some(f64::from(distance) / elapsed)
            } else {
                None
            };
        Motion { step, speed }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/physics/motion.rs"]
mod tests;
