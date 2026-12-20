//! Associate CUDA observations across short occlusions. Only current
//! measurements go to the annotation log and preview.
use crate::physics::{REFERENCE, Scroll};
use crate::vision::{Mark, Scene, Size, kind::*};

#[derive(Clone, Debug)]
pub struct Track {
    pub id: u32,
    pub mark: Mark,
    pub velocity: Option<(i32, i32)>,
}

#[derive(Default)]
pub struct Tracker {
    last: Option<u64>,
    size: Option<Size>,
    motion: Scroll,
    next_id: u32,
    pub tracks: Vec<Track>,
    pub scroll: Option<i32>,
    hidden: Vec<Missing>,
}

struct Missing {
    track: Track,
    seen: u64,
    misses: u8,
    // Measured cumulative displacement since this object was last seen.
    displacement: Option<i32>,
}

pub(crate) fn moves_with_world(kind: i32) -> bool {
    matches!(kind, ANCHOR | OBSTACLE) || is_pickup(kind)
}

// Shared geometry for annotation and control. Velocities here are signed
// image displacement, so a landmark moving left has a negative drift.
pub(crate) fn world_cost(dx: i32, dy: i32, drift: i32, scale: impl Fn(i32) -> i32) -> Option<i32> {
    let error = (dx - drift).abs();
    (dy.abs() <= scale(6) && dx <= scale(3) && error <= scale(30)).then_some(error + 2 * dy.abs())
}

impl Tracker {
    pub fn update(&mut self, scene: &Scene, size: Size, us: u64) {
        if scene.fragments < 0 || scene.total_score >= 0 || scene.overflow != 0 {
            self.last = None;
        }
        self.observe(scene.objects(), size, us);
    }

    fn observe(&mut self, marks: &[Mark], size: Size, us: u64) {
        let dt = us.saturating_sub(self.last.replace(us).unwrap_or(us));
        if self.size.replace(size) != Some(size) || dt == 0 || dt > 100_000 {
            self.tracks.clear();
            self.hidden.clear();
            self.scroll = None;
            self.motion = Scroll::default();
        }
        self.hidden
            .retain(|m| m.misses <= 2 && us - m.seen <= 60_000);
        let scale = |n: i32| (n * size.height as i32 / 740).max(1);
        let rate = |delta: i32| (i64::from(delta) * 1_000_000 / dt.max(1) as i64) as i32;
        let old = std::mem::take(&mut self.tracks);
        let mut available = [true; 128];
        let mut speeds = Vec::new();
        // A compressed callback interval followed by a duplicate used to
        // extrapolate an entire extra coin spacing. Measure translation
        // before association so the matched grid cannot reinforce its own
        // error. This estimator uses the capture clock and owns no inputs.
        let motion = (size == REFERENCE).then(|| self.motion.update(marks, us as f64 * 1e-6));
        let measured = motion.and_then(|m| m.step).map(|step| -step);
        for m in &mut self.hidden {
            m.displacement = m.displacement.zip(measured).map(|(dx, step)| dx + step);
        }
        let drift = match motion {
            Some(m) => m.step.map_or_else(
                || -(m.speed.unwrap_or_default() * dt as f64 * 1e-6).round() as i32,
                |step| -step,
            ),
            // The calibrated estimator expects reference coordinates.
            None => self
                .scroll
                .map_or(0, |v| (i64::from(v) * dt as i64 / 1_000_000) as i32),
        };
        for &mark in marks {
            let (x, y) = mark.center();
            let world = moves_with_world(mark.kind);
            let mut best = None;
            for (i, t) in old.iter().enumerate() {
                if !available[i] || t.mark.kind != mark.kind {
                    continue;
                }
                let (x0, y0) = t.mark.center();
                let (dx, dy) = (x - x0, y - y0);
                let cost = if world {
                    // An array of identical coins can be only 38 px apart.
                    // Limit association to the measured horizontal motion.
                    let Some(cost) = world_cost(dx, dy, drift, scale) else {
                        continue;
                    };
                    cost
                } else {
                    if dx.abs() > scale(85) || dy.abs() > scale(96) {
                        continue;
                    }
                    dx.abs() + dy.abs()
                };
                if best.is_none_or(|(value, _, _, _)| cost < value) {
                    best = Some((cost, i, dx, dy));
                }
            }
            let (id, velocity) = if let Some((_, i, dx, dy)) = best {
                available[i] = false;
                let vx = rate(dx);
                if world && motion.is_none() {
                    speeds.push(vx);
                }
                (old[i].id, Some((vx, rate(dy))))
            } else if let Some((id, v)) = self.recover(mark, us, size) {
                (id, Some(v))
            } else {
                self.next_id += 1;
                (self.next_id, None)
            };
            self.tracks.push(Track { id, mark, velocity });
        }
        for m in &mut self.hidden {
            m.misses += 1;
        }
        for (track, unmatched) in old.into_iter().zip(available) {
            let kind = track.mark.kind;
            if unmatched
                && track.velocity.is_some()
                && (moves_with_world(kind)
                    || matches!(kind, PLAYER | FEET | HEALING | BUBBLE | LASER))
            {
                self.hidden.push(Missing {
                    track,
                    seen: us - dt,
                    misses: 1,
                    displacement: measured,
                });
            }
        }
        self.scroll = if motion.is_some() {
            // Keep the signed image velocity. Unknown translation is
            // distinct from a confirmed repeated image (zero px/s).
            measured.map(rate)
        } else if speeds.is_empty() {
            None
        } else {
            speeds.sort_unstable();
            Some(speeds[speeds.len() / 2])
        };
    }

    // Prefer adjacent observations. If those fail, accept a reappearance
    // only near the predicted location. Keep the gate narrower than half
    // the coin spacing and consume each match once.
    fn recover(&mut self, mark: Mark, us: u64, size: Size) -> Option<(u32, (i32, i32))> {
        let (x, y) = mark.center();
        let scale = |n: i32| (n * size.height as i32 / 740).max(1);
        let (_, i, vx, vy) = self
            .hidden
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                if m.track.mark.kind != mark.kind {
                    return None;
                }
                let (px, py) = m.track.mark.center();
                let (dx, dy) = (x - px, y - py);
                let dt = (us - m.seen) as i64;
                let project = |speed| (i64::from(speed) * dt / 1_000_000) as i32;
                let rate = |d| (i64::from(d) * 1_000_000 / dt) as i32;
                let (vx, vy) = m.track.velocity?;
                let cost = if moves_with_world(mark.kind) || mark.kind == LASER {
                    let expected = m
                        .displacement
                        .unwrap_or_else(|| project(self.scroll.unwrap_or(vx)));
                    let error = (dx - expected).abs();
                    if dx > scale(3) || error > scale(14) || dy.abs() > scale(6) {
                        return None;
                    }
                    error + dy.abs()
                } else {
                    let error = (dy - project(vy)).abs();
                    if dx.abs() > scale(48) || error > scale(50) {
                        return None;
                    }
                    dx.abs() + error
                };
                Some((cost, i, rate(dx), rate(dy)))
            })
            .min()?;
        Some((self.hidden.swap_remove(i).track.id, (vx, vy)))
    }
}

#[cfg(test)]
#[path = "../tests/unit/tracking.rs"]
mod tests;
