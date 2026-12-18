//! Match only current CUDA observations. A missing detection must never
//! turn into an asserted landing surface or a collectible in a later frame.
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
    next_id: u32,
    pub tracks: Vec<Track>,
    pub scroll: Option<i32>,
}

fn moves_with_world(kind: i32) -> bool {
    matches!(kind, ANCHOR | GOLD | SILVER | FRAGMENT | SHIELD | MAGNET)
}

impl Tracker {
    pub fn update(&mut self, scene: &Scene, size: Size, us: u64) {
        self.observe(scene.objects(), size, us);
    }

    fn observe(&mut self, marks: &[Mark], size: Size, us: u64) {
        let dt = us.saturating_sub(self.last.replace(us).unwrap_or(us));
        if dt == 0 || dt > 100_000 {
            self.tracks.clear();
            self.scroll = None;
        }
        let scale = |n: i32| (n * size.height as i32 / 740).max(1);
        let rate = |delta: i32| (i64::from(delta) * 1_000_000 / dt.max(1) as i64) as i32;
        let old = std::mem::take(&mut self.tracks);
        let mut available = [true; 128];
        let mut speeds = Vec::new();
        let drift = self
            .scroll
            .map_or(0, |v| (v as i64 * dt as i64 / 1_000_000) as i32);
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
                    if dy.abs() > scale(6) || dx > scale(3) || (dx - drift).abs() > scale(30) {
                        continue;
                    }
                    (dx - drift).abs() + dy.abs() * 2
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
                if world {
                    speeds.push(vx);
                }
                (old[i].id, Some((vx, rate(dy))))
            } else {
                self.next_id += 1;
                (self.next_id, None)
            };
            self.tracks.push(Track { id, mark, velocity });
        }
        self.scroll = if speeds.is_empty() {
            None
        } else {
            speeds.sort_unstable();
            Some(speeds[speeds.len() / 2])
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn associates_coins_once_and_resets_after_a_gap() {
        let size = Size {
            width: 960,
            height: 740,
        };
        let coin = |x| Mark {
            kind: GOLD,
            left: x,
            right: x + 35,
            ..Default::default()
        };
        let mut tracker = Tracker::default();
        tracker.observe(&[coin(350), coin(388)], size, 1000);
        tracker.observe(&[coin(339), coin(377), coin(415)], size, 21000);
        assert_eq!(
            tracker.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(tracker.scroll, Some(-550));
        tracker.observe(&[coin(330)], size, 150000);
        assert_eq!(tracker.tracks[0].id, 4);
        assert_eq!(tracker.scroll, None);
        tracker.observe(&[], size, 166667);
        assert!(tracker.tracks.is_empty());
    }
}
