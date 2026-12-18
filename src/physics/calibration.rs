use super::{
    KNOTS, Model,
    observations::{self, Action, Frame, ROOT_X, Run},
};
use crate::recording;
use anyhow::{Context, Result, ensure};
use clap::Args;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

#[derive(Args)]
pub struct Options {
    /// Manual RUSH0002 recording with Space events.
    first: PathBuf,
    /// Separate recording at the same layout and settings.
    second: PathBuf,
    /// Export one row per press using the other recording's model.
    #[arg(long)]
    csv: Option<PathBuf>,
    /// Export sampled foot positions and their out-of-run forecasts.
    #[arg(long)]
    traces: Option<PathBuf>,
}

fn quantile(mut v: Vec<f64>, q: f64) -> Option<f64> {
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

fn fit(runs: &[&Run]) -> Result<Model> {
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

#[derive(Default)]
struct Errors {
    seconds: Vec<f64>,
    travel: Vec<f64>,
    feet: Vec<f64>,
}

fn summary(xs: &[f64], factor: f64) -> String {
    if xs.is_empty() {
        return "n=0".to_owned();
    }
    let q = |fraction| quantile(xs.to_vec(), fraction).unwrap() * factor;
    format!(
        "n={} median {:.1} p95 {:.1} max {:.1}",
        xs.len(),
        q(0.5),
        q(0.95),
        q(1.)
    )
}

impl Errors {
    fn print(&self, label: &str) {
        println!(
            "{label} absolute error, time ms {}, travel px {}, feet Y px {}",
            summary(&self.seconds, 1000.),
            summary(&self.travel, 1.),
            summary(&self.feet, 1.)
        );
    }
    fn margin(&self, cadence: f64) -> Result<f64> {
        let error = quantile(self.seconds.clone(), 0.95).context("no landing errors")?;
        Ok(((error + cadence) * 60.).ceil() / 60.)
    }
}

#[derive(Default)]
struct Validation {
    jumps: Errors,
    grapples: Errors,
}

fn field(x: Option<f64>) -> String {
    x.map(|v| format!("{v:.3}")).unwrap_or_default()
}

fn evaluate(
    model: &Model,
    run: &Run,
    id: usize,
    mut csv: impl Write,
    mut traces: impl Write,
    totals: &mut Validation,
) -> Result<()> {
    let f = &run.frames;
    let mut local = Validation::default();
    for trial in &run.trials {
        let j = trial.index;
        let speed = trial.speed(f);
        let x = trial.hook_x(f);
        let origin = trial.origin(f);
        let observed = trial.duration(f);
        let travel = trial.observed_travel(f);
        // Even when the first frame contains the trigger and no prior
        // world speed exists, a jump time is identifiable.
        let p = match trial.action {
            Action::Jump => model.predict(speed, None),
            Action::Grapple => x.and_then(|hx| model.predict(speed, Some(hx))),
            Action::Unconfirmed => None,
        };
        // Project from the last available scene through the fractional
        // interval before the press. This is zero at hook confirmation.
        let predicted_travel = trial
            .start
            .and_then(|i| Some(speed? * (p?.seconds + origin - f[i].t)));
        if let (Some(end), Some(dt), Some(p)) = (trial.landing, observed, p) {
            let (all, part) = if trial.action == Action::Jump {
                (&mut totals.jumps, &mut local.jumps)
            } else {
                (&mut totals.grapples, &mut local.grapples)
            };
            for (offset, r) in f[j..=end].iter().enumerate() {
                let t = r.t - origin;
                if t < 0. {
                    continue;
                }
                let forecast = model.feet_y(p, t);
                if let Some(y) = r.height() {
                    let dy = (forecast - y).abs();
                    all.feet.push(dy);
                    part.feet.push(dy);
                }
                writeln!(
                    traces,
                    "{id},{j},{},{:.3},{forecast:.3},{}",
                    j + offset,
                    t * 1000.,
                    field(r.height())
                )?;
            }
            for set in [all, part] {
                set.seconds.push((p.seconds - dt).abs());
                if let (Some(dx), Some(pred)) = (travel, predicted_travel) {
                    set.travel.push((pred - dx).abs());
                }
            }
        }
        let num = |n: Option<usize>| n.map(|v| v.to_string()).unwrap_or_default();
        writeln!(
            csv,
            "{id},{j},{:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            trial.action,
            trial.outcome,
            trial.chain,
            field(trial.hold.map(|v| v * 1000.)),
            field(trial.latency.map(|v| v * 1000.)),
            num(trial.start),
            num(trial.landing),
            field(trial.anchor.map(f64::from)),
            field(x),
            field(speed),
            field(p.map(|v| v.seconds * 1000.)),
            field(observed.map(|v| v * 1000.)),
            field(predicted_travel),
            field(travel),
            field(trial.landing.and_then(|k| f[k].height()))
        )?;
    }
    println!("Run {id}, trained on run {}", 3 - id);
    local.jumps.print("  Jump");
    local.grapples.print("  Hook");
    Ok(())
}

fn report_runs(runs: &[Run]) -> Result<f64> {
    let events: Vec<_> = runs.iter().flat_map(|r| &r.trials).collect();
    let frames = || runs.iter().flat_map(|r| r.frames.iter());
    let delay = |action| {
        events
            .iter()
            .filter(|e| e.action == action)
            .filter_map(|e| e.latency)
            .collect::<Vec<_>>()
    };
    let attachments = events
        .iter()
        .filter(|e| e.action == Action::Grapple)
        .count();
    let mut confirmation = Vec::new();
    let mut release = Vec::new();
    let mut release_landing = Vec::new();
    let mut offsets = Vec::new();
    let mut releases_before_apex = 0;
    let mut cadence = Vec::new();
    let mut plain_hold = Vec::new();
    let mut hook_hold = Vec::new();
    let mut anchor_lead = Vec::new();
    let mut hook_positions = Vec::new();
    let mut press_spacing = Vec::new();
    let mut speeds = Vec::new();
    let mut edge_distances = Vec::new();
    let mut jump_to_hook = 0;
    for r in runs {
        let f = &r.frames;
        cadence.extend(
            f.windows(2)
                .filter(|w| w[0].active && w[1].active)
                .map(|w| w[1].t - w[0].t),
        );
        for (i, e) in r.trials.iter().enumerate() {
            if let Some(j) = e.landing {
                if let Some((l, r)) = f[j].support {
                    if l > 217 {
                        edge_distances.push((ROOT_X - l) as f64)
                    }
                    if r < 743 {
                        edge_distances.push((r - ROOT_X) as f64)
                    }
                }
                if e.action == Action::Jump {
                    plain_hold.extend(e.hold);
                }
                if e.action == Action::Grapple
                    && let Some(hold) = e.hold
                {
                    release_landing.push(f[j].t - e.down - hold);
                    let apex = f[e.start.unwrap()..j]
                        .iter()
                        .filter_map(|p| Some((p.face?.1, p.t)))
                        .min_by_key(|p| p.0);
                    if let Some((_, t)) = apex {
                        let delta = e.down + hold - t;
                        if delta < 0. {
                            releases_before_apex += 1;
                        }
                        release.push(delta);
                    }
                }
            }
            if e.action == Action::Grapple {
                if i > 0
                    && r.trials[i - 1].action == Action::Jump
                    && r.trials[i - 1].outcome == "transfer"
                {
                    jump_to_hook += 1;
                    press_spacing.push(e.down - r.trials[i - 1].down);
                }
                hook_hold.extend(e.hold);
                anchor_lead.extend(e.anchor.map(|x| f64::from(x - ROOT_X)));
                confirmation.push(e.origin(f) - e.down);
                hook_positions.extend(e.hook_x(f));
                if let Some(k) = e.start
                    && let (Some(ax), Some((hx, _))) = (f[k].anchor, f[k].hook)
                {
                    offsets.push((ax - hx) as f64);
                }
            }
            speeds.extend(e.speed(f));
        }
    }
    let range = |name: &str, values: &[f64], factor: f64| {
        if !values.is_empty() {
            let q = |a| quantile(values.to_vec(), a).unwrap() * factor;
            println!(
                "{name} n={} min {:.1} median {:.1} max {:.1}",
                values.len(),
                q(0.),
                q(0.5),
                q(1.)
            );
        }
    };
    println!(
        "{} presses, {} ground launches, {attachments} attached hooks ({jump_to_hook} from jumps, {} transfers from hooks), {} unconfirmed",
        events.len(),
        delay(Action::Jump).len(),
        events.iter().filter(|e| e.chain).count(),
        events
            .iter()
            .filter(|e| e.action == Action::Unconfirmed)
            .count()
    );
    println!("Observation intervals ms {}", summary(&cadence, 1000.));
    println!(
        "Press to jump pose ms {}",
        summary(&delay(Action::Jump), 1000.)
    );
    println!(
        "Press to visible hook ms {}",
        summary(&delay(Action::Grapple), 1000.)
    );
    println!(
        "Press to confirmed latch ms {}",
        summary(&confirmation, 1000.)
    );
    range("Jump to second press ms", &press_spacing, 1000.);
    range("Isolated jump hold ms", &plain_hold, 1000.);
    range("Attached hook hold ms", &hook_hold, 1000.);
    range("Hook release to contact ms", &release_landing, 1000.);
    range(
        "Release relative to highest visible face ms",
        &release,
        1000.,
    );
    println!(
        "{releases_before_apex} of {} observed releases before that peak",
        release.len()
    );
    range("Pre-press anchor lead px", &anchor_lead, 1.);
    range("Anchor minus hook x at latch px", &offsets, 1.);
    range("Confirmed hook x px", &hook_positions, 1.);
    range("Speed at forecast px/s", &speeds, 1.);
    range(
        "Visible platform edge distances at contact px",
        &edge_distances,
        1.,
    );
    let feet: Vec<_> = frames()
        .filter(|r| r.grounded())
        .filter_map(|r| Some((r.feet?.0 - ROOT_X).abs() as f64))
        .collect();
    println!(
        "Grounded foot X deviation from {ROOT_X} px {}",
        summary(&feet, 1.)
    );
    let lasers: Vec<_> = frames()
        .filter_map(|r| Some(r.laser_top? as f64 - r.height()?))
        .collect();
    range("Observed feet clearance above laser top px", &lasers, 1.);
    quantile(cadence, 0.95).context("no active frames")
}

pub fn calibrate(options: Options) -> Result<()> {
    ensure!(
        options.first.canonicalize()? != options.second.canonicalize()?,
        "provide two distinct recordings"
    );
    for path in [&options.csv, &options.traces].into_iter().flatten() {
        ensure!(!path.exists(), "{} already exists", path.display());
    }
    ensure!(
        options.csv.is_none() || options.csv != options.traces,
        "specify distinct output files"
    );
    let read = |path: &PathBuf| {
        println!("Observing {}", path.display());
        let run =
            observations::read(path).with_context(|| format!("inspect {}", path.display()))?;
        println!(
            "{} frames, {} Space presses",
            run.frames.len(),
            run.trials.len()
        );
        Ok::<_, anyhow::Error>(run)
    };
    let runs = [read(&options.first)?, read(&options.second)?];
    ensure!(
        runs[0].frames[0].t != runs[1].frames[0].t,
        "identical initial timestamp, provide independent runs"
    );
    let cadence = report_runs(&runs)?;
    let mut rows = Vec::new();
    writeln!(
        &mut rows,
        "run,press_frame,action,outcome,chain,hold_ms,response_ms,reference_frame,landing_frame,anchor_x,hook_x,speed_px_s,predicted_ms,observed_ms,predicted_travel_px,observed_travel_px,landing_feet_y"
    )?;
    let mut traces = Vec::new();
    writeln!(
        &mut traces,
        "run,press_frame,frame,elapsed_ms,predicted_feet_y,observed_feet_y"
    )?;
    let mut errors = Validation::default();
    for i in 0..2 {
        let model = fit(&[&runs[1 - i]])?;
        evaluate(&model, &runs[i], i + 1, &mut rows, &mut traces, &mut errors)?;
    }
    errors.jumps.print("Cross-validated jump");
    errors.grapples.print("Cross-validated hook");
    let jump_margin = errors.jumps.margin(cadence)?;
    let swing_margin = errors.grapples.margin(cadence)?;
    let model = fit(&[&runs[0], &runs[1]])?;
    println!(
        "Pooled fit, gravity {:.2} px/s^2, takeoff {:.2} px/s, peak rise {:.2} px",
        model.gravity,
        model.launch_velocity(),
        model.launch_velocity().powi(2) / (2. * model.gravity)
    );
    println!(
        "Timing allowances in ms, jump {:.1}, hook {:.1}",
        jump_margin * 1000.,
        swing_margin * 1000.
    );
    println!("Fitted model {model:.6?}");
    for (path, data) in [(options.csv, rows), (options.traces, traces)] {
        let Some(path) = path else {
            continue;
        };
        let mut out = BufWriter::new(recording::create_output(&path)?);
        out.write_all(&data)?;
        out.flush()?;
        println!("Saved {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::reference::*;
    use super::*;
    use std::path::Path;

    #[test]
    fn robust_fit_ignores_an_outlier_and_rejects_no_speed_variation() -> Result<()> {
        let points = [(1., 5.), (2., 8.), (3., 11.), (4., 14.), (5., -500.)];
        assert_eq!(line(&points, 0.5)?, [2., 3.]);
        assert!(line(&[(1., 2.), (1., 4.)], 0.01).is_err());
        Ok(())
    }

    #[test]
    fn forecast_uses_fractional_elapsed_time_and_known_contact_limits() {
        let m = CALIBRATED;
        let j = m.predict(None, None).unwrap();
        assert_eq!(m.feet_y(j, 0.), m.floor_y);
        assert!((m.feet_y(j, j.seconds) - m.floor_y).abs() < 1e-6);
        let apex = (m.delay + j.seconds) * 0.5;
        assert!((m.feet_y(j, apex) - 440.).abs() < 1.);
        assert!((m.feet_y(j, apex - 0.11) - m.feet_y(j, apex + 0.11)).abs() < 1e-6);
        assert!(m.predict(None, Some(430.)).is_none());
        assert!(m.predict(Some(0.), Some(430.)).is_none());
        let g = m.predict(Some(740.), Some(430.)).unwrap();
        let fast = m.predict(Some(860.), Some(430.)).unwrap();
        assert!(fast.seconds < g.seconds);
        assert_eq!(m.feet_y(g, g.seconds + 0.05), 589.);
    }

    #[test]
    #[ignore = "replays both complete local recordings on CUDA"]
    fn recorded_physics() -> Result<()> {
        let runs = [
            observations::read(Path::new("recordings/real-01.rush"))?,
            observations::read(Path::new("recordings/real-02.rush"))?,
        ];
        let mut errors = Validation::default();
        for (i, test) in runs.iter().enumerate() {
            let fitted = fit(&[&runs[1 - i]])?;
            evaluate(
                &fitted,
                test,
                i + 1,
                std::io::sink(),
                std::io::sink(),
                &mut errors,
            )?;
        }
        let m = fit(&[&runs[0], &runs[1]])?;
        for (actual, expected) in [
            (m.floor_y, CALIBRATED.floor_y),
            (m.delay, CALIBRATED.delay),
            (m.jump_time, CALIBRATED.jump_time),
            (m.gravity, CALIBRATED.gravity),
            (m.swing_tail, CALIBRATED.swing_tail),
            (m.swing_x, CALIBRATED.swing_x),
        ]
        .into_iter()
        .chain(
            m.swing
                .into_iter()
                .flatten()
                .zip(CALIBRATED.swing.into_iter().flatten()),
        ) {
            assert!(
                (actual - expected).abs() < 1e-5,
                "{actual} differs from profile {expected}"
            );
        }
        assert_eq!(
            (errors.jumps.seconds.len(), errors.grapples.seconds.len()),
            (28, 61)
        );
        assert_eq!(
            (errors.jumps.travel.len(), errors.grapples.travel.len()),
            (19, 43)
        );
        let cadence = report_runs(&runs)?;
        assert_eq!(errors.jumps.margin(cadence)?, JUMP_MARGIN);
        assert_eq!(errors.grapples.margin(cadence)?, SWING_MARGIN);
        assert!(quantile(errors.jumps.travel, 0.95).unwrap() < 12.);
        assert!(quantile(errors.grapples.travel, 0.95).unwrap() < 25.);
        let edge = &runs[1].frames[3376];
        assert!(edge.grounded() && edge.support.unwrap().0 == 281);
        assert_eq!(runs[1].frames[4428].laser_top, Some(553));
        let hook = runs[1].trials.iter().find(|e| e.index == 4912).unwrap();
        assert!(hook.chain);
        assert_eq!(hook.start, Some(4919));
        Ok(())
    }
}
