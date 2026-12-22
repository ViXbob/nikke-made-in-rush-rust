//! Optimal stopping for a single unanchored collection press. Prices use
//! only marks visible now, shifted from this observation once per horizon.
use super::{Cast, Forecast, LATENCY, RECOVERY, Reward, TICK, TICKS, Window, usable};
use crate::{
    physics::collection::trajectory::{self, Projection},
    vision::Scene,
};

#[derive(Clone, Copy, Default)]
struct Value {
    points: f64,
    press: f64,
}

#[derive(Clone, Copy)]
struct Branch {
    steps: usize,
    jitter: usize,
    weight: f64,
}

// Sixteen subdivisions give about 1 ms resolution while retaining every
// whole-tick release boundary. Spend the root's fractional bin before
// rounding so the first transition has the exact physical reach.
const PARTS: usize = 16;

fn excess(steps: usize, us: u32, fraction: f64) -> usize {
    let ticks = f64::from(us) * 1e-6 / TICK - steps as f64;
    (ticks * PARTS as f64 - fraction).max(0.).ceil() as usize
}

// A repeat consumes time before the next distinct observation. Preserve
// the existing cadence and pose-loss calibration, including the mass lost
// on a second repeat. Round only the excess over nominal travel upward.
fn branches(
    m: &Forecast,
    cadence: [f64; 4],
    heal: bool,
    drop: Option<i32>,
    fraction: f64,
) -> Vec<Branch> {
    let available = if heal { [35. / 52.; 2] } else { usable(drop) };
    let mut out = Vec::with_capacity(12);
    for steps in 1..=3 {
        for (repeat, weight) in [cadence[steps], cadence[0] * m.after_repeat[steps]]
            .into_iter()
            .enumerate()
        {
            let samples = LATENCY[repeat][usize::from(steps > 1)];
            let weight = weight * available[repeat] / samples.len() as f64;
            if weight == 0. {
                continue;
            }
            for us in samples {
                let jitter = excess(steps, us, fraction);
                if let Some(Branch {
                    steps: s,
                    jitter: e,
                    weight: p,
                }) = out.last_mut()
                    && *s == steps
                    && *e == jitter
                {
                    *p += weight;
                } else {
                    out.push(Branch {
                        steps,
                        jitter,
                        weight,
                    });
                }
            }
        }
    }
    if !heal {
        let weight = (1. - cadence[0]) * (1. - available[0]) * (111. / 124.)
            + cadence[0] * (1. - m.after_repeat[0]) * (1. - available[1]) * (10. / 18.);
        out.push(Branch {
            steps: RECOVERY,
            jitter: 0,
            weight,
        });
    }
    out
}

// rows[world steps][accumulated jitter bins][single or multi-step arrival].
// Expired or unavailable opportunities contribute zero, without rescaling.
type Row<const N: usize> = Vec<[[Value; N]; 2]>;

fn wait<const N: usize>(
    rows: &[Row<N>],
    world: usize,
    extra: usize,
    transitions: &[Branch],
    weights: &[[f64; N]; RECOVERY],
) -> Value {
    let mut future = Value::default();
    for b in transitions {
        if let Some(row) = rows.get(world + b.steps)
            && let Some(pair) = row.get(extra + b.jitter)
        {
            let next = pair[usize::from(b.steps > 1)];
            for (v, &p) in next.iter().zip(&weights[b.steps - 1]) {
                future.points += b.weight * p * v.points;
                future.press += b.weight * p * v.press;
            }
        }
    }
    future
}

fn solve_paths<const N: usize>(
    window: &Window,
    m: &Forecast,
    reach: impl Fn(f64) -> Option<usize>,
    face: impl Fn(usize) -> f64,
    mut price: impl FnMut(usize, usize, usize) -> [f64; N],
    transition: impl Fn(usize, usize) -> [f64; N],
) -> Value {
    // Time advances on every edge. Work back from the last possible
    // press. Different paths to a state share the same continuation.
    let budget = window.earliest / TICK * PARTS as f64;
    let end = budget as usize / PARTS;
    let mut rows: Vec<Row<N>> = vec![Vec::new(); end + 1];
    let transitions_by_pose: [[[f64; N]; RECOVERY]; N] =
        std::array::from_fn(|group| std::array::from_fn(|k| transition(k + 1, group)));
    // Each transition advances by at least one tick. No path can have
    // accumulated more jitter than this many worst-case callbacks.
    let max_extra = excess(1, *LATENCY.iter().flatten().flatten().max().unwrap(), 0.);
    for world in (1..end).rev() {
        let remaining = budget as usize - world * PARTS;
        if reach((remaining / PARTS) as f64 * TICK).is_none()
            || !super::super::launch_height(m.schema, face(world))
        {
            continue;
        }
        let drop = (face(world) - face(world - 1)).round() as i32;
        let transitions = m
            .after_step
            .map(|p| branches(m, p, window.recent_heal, Some(drop), 0.));
        // Price a given reach only once, regardless of callback jitter.
        let mut prices = [[None; TICKS + 1]; 2];
        let mut row = Vec::new();
        for extra in 0..=(world * max_extra).min(remaining) {
            let Some(ticks) = reach(((remaining - extra) / PARTS) as f64 * TICK) else {
                break;
            };
            row.push(std::array::from_fn(|last| {
                let shots = *prices[last][ticks].get_or_insert_with(|| price(world, ticks, last));
                // At a later observation the player knows its pose, but
                // the next residual is still random. Maximize here, then
                // average over possible arrivals in the predecessor.
                std::array::from_fn(|group| {
                    let shot = shots[group];
                    let later = wait(
                        &rows,
                        world,
                        extra,
                        &transitions[last],
                        &transitions_by_pose[group],
                    );
                    if shot >= m.profile.gold && shot >= later.points {
                        Value {
                            points: shot,
                            press: 1.,
                        }
                    } else {
                        later
                    }
                })
            }));
        }
        rows[world] = row;
    }
    wait(
        &rows,
        0,
        0,
        &branches(
            m,
            m.cadence,
            window.recent_heal,
            window.drop_px,
            budget.fract(),
        ),
        &[[1. / N as f64; N]; RECOVERY],
    )
}

fn solve(
    window: &Window,
    m: &Forecast,
    reach: impl Fn(f64) -> Option<usize>,
    face: impl Fn(usize) -> f64,
    mut price: impl FnMut(usize, usize, usize) -> f64,
) -> Value {
    solve_paths(
        window,
        m,
        reach,
        face,
        |n, t, k| [price(n, t, k)],
        |_, _| [1.],
    )
}

pub(super) fn compare(
    window: &Window,
    scene: &Scene,
    m: &Forecast,
    cast: Cast,
    r: &mut Reward,
    reach: impl Fn(f64) -> Option<usize>,
) {
    let timing = m.transfer.expect("collection timing");
    let mode = m.profile.collection.and_then(|study| study.projection);
    let price = |world: usize, ticks, last: usize, projected: Option<f64>| {
        Cast {
            ticks,
            projected,
            response: timing.future[last],
            ..cast
        }
        .reward(scene, m.profile, world as f64 * TICK)
        .total()
    };
    let face = |world: usize| {
        cast.face + cast.curve.feet_y(cast.elapsed + world as f64 * TICK)
            - cast.curve.feet_y(cast.elapsed)
    };
    let future = if matches!(mode, Some(Projection::Mean | Projection::Distribution)) {
        let end = (window.earliest / TICK).floor() as usize;
        let heights: Vec<_> = (0..=end)
            .map(|n| trajectory::heights(cast, window.motion, window.earliest, n))
            .collect();
        let mean = |n: usize| heights[n].iter().sum::<f64>() / 3.;
        if mode == Some(Projection::Distribution) {
            let values = |n: usize, t, k| heights[n].map(|y| price(n, t, k, Some(y)));
            r.wait_one = reach(window.earliest - TICK)
                .map_or(0., |t| values(1, t, 0).iter().sum::<f64>() / 3.);
            solve_paths(window, m, reach, mean, values, trajectory::transition)
        } else {
            let value = |n: usize, t, k| price(n, t, k, Some(mean(n)));
            r.wait_one = reach(window.earliest - TICK).map_or(0., |t| value(1, t, 0));
            solve(window, m, reach, mean, value)
        }
    } else {
        solve(window, m, reach, face, |n, t, k| price(n, t, k, None))
    };
    r.wait_expected = future.points;
    r.wait = future.points;
    r.wait_probability = future.press;
}

#[cfg(test)]
#[path = "../../../../../tests/unit/control/stopping.rs"]
mod tests;
