//! Motion in the 960 x 740 analysis image. Positive speed is forward travel.
use std::collections::VecDeque;

use crate::vision::{Mark, kind::*};

#[derive(Default)]
pub(super) struct Scroll {
    previous: Vec<Mark>,
    last: Option<f64>,
    last_step: Option<i32>,
    history: VecDeque<(f64, f64, i32)>,
}

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Motion {
    pub step: Option<i32>,
    pub speed: Option<f64>,
}

fn shift(old: &[Mark], new: &[Mark]) -> Option<i32> {
    let mut fixed = Vec::new();
    let mut pickups = Vec::new();
    for &b in new {
        let out = match b.kind {
            ANCHOR | FLOOR | LASER => &mut fixed,
            GOLD | SILVER | MAGNET | FRAGMENT | SHIELD => &mut pickups,
            _ => continue,
        };
        for &a in old.iter().filter(|a| a.kind == b.kind) {
            let (x, y) = a.center();
            let (u, v) = b.center();
            if (y - v).abs() > 2 {
                continue;
            }
            let mut candidate = |before: i32, now: i32| {
                // Clip off the stationary viewport boundaries. Even two game
                // ticks of travel are shorter than one coin-grid spacing.
                let dx = before - now;
                if now > 217 && before < 743 && (-1..=34).contains(&dx) {
                    out.push(dx.max(0));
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
    let mut shifts = if fixed.is_empty() { pickups } else { fixed };
    shifts.sort_unstable();
    shifts.get(shifts.len() / 2).copied()
}

impl Scroll {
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
        let step = shift(&self.previous, marks)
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
mod tests {
    use super::*;

    fn mark(kind: i32, x: i32) -> Mark {
        Mark {
            kind,
            left: x,
            right: x + 10,
            ..Default::default()
        }
    }

    #[test]
    fn refuses_magnet_motion_when_an_anchor_is_visible() {
        let old = [mark(ANCHOR, 511), mark(GOLD, 460), mark(GOLD, 498)];
        let new = [mark(ANCHOR, 500), mark(GOLD, 433), mark(GOLD, 471)];
        assert_eq!(shift(&old, &new), Some(11));
        assert_eq!(shift(&[mark(FLOOR, 209)], &[mark(FLOOR, 209)]), Some(0));
    }

    #[test]
    fn speed_uses_elapsed_time_and_expires() {
        let mut scroll = Scroll::default();
        for i in 0..=10 {
            let m = scroll.update(&[mark(ANCHOR, 650 - 10 * i)], 0.02 * f64::from(i));
            if i == 10 {
                assert!((m.speed.unwrap() - 500.).abs() < 0.01);
            } else {
                assert!(m.speed.is_none());
            }
        }
        let m = scroll.update(&[mark(ANCHOR, 540)], 0.4);
        assert!(m.speed.is_none() && m.step.is_none());
    }
}
