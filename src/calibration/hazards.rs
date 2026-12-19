//! Independent scene sampling and swept contact calibration. Labels are
//! visual presence at three instants. An occluded instant casts no vote.
use super::{corpus::Attempt, fit::quantile, reviewed::HAZARDS};
use crate::{
    physics::ROOT_X,
    tracking::Tracker,
    vision::{Scene, Size, kind::*},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::BTreeMap;

pub(super) const SCENES: &str = include_str!("hazard_scenes.csv");

#[derive(Default, Serialize)]
struct Counts {
    // laser, obstacle. Counts are frame presence, not component count.
    confusion: [[usize; 4]; 2],
    unknown: usize,
    visible_pairs: [usize; 2],
    id_breaks: [usize; 2],
    onset_pairs: [usize; 2],
    missed_at_entry: [usize; 2],
    groups: usize,
    incomplete_span: usize,
}
#[derive(Default, Serialize)]
pub(super) struct Review {
    uniform: BTreeMap<u32, Counts>,
    directed: BTreeMap<u32, Counts>,
    discrepancies: Vec<(u32, u32, usize, usize, bool)>,
    entries: Vec<Entry>,
    contact: Vec<Contact>,
}
#[derive(Serialize)]
struct Entry {
    session: u32,
    run: u32,
    first_visible_sample: usize,
    kind: usize,
    // The previous label is five frames earlier. Report the delay
    // from the labeled sample and preserve right censoring.
    next_detection_us: Option<u64>,
    remaining_px: Option<i32>,
}
#[derive(Serialize)]
struct Contact {
    session: u32,
    run: u32,
    frame: usize,
    kind: usize,
    hit: bool,
    // Minimum horizontal and vertical expansion needed for contact.
    residual: Option<[f64; 2]>,
}

fn observed(label: u8) -> Result<Option<[bool; 2]>> {
    Ok(match label {
        b'?' => None,
        b'-' => Some([false, false]),
        b'l' => Some([true, false]),
        b'b' => Some([true, true]),
        b'r' | b'o' | b'd' | b't' | b'x' => Some([false, true]),
        _ => anyhow::bail!("unknown visual label"),
    })
}
fn separation(scene: &Scene, kind: i32) -> Option<[f64; 2]> {
    let foot = scene.find(FEET)?.center().1;
    let (dx, dy) = scene
        .objects()
        .iter()
        .filter(|m| m.kind == kind)
        .map(|m| {
            (
                (m.left - ROOT_X).max(ROOT_X - m.right).max(0),
                (m.top - foot).max(0),
            )
        })
        .min_by_key(|&(x, y)| x.max(y))?;
    Some([f64::from(dx), f64::from(dy)])
}
impl Review {
    pub fn add(&mut self, r: &Attempt) -> Result<()> {
        let s = r.id.session;
        let prefix = format!("{},{},", s, r.id.run);
        for row in SCENES.lines().filter_map(|l| l.strip_prefix(&prefix)) {
            let mut fields = row.split(',');
            let center = fields.next().context("center")?.parse::<usize>()?;
            let labels = fields.next().context("visual classes")?.as_bytes();
            let counts = match fields.next() {
                Some("uniform") => self.uniform.entry(s).or_default(),
                Some("directed") => self.directed.entry(s).or_default(),
                _ => anyhow::bail!("invalid sampling stratum"),
            };
            ensure!(
                center >= 5 && center + 5 < r.inputs.len() && labels.len() == 3,
                "invalid visual window"
            );
            let mut tracker = Tracker::default();
            let mut previous: Option<[bool; 2]> = None;
            let mut ids: [Vec<u32>; 2] = Default::default();
            for j in 0..=10 {
                let frame = center - 5 + j;
                let input = &r.inputs[frame];
                tracker.update(
                    &input.scene,
                    Size {
                        width: 960,
                        height: 740,
                    },
                    input.capture,
                );
                if j % 5 != 0 {
                    continue;
                }
                let label = labels[j / 5];
                let Some(truth) = observed(label)? else {
                    counts.unknown += 1;
                    previous = None;
                    continue;
                };
                for (k, kind) in [LASER, OBSTACLE].into_iter().enumerate() {
                    let tracks = tracker
                        .tracks
                        .iter()
                        .filter(|t| t.mark.kind == kind)
                        .collect::<Vec<_>>();
                    let found = !tracks.is_empty();
                    let bin = 2 * usize::from(!truth[k]) + usize::from(!found);
                    counts.confusion[k][bin] += 1;
                    if truth[k] != found {
                        self.discrepancies.push((s, r.id.run, frame, k, truth[k]));
                    }
                    if let Some([laser, obstacle]) = previous
                        && truth[k]
                    {
                        if [laser, obstacle][k] {
                            counts.visible_pairs[k] += 1;
                            if !tracks.iter().any(|t| ids[k].contains(&t.id)) {
                                counts.id_breaks[k] += 1
                            }
                        } else {
                            counts.onset_pairs[k] += 1;
                            counts.missed_at_entry[k] += usize::from(!found);
                            let next = r.inputs[frame..].iter().take(6).find_map(|f| {
                                f.scene
                                    .find(kind)
                                    .map(|m| (f.observed - input.observed, m.left - ROOT_X))
                            });
                            self.entries.push(Entry {
                                session: s,
                                run: r.id.run,
                                first_visible_sample: frame,
                                kind: k,
                                next_detection_us: next.map(|p| p.0),
                                remaining_px: next.map(|p| p.1),
                            });
                        }
                    }
                    ids[k] = tracks.iter().map(|t| t.id).collect();
                    // Overlapping objects may merge into a single wide
                    // component. Check coverage, not the box count.
                    if kind == OBSTACLE && matches!(label, b'd' | b't' | b'x') {
                        counts.groups += 1;
                        let left = tracks.iter().map(|t| t.mark.left).min();
                        let right = tracks.iter().map(|t| t.mark.right).max();
                        // At least the center-to-center span of the row.
                        let span = if label == b'd' { 38 } else { 76 };
                        counts.incomplete_span +=
                            usize::from(!left.zip(right).is_some_and(|(l, r)| r - l >= span));
                    }
                }
                previous = Some(truth);
            }
        }
        for row in HAZARDS.lines().filter_map(|l| l.strip_prefix(&prefix)) {
            let mut f = row.split(',');
            let approach = f.next().context("approach")?.parse::<usize>()?;
            let near = f.next().context("near")?.parse::<usize>()?;
            let hit = f.next().context("contact")?.parse::<usize>()?;
            let kind = match f.next() {
                Some("laser") => 0,
                Some("obstacle") => 1,
                _ => anyhow::bail!("hazard class"),
            };
            for frame in [approach, near, hit] {
                let scene = &r.inputs.get(frame).context("contact frame")?.scene;
                self.contact.push(Contact {
                    session: s,
                    run: r.id.run,
                    frame,
                    kind,
                    hit: frame == hit,
                    residual: separation(scene, [LASER, OBSTACLE][kind]),
                });
            }
        }
        Ok(())
    }
    pub fn fit(&self, through: u32) -> Result<[f64; 2]> {
        // One example per independently reviewed hit. Pool rare classes
        // rather than extrapolating a hitbox from a single rabbit.
        let hits = self
            .contact
            .iter()
            .filter(|r| r.session <= through && r.hit)
            .filter_map(|r| r.residual)
            .collect::<Vec<_>>();
        ensure!(!hits.is_empty(), "no measured body contacts");
        Ok(std::array::from_fn(|i| {
            quantile(&hits.iter().map(|p| p[i]).collect::<Vec<_>>(), 0.95)
        }))
    }
    pub fn evaluate(&self, pad: [f64; 2]) -> BTreeMap<u32, [usize; 5]> {
        let mut per_session = BTreeMap::new();
        for c in &self.contact {
            let count = per_session.entry(c.session).or_insert([0; 5]);
            let bin = c.residual.map_or(4, |[x, y]| {
                2 * usize::from(!c.hit) + usize::from(x > pad[0] || y > pad[1])
            });
            count[bin] += 1;
        }
        per_session
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/hazards.rs"]
mod tests;
