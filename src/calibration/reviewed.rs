//! Human-reviewed pairs of observations, independent of controller
//! decisions. Each transfer contributes one outward and one settled
//! example. Hold out entire sessions before estimating the separator.
use super::{corpus::Attempt, fit::quantile};
use crate::{
    model::measured::{Measured, relative_motion},
    physics::ROOT_X,
    vision::{Scene, kind::*},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

pub const CONTACTS: &str = include_str!("contact_labels.csv");
pub const HAZARDS: &str = include_str!("hazard_labels.csv");

#[derive(Default, Serialize)]
pub struct Review {
    pub pairs: Vec<(u32, u32, usize, bool, f64)>,
    pub detections: [[u32; 4]; 2],
    pub lead: [Vec<f64>; 2],
}

fn hook(s: &Scene) -> Option<(i32, i32, i32)> {
    let (x, y) = s.find(HOOK)?.center();
    let l = s
        .objects()
        .iter()
        .filter(|m| m.kind == ANCHOR)
        .map(|m| m.center().0)
        .min_by_key(|u| u.abs_diff(x))?;
    Some((x, y, l))
}

impl Review {
    pub fn add(&mut self, r: &Attempt) -> Result<()> {
        let prefix = format!("{},{},", r.id.session, r.id.run);
        for (src, with_hook) in [(CONTACTS, true), (HAZARDS, false)] {
            for line in src.lines().filter_map(|l| l.strip_prefix(&prefix)) {
                let (ids, label) = line.rsplit_once(',').context("bad visual label")?;
                let idx = ids
                    .split(',')
                    .map(str::parse::<usize>)
                    .collect::<Result<Vec<_>, _>>()?;
                ensure!(
                    idx.len() == if with_hook { 4 } else { 3 }
                        && idx.windows(2).all(|x| x[1] > x[0]),
                    "invalid label window"
                );
                let scene = |i: usize| {
                    r.inputs
                        .get(i)
                        .map(|p| &p.scene)
                        .context("missing label frame")
                };
                if with_hook {
                    for (j, pair) in idx.as_chunks::<2>().0.iter().enumerate() {
                        let a = hook(scene(pair[0])?).context("unmeasured reviewed hook")?;
                        let b = hook(scene(pair[1])?).context("unmeasured reviewed hook")?;
                        self.pairs.push((
                            r.id.session,
                            r.id.run,
                            pair[1],
                            j == 1,
                            relative_motion(a, b),
                        ));
                    }
                }
                // One vote per event for ground-hazard recognition.
                for (k, kind, name) in [(0, LASER, "laser"), (1, OBSTACLE, "obstacle")] {
                    let found = scene(idx[0])?.find(kind).is_some();
                    let bin = match (label == name, found) {
                        (true, true) => 0,
                        (true, false) => 1,
                        (false, true) => 2,
                        (false, false) => 3,
                    };
                    self.detections[k][bin] += 1;
                    if label == name
                        && !with_hook
                        && let Some(dist) = scene(idx[2])?
                            .objects()
                            .iter()
                            .filter(|m| m.kind == kind)
                            .map(|m| (m.left - ROOT_X).max(ROOT_X - m.right).max(0))
                            .min()
                    {
                        self.lead[k].push(f64::from(dist));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn fit(&self, delta: [f64; 2], rewards: [f64; 3], pickup_y: [f64; 2]) -> Result<Measured> {
        let core = self
            .pairs
            .iter()
            .filter(|e| e.3)
            .map(|e| e.4)
            .reduce(f64::max)
            .context("missing settled pairs")?;
        let flight = self
            .pairs
            .iter()
            .filter(|e| !e.3)
            .map(|e| e.4)
            .reduce(f64::min)
            .context("missing outward pairs")?;
        ensure!(
            core < flight && self.lead.iter().all(|v| !v.is_empty()),
            "unsupported motion or hazard fit"
        );
        // Leave the ambiguous space between the classes untrusted.
        let relative_error = core;
        let mut contacts = [[0; 2]; 2];
        for &(_, _, _, settled, e) in &self.pairs {
            contacts[usize::from(e <= relative_error)][usize::from(settled)] += 1;
        }
        let [hp_silver, magnet_silver, rush_silver] = rewards;
        let result = Measured {
            outward_error: delta,
            relative_error,
            contacts,
            hazards: self.detections,
            hazard_lead: std::array::from_fn(|k| quantile(&self.lead[k], 0.95)),
            hp_silver,
            magnet_silver,
            rush_silver,
            pickup_y,
        };
        result.validate()?;
        Ok(result)
    }
    pub fn score(&self, model: Measured) -> Option<f64> {
        (!self.pairs.is_empty()).then(|| {
            self.pairs
                .iter()
                .map(|e| (model.contact(e.4) - f64::from(e.3)).powi(2))
                .sum::<f64>()
                / self.pairs.len() as f64
        })
    }
}
