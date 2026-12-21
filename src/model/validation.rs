//! Re-evaluate an update after key-up with the same causal online
//! estimator as the next attempt. The tape contains no input history.
use super::{Mode, ModelSnapshot, batch::BLOCK};
use crate::{
    control::{Action, Decision, Policy, STALE_US, learning::Player},
    vision::{Scene, cache},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(super) mod guards;

#[derive(Debug, Default)]
pub(crate) struct Tape {
    scenes: Vec<u8>,
    context: Vec<(bool, bool)>,
}

impl Tape {
    pub fn push(&mut self, scene: &Scene, t: u64, o: u64, focus: bool, rush_face: bool) {
        if self.context.len() < BLOCK * super::batch::MAX_BLOCKS {
            cache::encode(&mut self.scenes, t, o, scene);
            self.context.push((focus, rush_face));
        }
    }
    pub fn len(&self) -> usize {
        self.context.len()
    }

    pub(super) fn score(
        &self,
        model: &Arc<ModelSnapshot>,
        cancel: &mut impl FnMut() -> bool,
    ) -> Result<Score> {
        let mut player = Player::new(Policy::predictive(true), Some((model.clone(), Mode::Batch)));
        let mut score = Score::default();
        let mut src = self.scenes.as_slice();
        let mut hash = blake3::Hasher::new();
        let mut down = None;
        for (i, &(focus, rush_face)) in self.context.iter().enumerate() {
            if i.is_multiple_of(BLOCK) && cancel() {
                anyhow::bail!("batch update interrupted");
            }
            let (t, o, scene) =
                cache::decode(&mut src).ok_or_else(|| anyhow::anyhow!("short guard tape"))?;
            let (d, _) = player.step_with_face(&scene, t, o, focus, rush_face);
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
            score.observe(&d);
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
pub(crate) struct Score {
    blocks: Vec<Block>,
    pub events: usize,
    pub digest: String,
    previous: Option<(f64, f64)>,
    labels: blake3::Hasher,
    markers: Option<Markers>,
}

// Measurements from the same healing animation are correlated. Give the
// whole episode one vote even when it crosses a timing block boundary.
#[derive(Default)]
struct Markers {
    last: Option<(f64, i32)>,
    episodes: Vec<Episode>,
}

#[derive(Default)]
struct Episode {
    offsets: Vec<f64>,
    loss: Average,
}

impl Markers {
    fn observe(&mut self, d: &Decision, predicted: f64, labels: &mut blake3::Hasher) {
        let f = d.frame;
        let Some(y) = f.healing_y else { return };
        if let Some((t, prior)) = self.last.replace((f.t, y))
            && (f.t - t) * 1e6 <= STALE_US as f64
        {
            if y == prior {
                return;
            }
        } else {
            self.episodes.push(Episode::default());
        }
        // Distinct crosses alone cannot label their own offset. Overlaps
        // are observable even with no active hook or usable scroll step.
        if f.face.is_some()
            && let Some((_, feet)) = f.feet
        {
            let offset = f64::from(feet - y);
            let episode = self.episodes.last_mut().unwrap();
            episode.offsets.push(offset);
            episode.loss.add((offset - predicted).abs());
            labels
                .update(b"marker")
                .update(&f.t.to_bits().to_le_bytes())
                .update(&(feet - y).to_le_bytes());
        }
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    let i = values.len() / 2;
    *values.select_nth_unstable_by(i, f64::total_cmp).1
}

/// Per-attempt forecasts. None denotes no eligible labels.
#[derive(Default, Serialize)]
pub(crate) struct Loss {
    pub forecasts: usize,
    pub brier: Option<f64>,
    pub steps: usize,
    pub scroll_quantile: Option<f64>,
    pub episodes: usize,
    pub marker_mae: Option<f64>,
}

impl Score {
    pub(crate) fn observe(&mut self, d: &Decision) {
        let Some(m) = d.evidence.learned else {
            self.previous = None;
            return;
        };
        let prev = self.previous.replace((m.speed, m.cross_offset));
        if m.schema >= 3 {
            let prediction = prev.map_or(m.profile.cross_offset, |p| p.1);
            self.markers
                .get_or_insert_default()
                .observe(d, prediction, &mut self.labels);
        }
        let (Some(event), Some(brier)) = (m.event, m.brier) else {
            return;
        };
        let block = self.events / BLOCK;
        if self.blocks.len() <= block {
            self.blocks.push(Block::default());
        }
        self.events += 1;
        let metrics = &mut self.blocks[block];
        metrics.timing.add(brier);
        if m.schema >= 3 {
            self.labels
                .update(b"timing")
                .update(&d.frame.t.to_bits().to_le_bytes())
                .update(&[event.step]);
        }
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
            if m.schema >= 3 {
                self.labels.update(b"scroll").update(&dx.to_le_bytes());
            } else if d.evidence.support.distinct
                && d.frame.face.is_some()
                && let (Some((_, feet)), Some(y)) = (d.frame.feet, d.frame.healing_y)
            {
                // Schema 2 recordings retain their historical scoring.
                let offset = f64::from(feet - y);
                metrics.visibility.add((offset - cross).abs());
                metrics.offsets.push(offset);
            }
        }
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.labels.finalize() == other.labels.finalize()
    }

    pub(crate) fn loss(&self) -> Loss {
        let total = |metric: fn(&Block) -> &Average| {
            let count = self.blocks.iter().map(|v| metric(v).n).sum::<usize>();
            (
                count,
                (count > 0)
                    .then(|| self.blocks.iter().map(|v| metric(v).sum).sum::<f64>() / count as f64),
            )
        };
        let (forecasts, brier) = total(|b| &b.timing);
        let (steps, scroll_quantile) = total(|b| &b.motion);
        let values = self
            .markers
            .iter()
            .flat_map(|v| &v.episodes)
            .filter(|e| e.loss.n > 0)
            .map(|e| e.loss.sum / e.loss.n as f64)
            .collect::<Vec<_>>();
        let episodes = values.len();
        let marker_mae = (episodes > 0).then(|| values.iter().sum::<f64>() / episodes as f64);
        Loss {
            forecasts,
            brier,
            steps,
            scroll_quantile,
            episodes,
            marker_mae,
        }
    }

    pub(super) fn marker_medians(&self) -> impl Iterator<Item = f64> + '_ {
        self.markers
            .iter()
            .flat_map(|v| &v.episodes)
            .filter(|e| !e.offsets.is_empty())
            .map(|e| median(e.offsets.clone()))
    }
}

pub(super) fn marker_proposal(previous: &[f64], base: &ModelSnapshot) -> Option<f64> {
    if previous.len() < 4 {
        return None;
    }
    let delta = median(previous.to_vec());
    ((delta - base.physics.cross_offset).abs() <= base.physics.cross_spread).then_some(delta)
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
        let paired = |delta: Vec<f64>| {
            let n = delta.len() as f64;
            let mean = delta.iter().sum::<f64>() / n.max(1.);
            let variance = delta.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.).max(1.);
            ChangeStats {
                samples: delta.len(),
                delta: mean,
                half_width: 1.96 * (variance / n.max(1.)).sqrt(),
            }
        };
        let difference = |a: &Average, b: &Average| {
            (a.n == b.n && a.n > 0).then(|| (b.sum - a.sum) / a.n as f64)
        };
        let blocks = |metric: fn(&Block) -> &Average| {
            paired(
                self.blocks
                    .iter()
                    .zip(&trial.blocks)
                    .skip(split)
                    .filter_map(|(a, b)| difference(metric(a), metric(b)))
                    .collect(),
            )
        };
        let visibility = match (&self.markers, &trial.markers) {
            // The visibility candidate can only use earlier attempts, so
            // every observed episode of this attempt is held out.
            (Some(a), Some(b)) => paired(
                a.episodes
                    .iter()
                    .zip(&b.episodes)
                    .filter_map(|(a, b)| difference(&a.loss, &b.loss))
                    .collect(),
            ),
            _ => blocks(|b| &b.visibility),
        };
        Comparison {
            timing: blocks(|b| &b.timing),
            motion: blocks(|b| &b.motion),
            visibility,
            protected_frames: frames,
            unchanged: self.digest == trial.digest
                && self.events == trial.events
                && self.matches(trial),
        }
    }
}
