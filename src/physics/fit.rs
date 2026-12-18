//! Estimate motion coefficients from labelled flights independently of reporting.
use anyhow::{Context, Result, ensure};

use super::{
    KNOTS, Model,
    observations::{Action, Frame, Run},
};

pub(super) fn quantile(mut v: Vec<f64>, q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable_by(f64::total_cmp);
    Some(v[((v.len() - 1) as f64 * q).round() as usize])
}

fn median(v: Vec<f64>) -> Result<f64> {
    quantile(v, 0.5).context("no usable samples")
}

// Fit y=a+b*x with median pair slopes. Near-equal x coordinates give
// unstable slopes, particularly for two observations from one speed tier.
fn line(points: &[(f64, f64)], min_dx: f64) -> Result<[f64; 2]> {
    let mut slopes = Vec::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        for &(u, v) in &points[..i] {
            if (u - x).abs() >= min_dx {
                slopes.push((v - y) / (u - x));
            }
        }
    }
    let b = median(slopes).context("insufficient variation across trajectories")?;
    let a = median(points.iter().map(|&(x, y)| y - b * x).collect())?;
    Ok([a, b])
}

// No resampling through a detector dropout. This interpolation is only for
// fitting recorded trajectories. Predictions always use elapsed seconds.
fn feet_at(frames: &[Frame], t: f64) -> Option<f64> {
    let i = frames.partition_point(|r| r.t < t);
    let b = frames.get(i)?;
    if (b.t - t).abs() < 1e-7 {
        return b.height();
    }
    let a = frames.get(i.checked_sub(1)?)?;
    if b.t - a.t > 0.05 {
        return None;
    }
    let y = a.height()?;
    Some(y + (b.height()? - y) * (t - a.t) / (b.t - a.t))
}

pub(super) fn fit(runs: &[&Run]) -> Result<Model> {
    let mut standing = Vec::new();
    let mut delays = Vec::new();
    let mut jumps = Vec::new();
    let mut swing_times = Vec::new();
    let mut knots: [Vec<_>; KNOTS] = std::array::from_fn(|_| Vec::new());
    for run in runs {
        let f = &run.frames;
        standing.extend(f.iter().filter(|r| r.grounded()).filter_map(Frame::height));
        for trial in &run.trials {
            if trial.action == Action::Jump {
                delays.extend(trial.latency);
            }
            let Some(dt) = trial.duration(f) else {
                continue;
            };
            match trial.action {
                Action::Jump => jumps.push(dt),
                Action::Grapple => {
                    let (Some(speed), Some(x)) = (trial.speed(f), trial.hook_x(f)) else {
                        continue;
                    };
                    // dt = tail + (hook_x - intercept_x) / speed.
                    swing_times.push((1. / speed, dt - x / speed));
                    for (i, knot) in knots.iter_mut().enumerate() {
                        let t = trial.origin(f) + dt * i as f64 / (KNOTS - 1) as f64;
                        if let Some(y) = feet_at(f, t) {
                            knot.push((x - 400., y));
                        }
                    }
                }
                Action::Unconfirmed => unreachable!(),
            }
        }
    }
    ensure!(
        jumps.len() >= 3 && swing_times.len() >= 5,
        "need at least three isolated jumps and five complete grapples with scroll measurements per run"
    );
    let floor_y = median(standing)?;
    let delay = median(delays)?;
    let jump_time = median(jumps)?;
    ensure!(delay < jump_time, "takeoff latency longer than jump");
    // The parabola is constrained to the resting foot level at takeoff
    // and contact. Estimate gravity from the middle of each jump where
    // the spin animation and uncertain contact times matter least.
    let mut accelerations = Vec::new();
    for r in runs {
        for trial in &r.trials {
            if trial.action != Action::Jump {
                continue;
            }
            let Some(last) = trial.landing else { continue };
            let mut samples = Vec::new();
            for f in &r.frames[trial.index..last] {
                let t = f.t - trial.down;
                let phase = (t - delay) / (jump_time - delay);
                if (0.2..=0.8).contains(&phase)
                    && let Some(y) = f.height()
                {
                    samples.push(2. * (floor_y - y) / ((t - delay) * (jump_time - t)));
                }
            }
            if let Some(g) = quantile(samples, 0.5) {
                accelerations.push(g);
            }
        }
    }
    let gravity = median(accelerations)?;
    let [swing_tail, neg_x] = line(&swing_times, 0.00015)?;
    let mut swing = [[0.; 2]; KNOTS];
    for (knot, points) in swing.iter_mut().zip(&knots) {
        *knot = line(points, 15.)?;
    }
    ensure!(gravity > 0. && swing_tail > 0., "invalid fitted physics");
    Ok(Model {
        floor_y,
        delay,
        jump_time,
        gravity,
        swing_tail,
        swing_x: -neg_x,
        swing,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/physics/fit.rs"]
mod tests;
