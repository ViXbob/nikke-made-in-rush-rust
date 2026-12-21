//! Offline fit. Response labels use motion after dispatch. The predictor
//! accepts only the nested pre-press observation, never the wrapper.
use crate::{
    model::{ModelSnapshot, VERSION},
    physics::{
        ProjectileInput, ShotKind,
        projectile::{
            probability::{self, Contact, Fit, logistic},
            shot,
        },
    },
    recording::create_output,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
};

#[derive(clap::Args)]
pub struct ShotFit {
    /// JSON Lines with shot, session, lag (1..3 or null) and hit (bool or null).
    pub labels: PathBuf,
    /// Pinned schema 10 launch geometry.
    #[arg(long)]
    pub base: PathBuf,
    #[arg(long)]
    pub output: PathBuf,
    /// Pin the gap comparison for an offline ablation or historical replay.
    #[arg(long, value_enum, default_value_t = GapComparison::Both)]
    gap_policy: GapComparison,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum GapComparison {
    Legacy,
    Paired,
    Forward,
    Both,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Label {
    shot: ProjectileInput,
    session: String,
    lag: Option<usize>,
    hit: Option<bool>,
}

struct Sample<const N: usize, const K: usize> {
    paths: [[f64; N]; K],
    mass: [f64; K],
    yes: bool,
}

// Penalized logistic regression. Unit ridge corresponds to a standard
// normal prior on scaled slopes. Leave the intercept unpenalized.
fn regress<const N: usize, const K: usize>(data: &[Sample<N, K>]) -> Result<[f64; N]> {
    ensure!(
        data.iter().any(|r| r.yes) && data.iter().any(|r| !r.yes),
        "both outcomes required"
    );
    let mut beta = [0.; N];
    for _ in 0..50 {
        let mut h = [[0.; N]; N];
        let mut g = [0.; N];
        for i in 1..N {
            h[i][i] = 1.;
            g[i] = -beta[i];
        }
        for &Sample { paths, mass, yes } in data {
            // Marginal likelihood for a known outcome with a latent
            // response. A measured delay is a one-hot distribution.
            // Use the expected complete-data information for the step.
            let sign = if yes { 1. } else { -1. };
            let odds = paths.map(|x| logistic(x.map(|v| v * sign), beta));
            let likelihood: [f64; K] = std::array::from_fn(|i| mass[i] * odds[i]);
            let total = likelihood.iter().sum::<f64>();
            ensure!(total > 0., "zero probability for observed outcome");
            for ((x, p), value) in paths.into_iter().zip(odds).zip(likelihood) {
                let weight = value / total;
                for i in 0..N {
                    g[i] += weight * x[i] * sign * (1. - p);
                    for j in 0..N {
                        h[i][j] += weight * x[i] * x[j] * p * (1. - p);
                    }
                }
            }
        }
        // Positive-definite normal equations. Solve for the Newton step.
        for i in 0..N {
            let scale = h[i][i];
            ensure!(scale > 1e-10, "singular shot fit");
            g[i] /= scale;
            for v in &mut h[i] {
                *v /= scale;
            }
            let row = h[i];
            for k in 0..N {
                if k != i {
                    let f = h[k][i];
                    g[k] -= f * g[i];
                    for (a, b) in h[k].iter_mut().zip(row) {
                        *a -= f * b;
                    }
                }
            }
        }
        for i in 0..N {
            beta[i] += g[i];
        }
        if g.iter().all(|d| d.abs() < 1e-8) {
            return Ok(beta);
        }
    }
    anyhow::bail!("shot fit did not converge")
}

pub fn fit_shots(options: ShotFit) -> Result<()> {
    let mut base = ModelSnapshot::parse(&fs::read(options.base)?)?;
    ensure!(base.schema == 10, "expected schema 10");
    let mut training = blake3::Hasher::new();
    training.update(b"shot-probability-v1");
    training.update(base.id().as_bytes());
    let mut seen = HashSet::new();
    let mut latency = Vec::new();
    let mut labeled = Vec::new();
    let mut counts = [[0; 3]; 4];
    let mut advances = [[0; 3]; 2];
    let mut outcomes = [0; 2];
    for (i, line) in BufReader::new(fs::File::open(options.labels)?)
        .lines()
        .enumerate()
    {
        let line = line?;
        let Label {
            shot: q,
            session,
            lag,
            hit,
        } = serde_json::from_str(&line)
            .with_context(|| format!("invalid shot label on line {}", i + 1))?;
        // Split whole sessions before inspecting their trajectories.
        let (mode, index) = session.split_once('-').context("missing session index")?;
        let selected = match mode {
            "live" => (23..=40).contains(&index.parse::<u32>()?),
            "manual" => (1..=4).contains(&index.parse::<u32>()?),
            "flagged" => false,
            _ => anyhow::bail!("unknown shot session"),
        };
        if !selected {
            continue;
        }
        ensure!(
            q.manual == (mode == "manual") && seen.insert(q.id.clone()),
            "wrong mode or duplicate shot {}",
            q.id
        );
        let (paths, _) = shot::simulate(&q, &base)?;
        let Some(paths) = paths else {
            ensure!(
                lag.is_none() && hit != Some(true),
                "invalid targetless label"
            );
            continue;
        };
        training.update(line.as_bytes());
        training.update(b"\n");
        if let Some(lag) = lag {
            ensure!((1..=3).contains(&lag), "invalid response");
            counts[probability::group(q.manual, q.kind)][lag - 1] += 1;
            if let Some(t) = q.timing
                && let Some(step) = t.progress
            {
                latency.push(Sample {
                    paths: [t.features(
                        q.manual,
                        q.kind,
                        q.rush,
                        q.speed.context("missing speed")?,
                    )],
                    mass: [1.],
                    yes: lag == 1,
                });
                if !q.manual && matches!(q.kind, ShotKind::Transfer) && !q.rush && step > 0 {
                    advances[usize::from(step > 1)][lag - 1] += 1;
                }
            }
        }
        if let Some(yes) = hit {
            outcomes[usize::from(yes)] += 1;
            let [a, b, c] = paths.map(|p| Contact::features(p, q.kind).context("expired response"));
            let features = [a?, b?, c?];
            labeled.push((q, lag, features, yes));
        }
    }
    let mut fit = Fit {
        grapple: None,
        transfer_study: None,
        gap: match options.gap_policy {
            GapComparison::Legacy => None,
            GapComparison::Paired => Some(probability::GapPolicy::Paired),
            GapComparison::Forward => Some(probability::GapPolicy::Forward),
            GapComparison::Both => Some(probability::GapPolicy::Both),
        },
        first: regress(&latency)?,
        counts,
        advances,
        contact: Contact {
            coefficients: [0.; 8],
        },
        outcomes,
    };
    let contact: Vec<_> = labeled
        .into_iter()
        .map(|(q, lag, paths, yes)| {
            let mass = match lag {
                Some(d) => std::array::from_fn(|i| f64::from(i + 1 == d)),
                None => fit.delay(q.manual, q.kind, q.rush, q.speed, q.timing),
            };
            Sample { paths, mass, yes }
        })
        .collect();
    fit.contact.coefficients = regress(&contact)?;
    base.schema = if fit.gap.is_some() { VERSION } else { 11 };
    base.shots = Some(fit);
    base.training = training.finalize().to_hex().to_string();
    base.validate()?;
    serde_json::to_writer_pretty(create_output(&options.output)?, &base)?;
    println!(
        "{} delay observations, {} misses, {} hits, model {}",
        latency.len(),
        outcomes[0],
        outcomes[1],
        base.id()
    );
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/shots.rs"]
mod tests;
