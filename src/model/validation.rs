//! Re-evaluate an update after key-up with the same causal online
//! estimator as the next attempt. The tape contains no input history.
use super::{Mode, ModelSnapshot, batch::BLOCK};
use crate::{
    control::{Action, Policy, learning::Player},
    vision::{Scene, cache},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Default)]
pub(crate) struct Tape {
    scenes: Vec<u8>,
    focus: Vec<bool>,
}

impl Tape {
    pub fn push(&mut self, scene: &Scene, t: u64, o: u64, focus: bool) {
        if self.focus.len() < BLOCK * super::batch::MAX_BLOCKS {
            cache::encode(&mut self.scenes, t, o, scene);
            self.focus.push(focus);
        }
    }
    pub fn len(&self) -> usize {
        self.focus.len()
    }

    pub(super) fn score(
        &self,
        model: &Arc<ModelSnapshot>,
        cancel: &mut impl FnMut() -> bool,
    ) -> Result<Score> {
        let mut player = Player::new(Policy::predictive(true), Some((model.clone(), Mode::Batch)));
        let mut score = Score::default();
        let mut src = self.scenes.as_slice();
        let mut prior = None;
        let mut hash = blake3::Hasher::new();
        let mut down = None;
        for (i, &focus) in self.focus.iter().enumerate() {
            if i.is_multiple_of(BLOCK) && cancel() {
                anyhow::bail!("batch update interrupted");
            }
            let (t, o, scene) =
                cache::decode(&mut src).ok_or_else(|| anyhow::anyhow!("short guard tape"))?;
            let (d, _) = player.step(&scene, t, o, focus);
            hash.update(&[d.action as u8, d.state as u8, d.evidence.latch as u8]);
            hash.update(d.reason.as_bytes());
            hash.update(&d.deadline.unwrap_or_default().to_bits().to_le_bytes());
            if d.action.press() {
                ensure!(down.replace(o).is_none(), "duplicate guard press");
            } else if d.action == Action::Release {
                ensure!(down.take().is_some(), "orphan guard release");
            }
            ensure!(d.action.down() == down.is_some(), "unbalanced guard");
            if d.action == Action::Hold && d.flight.latched.is_some() {
                ensure!(
                    d.deadline.is_some_and(|by| d.frame.t < by),
                    "late guard hold"
                );
            }
            let Some(m) = d.evidence.learned else {
                prior = None;
                continue;
            };
            let prev = prior.replace((m.speed, m.cross_offset));
            let (Some(event), Some(brier)) = (m.event, m.brier) else {
                continue;
            };
            let block = score.events / BLOCK;
            if score.blocks.len() <= block {
                score.blocks.push(Block::default());
            }
            score.events += 1;
            let metrics = &mut score.blocks[block];
            metrics.timing.add(brier);
            if let (Some((speed, cross)), Some(dx)) = (prev, d.frame.motion.step)
                && event.step > 0
                && dx > 0
                && speed > 0.
            {
                let residual = (f64::from(dx) - speed * f64::from(event.step) / 60.).abs();
                // Score the predicted 95th percentile with quantile loss.
                let error = residual - m.profile.scroll_error;
                metrics.motion.add(if error >= 0. {
                    0.95 * error
                } else {
                    -0.05 * error
                });
                metrics.residuals.push(residual);
                if d.evidence.support.distinct
                    && d.frame.face.is_some()
                    && let (Some((_, feet)), Some(y)) = (d.frame.feet, d.frame.healing_y)
                {
                    let offset = f64::from(feet - y);
                    // Validation always uses the same measured overlaps.
                    // A candidate cannot exclude its own difficult labels.
                    metrics.visibility.add((offset - cross).abs());
                    metrics.offsets.push(offset);
                }
            }
        }
        ensure!(down.is_none() && src.is_empty(), "incomplete guard tape");
        score.digest = hash.finalize().to_hex().to_string();
        Ok(score)
    }
}

#[derive(Default)]
struct Average {
    sum: f64,
    n: usize,
}
impl Average {
    fn add(&mut self, x: f64) {
        self.sum += x;
        self.n += 1;
    }
}
#[derive(Default)]
struct Block {
    timing: Average,
    motion: Average,
    visibility: Average,
    residuals: Vec<f64>,
    offsets: Vec<f64>,
}
#[derive(Default)]
pub(super) struct Score {
    blocks: Vec<Block>,
    pub events: usize,
    pub digest: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeStats {
    pub samples: usize,
    pub delta: f64,
    pub half_width: f64,
}
impl ChangeStats {
    pub fn better(&self) -> bool {
        self.samples >= 4 && self.delta + self.half_width < 0.
    }
    pub fn worse(&self) -> bool {
        self.samples >= 4 && self.delta - self.half_width > 0.
    }
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Comparison {
    pub timing: ChangeStats,
    pub motion: ChangeStats,
    pub visibility: ChangeStats,
    pub protected_frames: usize,
    pub unchanged: bool,
}
impl Comparison {
    pub fn worse(&self) -> bool {
        self.timing.worse() || self.motion.worse() || self.visibility.worse()
    }
    pub fn better(&self) -> bool {
        !self.worse() && (self.timing.better() || self.motion.better() || self.visibility.better())
    }
}

impl Score {
    pub fn suggestions(&self, split: usize, base: &ModelSnapshot) -> [Option<f64>; 2] {
        let prefix = &self.blocks[..split];
        let estimate = |samples: fn(&Block) -> &[f64], q: f64| {
            let votes = prefix.iter().filter(|b| !samples(b).is_empty()).count();
            if votes < 4 {
                return None;
            }
            let mut v: Vec<_> = prefix.iter().flat_map(samples).copied().collect();
            let i = ((v.len() - 1) as f64 * q).round() as usize;
            Some(*v.select_nth_unstable_by(i, f64::total_cmp).1)
        };
        let p = base.physics;
        [
            estimate(|v| &v.residuals, 0.95)
                .filter(|x| (x - p.scroll_error).abs() <= p.scroll_error),
            estimate(|v| &v.offsets, 0.50).filter(|x| (x - p.cross_offset).abs() <= p.cross_spread),
        ]
    }

    pub fn compare(&self, trial: &Self, split: usize, frames: usize) -> Comparison {
        let paired = |metric: fn(&Block) -> &Average| {
            let mut delta = Vec::new();
            for (a, b) in self.blocks.iter().zip(&trial.blocks).skip(split) {
                let (a, b) = (metric(a), metric(b));
                if a.n == b.n && a.n > 0 {
                    delta.push((b.sum - a.sum) / a.n as f64);
                }
            }
            let n = delta.len() as f64;
            let mean = delta.iter().sum::<f64>() / n.max(1.);
            let variance = delta.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.).max(1.);
            ChangeStats {
                samples: delta.len(),
                delta: mean,
                half_width: 1.96 * (variance / n.max(1.)).sqrt(),
            }
        };
        Comparison {
            timing: paired(|b| &b.timing),
            motion: paired(|b| &b.motion),
            visibility: paired(|b| &b.visibility),
            protected_frames: frames,
            unchanged: self.digest == trial.digest && self.events == trial.events,
        }
    }
}
