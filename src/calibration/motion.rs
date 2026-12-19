//! Full-flight review and independent labels for *dispatched* shots.
//! Outcome and detector evidence remain separate. A release or scene
//! change before settling censors the observation.
use super::corpus::{Attempt, Edge};
use crate::{
    control::Decision,
    model::measured::{Attachment, Motion},
    physics::{
        fast::{Landing, SwingFit},
        projectile,
    },
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const LANDINGS: &str = include_str!("swing_labels.csv");
pub const CONTACTS: &str = include_str!("attachment_labels.csv");
pub const LAMPS: &str = include_str!("lamp_labels.csv");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Hit,
    Miss,
    Ambiguous,
    Interrupted,
}

#[derive(Serialize)]
struct Shot {
    session: u32,
    run: u32,
    frame: usize,
    transfer: bool,
    outcome: Outcome,
    weight: f64,
    confirmation: bool,
}

#[derive(Default)]
pub struct Review {
    shots: Vec<Shot>,
    flights: Vec<Landing>,
    identities: Vec<Identity>,
}

struct Identity {
    session: u32,
    run: u32,
    frame: usize,
    expected: Option<i32>,
    scene: crate::vision::Scene,
    prior: Option<i32>,
    step: Option<i32>,
    speed: Option<f64>,
    elapsed: f64,
}

// Every unconfirmed dispatch was reviewed. The larger confirmed stratum
// was sampled at three systematic midpoints per session and action type.
// Inverse sampling weights prevent the enriched failures from determining
// the population rate. Kish effective n avoids claiming thousands of
// independent labels. Include unknowns in both extreme interval bounds.
fn prior<'a>(samples: impl Iterator<Item = &'a Shot>) -> Option<Attachment> {
    let (mut hits, mut unknown, mut n, mut sq, mut reviewed) = (0., 0., 0., 0., 0);
    for s in samples {
        match s.outcome {
            Outcome::Hit => hits += s.weight,
            Outcome::Miss => {}
            Outcome::Interrupted => continue,
            Outcome::Ambiguous => unknown += s.weight,
        }
        reviewed += 1;
        n += s.weight;
        sq += s.weight * s.weight;
    }
    if reviewed < 2 || hits == 0. || n <= unknown {
        return None;
    }
    let ne = n * n / sq;
    if ne <= 1. {
        return None;
    }
    let mean = (hits / (n - unknown) * ne + 0.5) / (ne + 1.);
    let bound = |p: f64, sign: f64| {
        let z = 1.96;
        let z2 = z * z / ne;
        ((p + z2 / 2. + sign * z * ((p * (1. - p) + z2 / 4.) / ne).sqrt()) / (1. + z2))
            .clamp(0., 1.)
    };
    Some(Attachment {
        mean,
        lower: bound(hits / n, -1.).min(mean),
        upper: bound(((hits + unknown) / n).min(1.), 1.).max(mean),
        reviewed,
    })
}

impl Review {
    pub fn add(&mut self, r: &Attempt, ds: &[Decision]) -> Result<()> {
        let (session, run) = (r.id.session, r.id.run);
        let prefix = format!("{session},{run},");
        let rows = |s: &'static str| s.lines().filter_map(|l| l.strip_prefix(&prefix));
        for row in rows(CONTACTS) {
            let fields: Vec<_> = row.split(',').collect();
            let [frame, kind, stratum, population, label] = fields[..] else {
                anyhow::bail!("bad shot label")
            };
            let frame: usize = frame.parse()?;
            ensure!(
                matches!(r.edges.get(frame), Some(Some(Edge::Down(_)))),
                "missing reviewed dispatch {prefix}{frame}"
            );
            let end = (frame + 1..ds.len())
                .find(|&i| r.edges[i].is_some())
                .unwrap_or(ds.len());
            let confirmation = ds[frame + 1..end].iter().any(|d| d.evidence.latch);
            let transfer = match kind {
                "grapple" => false,
                "transfer" => true,
                _ => anyhow::bail!("bad shot type"),
            };
            let outcome = match label {
                "hit" => Outcome::Hit,
                "miss" => Outcome::Miss,
                "ambiguous" => Outcome::Ambiguous,
                "interrupted" => Outcome::Interrupted,
                _ => anyhow::bail!("bad contact outcome"),
            };
            let weight = match stratum {
                "audit" => f64::from(population.parse::<u32>()?) / 3.,
                "review" if population == "1" => 1.,
                _ => anyhow::bail!("bad sampling weight"),
            };
            ensure!(weight >= 1., "invalid sampling population");
            self.shots.push(Shot {
                session,
                run,
                frame,
                transfer,
                outcome,
                weight,
                confirmation,
            });
        }
        for row in rows(include_str!("landings.csv")).chain(rows(LANDINGS)) {
            let fields: Vec<_> = row.split(',').collect();
            let [start, release, end, "pixel-contact"] = fields[..] else {
                anyhow::bail!("bad landing label")
            };
            let (i, j, k) = (
                start.parse::<usize>()?,
                release.parse::<usize>()?,
                end.parse::<usize>()?,
            );
            ensure!(
                i < j
                    && j < k
                    && k < ds.len()
                    && r.edges[i..j].iter().all(Option::is_none)
                    && r.edges[j + 1..=k].iter().all(Option::is_none),
                "censored swing {prefix}{k}"
            );
            let Some(Edge::Up(key_up)) = r.edges[j] else {
                anyhow::bail!("missing release {prefix}{k}")
            };
            let f = ds[i].frame;
            let speed = f
                .motion
                .speed
                .context("no speed at reviewed confirmation")?;
            let hook = f.hook.context("no hook at reviewed confirmation")?.0;
            let release = key_up
                .checked_sub(r.inputs[i].observed)
                .context("early release")? as f64
                / 1e6;
            let samples = ds[i..=k]
                .iter()
                .filter_map(|d| Some((d.frame.t - f.t, d.frame.height()?)))
                .collect::<Vec<_>>();
            ensure!(
                ds[k].frame.grounded() && !samples.is_empty() && speed > 0. && speed.is_finite(),
                "invalid reviewed flight"
            );
            self.flights.push(Landing {
                session,
                run,
                frame: i,
                duration: ds[k].frame.t - f.t,
                samples,
                hook,
                speed,
                release,
            });
        }
        for row in rows(LAMPS) {
            let fields: Vec<_> = row.split(',').collect();
            let [frame, expected, _] = fields[..] else {
                anyhow::bail!("bad lamp label")
            };
            let i = frame.parse::<usize>()?;
            let expected = expected.parse::<i32>()?;
            ensure!(i > 0 && i < ds.len(), "bad lamp frame");
            let f = ds[i].frame;
            self.identities.push(Identity {
                session,
                run,
                frame: i,
                expected: (expected != 0).then_some(expected),
                scene: r.inputs[i].scene.clone(),
                prior: ds[i - 1].frame.anchor,
                step: f.motion.step,
                speed: f.motion.speed,
                elapsed: f.t - ds[i - 1].frame.t,
            });
        }
        Ok(())
    }

    pub fn fit(&self, through: u32) -> Motion {
        let train = self
            .flights
            .iter()
            .filter(|p| p.session <= through)
            .collect::<Vec<_>>();
        let dev = self
            .flights
            .iter()
            .filter(|p| p.session == through + 1)
            .collect::<Vec<_>>();
        let catches = std::array::from_fn(|k| {
            prior(
                self.shots
                    .iter()
                    .filter(|s| s.session <= through && s.transfer == (k == 1)),
            )
        });
        Motion {
            swing: SwingFit::fit(&train, &dev),
            catches,
        }
    }

    pub fn report(&self, m: Motion, scroll_error: f64) -> Value {
        let mut sessions = BTreeMap::<u32, Session>::new();
        for s in &self.shots {
            let group = sessions.entry(s.session).or_default();
            group.reviewed += 1;
            if s.outcome == Outcome::Interrupted {
                group.interrupted += 1;
                continue;
            }
            if s.outcome == Outcome::Ambiguous {
                group.ambiguous += 1;
                continue;
            }
            let hit = s.outcome == Outcome::Hit;
            group.false_confirmations += u32::from(!hit && s.confirmation);
            group.missed_confirmations += u32::from(hit && !s.confirmation);
            if let Some(p) = m.attachment(s.transfer) {
                let loss = (p.mean - f64::from(hit)).powi(2);
                group.weighted_loss += s.weight * loss;
                group.weight += s.weight;
                group.brier = Some(group.weighted_loss / group.weight);
            }
        }
        let mut flights = vec![];
        for p in &self.flights {
            let g = sessions.entry(p.session).or_default();
            let score = m.swing.and_then(|fit| p.errors(fit));
            if let (Some(fit), Some((dt, dy))) = (m.swing, score) {
                g.supported += 1;
                g.duration_covered += u32::from(dt <= fit.margin_s);
                g.feet_covered += u32::from(dy <= fit.margin_px);
                g.duration_sum += dt * 1000.;
                g.feet_sum += dy;
                g.mean_absolute_ms = Some(g.duration_sum / f64::from(g.supported));
                g.mean_p95_feet_px = Some(g.feet_sum / f64::from(g.supported));
            } else {
                g.abstained += 1;
            }
            flights.push(json!({"session":p.session,"run":p.run,"confirmation":p.frame,"speed":p.speed,"hook":p.hook,"release_s":p.release,"duration_s":p.duration,"absolute_error_s_and_p95_feet_px":score}));
        }
        let mut matches = vec![];
        for row in &self.identities {
            let g = sessions.entry(row.session).or_default();
            let measured = row.prior.zip(row.speed).and_then(|(x, v)| {
                projectile::lamp(
                    &row.scene,
                    x,
                    v,
                    row.step,
                    row.elapsed,
                    scroll_error,
                    scroll_error,
                )
            });
            g.lamp_controls += 1;
            g.lamp_errors += u32::from(measured != row.expected);
            matches.push(json!({"session":row.session,"run":row.run,"frame":row.frame,"expected":row.expected,"matched":measured}));
        }
        json!({"sessions":sessions,"fit":m,"shots":self.shots,"flights":flights,"lamp_checks":matches})
    }
}

#[derive(Default, Serialize)]
struct Session {
    reviewed: u32,
    ambiguous: u32,
    interrupted: u32,
    false_confirmations: u32,
    missed_confirmations: u32,
    brier: Option<f64>,
    supported: u32,
    abstained: u32,
    duration_covered: u32,
    feet_covered: u32,
    mean_absolute_ms: Option<f64>,
    mean_p95_feet_px: Option<f64>,
    lamp_controls: u32,
    lamp_errors: u32,
    #[serde(skip)]
    weighted_loss: f64,
    #[serde(skip)]
    weight: f64,
    #[serde(skip)]
    duration_sum: f64,
    #[serde(skip)]
    feet_sum: f64,
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/motion.rs"]
mod tests;
