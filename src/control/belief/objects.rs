//! Small one-to-one association pass on measured boxes. There is no
//! feedback into the detector, the scroll estimator, or the object log.
use crate::tracking::{moves_with_world, world_cost};
use crate::vision::{Mark, Scene, kind::*};

#[derive(Clone, Copy, Default)]
struct Track {
    mark: Mark,
    id: u32,
    measured: f64,
    // Accumulated displacement since the last real box.
    shift: i32,
    variance: f64,
    existence: f64,
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Evidence {
    pub lamp: Option<u32>,
    pub dx: Option<i32>,
    pub alternate: Option<u32>,
    pub matches: usize,
    pub missing: usize,
    pub uncertainty: f64,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Objects {
    tracks: [Track; 128],
    len: usize,
    next: u32,
}

impl Default for Objects {
    fn default() -> Self {
        Self {
            tracks: [Track::default(); 128],
            len: 0,
            next: 1,
        }
    }
}

pub(super) fn missed(r: f64, d: f64) -> f64 {
    let denominator = 1. - r * d;
    if denominator <= f64::EPSILON {
        0.
    } else {
        (r * (1. - d) / denominator).clamp(0., 1.)
    }
}

fn distance(m: Mark, old: Track, shift: i32) -> Option<i32> {
    let (x, y) = m.center();
    let (u, v) = old.mark.center();
    if m.kind != old.mark.kind {
        return None;
    }
    if m.kind == LASER {
        // Only use an outer endpoint. Split beams have inner edges
        // which follow the character instead of the scrolling world.
        return [(m.left, old.mark.left), (m.right, old.mark.right)]
            .into_iter()
            .filter(|&(a, b)| {
                [a, b]
                    .into_iter()
                    .all(|z| (218..743).contains(&z) && z.abs_diff(crate::physics::ROOT_X) > 38)
            })
            .map(|(a, b)| (a - b + shift).abs())
            .min();
    }
    if m.kind == ANCHOR && shift == 0 && y.abs_diff(v) <= 3 && (0..=55).contains(&(u - x)) {
        return Some(u - x);
    }
    world_cost(x - u, y - v, -shift, |n| n)
}

impl Objects {
    pub fn observe(
        &mut self,
        scene: &Scene,
        t: f64,
        step: Option<i32>,
        sigma: f64,
        target: Option<i32>,
    ) -> Evidence {
        let mut evidence = Evidence::default();
        let mut fresh = [Track::default(); 128];
        let mut used = [false; 128];
        let mut count = 0;
        for &m in scene
            .objects()
            .iter()
            .filter(|m| moves_with_world(m.kind) || m.kind == LASER)
        {
            let mut best = None;
            let mut second = None;
            for (j, &old) in self.tracks[..self.len].iter().enumerate() {
                if used[j] || old.mark.kind != m.kind || t - old.measured > 0.080 {
                    continue;
                }
                // A missing scroll measurement can still be resolved by
                // a distinct approaching lamp, not by the repeating coin grid.
                let shift = old.shift + step.unwrap_or(0);
                let Some(cost) = distance(m, old, shift) else {
                    continue;
                };
                let max = if m.kind == ANCHOR {
                    if step.is_some() { 10 } else { 55 }
                } else if is_pickup(m.kind) {
                    14
                } else {
                    10
                };
                if cost > max {
                    continue;
                }
                let key = (cost, j);
                if best.is_none_or(|b| key < b) {
                    second = best;
                    best = Some(key);
                } else if second.is_none_or(|b| key < b) {
                    second = Some(key);
                }
            }
            let is_target = m.kind == ANCHOR && Some(m.center().0) == target;
            let id = if let Some((error, j)) = best {
                used[j] = true;
                let prev = self.tracks[j];
                evidence.matches += 1;
                if is_target {
                    let dx = prev.mark.center().0 - m.center().0;
                    if prev.shift == 0 && (0..=55).contains(&dx) {
                        evidence.dx = Some(dx);
                    }
                    evidence.uncertainty = (prev.variance + sigma * sigma).sqrt();
                    if let Some((cost, k)) = second
                        && cost <= error + 4
                    {
                        evidence.alternate = Some(self.tracks[k].id);
                    }
                }
                prev.id
            } else {
                let id = self.next;
                self.next = self.next.wrapping_add(1);
                id
            };
            if is_target {
                evidence.lamp = Some(id);
            }
            fresh[count] = Track {
                mark: m,
                id,
                measured: t,
                shift: 0,
                variance: if is_pickup(m.kind) { 9. } else { 1. },
                existence: 0.98,
            };
            count += 1;
        }
        for (j, mut old) in self.tracks[..self.len].iter().copied().enumerate() {
            if count == fresh.len() || used[j] || t - old.measured > 0.060 {
                continue;
            }
            let Some(dx) = step else { continue };
            old.shift += dx;
            let near_edge = old.mark.left - old.shift < 230 || old.mark.right - old.shift >= 740;
            let obscured = (old.mark.center().0 - old.shift).abs_diff(crate::physics::ROOT_X) < 48;
            old.existence = missed(
                old.existence,
                if near_edge || obscured { 0.2 } else { 0.95 },
            );
            old.variance += sigma * sigma;
            if old.existence < 0.25 || old.mark.right - old.shift <= 209 {
                continue;
            }
            evidence.missing += 1;
            fresh[count] = old;
            count += 1;
        }
        self.tracks = fresh;
        self.len = count;
        evidence
    }
}
