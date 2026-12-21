//! Independent, causal trajectories for each policy. Recorded edges
//! are used by the importer and scorer only.
use super::{
    corpus::{Archive, Attempt, Manifest, load},
    fit::{quantile, save},
};
use crate::control::{Action, Decision, Policy, learning::Player};
use crate::model::{
    Mode, ModelSnapshot,
    batch::{AttemptLog, AttemptReport, Audit, BatchLearner},
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
mod ablation;
mod guards;
mod objective;
mod routes;
mod stress;

#[derive(Args)]
pub struct Evaluate {
    #[arg(long)]
    manifest: PathBuf,
    #[arg(long)]
    model: Option<PathBuf>,
    /// Evaluate the Phase 6 collection policy against the selected incumbent.
    #[arg(long)]
    phase6: bool,
    /// Optional previous Phase 5.6 profile. Compare the same mode and
    /// replay both batch histories independently. Defaults to Phase 5.5.
    #[arg(long)]
    incumbent: Option<PathBuf>,
    /// New report directory. Leave existing validation records intact.
    #[arg(long)]
    output: PathBuf,
    /// Exit unsuccessfully on any lost or displaced baseline confirmation or changed stationary stop.
    #[arg(long)]
    strict: bool,
    /// Compare independent timing, motion and visibility learners with
    /// online-only control on each subsequent whole attempt (schema 3).
    #[arg(long)]
    ablations: bool,
    /// Separate sensitivity study. Perturb copies of the initial marker
    /// calibration and replay the visibility learner on the original observations.
    #[arg(long, conflicts_with_all = ["ablations", "strict", "incumbent"])]
    visibility_stress: bool,
}
#[derive(Args)]
pub struct Reproduce {
    #[arg(long)]
    manifest: Option<PathBuf>,
    /// Evaluation journal (with --manifest) or a recorded Phase 5.6 session directory.
    #[arg(long)]
    journal: PathBuf,
    /// Replay just this session and attempt from its saved starting snapshot.
    #[arg(long, requires = "run")]
    session: Option<u32>,
    #[arg(long, requires = "session")]
    run: Option<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: super::corpus::Id,
    source: String,
    log: AttemptLog,
}

#[derive(Default, Serialize)]
struct Metrics {
    session: u32,
    run: u32,
    mode: String,
    split: String,
    frames: usize,
    objects: usize,
    presses: usize,
    shots: usize,
    collection_shots: usize,
    expected_coin_points: f64,
    expected_prop_value: f64,
    latches: usize,
    early_releases: usize,
    tap_pose_losses: usize,
    rush_releases: usize,
    ending_releases: usize,
    censored_shots: usize,
    changed_actions: usize,
    displaced_presses: usize,
    displaced_catches: usize,
    missing_confirmations: usize,
    changed_releases: usize,
    confirmed_pose_losses: usize,
    update_us: u64,
    ambiguous_targets: usize,
    ranked: usize,
    first_difference: Option<usize>,
    changed_stops: usize,
    timing_samples: usize,
    brier: f64,
    policy_p99_us: f64,
    selected_rescues: usize,
    unknown_coasts: usize,
    marker_holds: usize,
    model: String,
    change: String,
    routes: routes::Review,
}
#[derive(Default)]
struct Balance {
    down: Option<u64>,
    shot: Option<usize>,
    catches: Vec<usize>,
    jump: bool,
}
impl Balance {
    fn check(&mut self, i: usize, d: &Decision, now: u64, stats: &mut Metrics) -> Result<()> {
        if d.action.press() {
            ensure!(self.down.replace(now).is_none(), "double press at {i}");
            stats.presses += 1;
            self.jump = d.action == Action::Jump;
            if d.action == Action::Collect {
                let reward = d
                    .comparison
                    .collection
                    .context("unpriced collection shot")?;
                stats.collection_shots += 1;
                stats.expected_coin_points += reward.coins;
                stats.expected_prop_value += reward.props;
            } else if d.action != Action::Jump {
                self.shot = Some(i);
                stats.shots += 1;
            }
        }
        if d.evidence.latch
            && let Some(j) = self.shot.take()
        {
            self.catches.push(j);
            stats.latches += 1;
        }
        if d.action == Action::Release {
            let start = self.down.take().context("release without an owned key")?;
            ensure!(
                now - start
                    <= (if self.jump { 100_000 } else { 820_000 }) + crate::control::STALE_US,
                "unbounded hold at {i}"
            );
            self.shot = None;
        }
        if d.evidence.learned.is_some() && d.action == Action::Hold && d.flight.latched.is_some() {
            ensure!(
                d.deadline.is_some_and(|deadline| d.frame.t < deadline),
                "held a confirmed swing beyond the deadline at {i}"
            );
        }
        ensure!(
            self.down.is_some() == d.action.down(),
            "unbalanced transition at {i}"
        );
        stats.ambiguous_targets += usize::from(d.evidence.ambiguous);
        stats.ranked += usize::from(d.comparison.rank.ranked);
        if d.comparison.gap.selected {
            stats.selected_rescues += 1;
        }
        if d.comparison.gap.reason == "unverified-coast" {
            stats.unknown_coasts += 1;
        }
        if matches!(d.reason, "healing-swing" | "healing-grace") {
            stats.marker_holds += 1;
        }
        Ok(())
    }
}

// Label only after a full pass. Neither raw HP zero nor the current
// reason alone establishes game over. Keep safety checks in Balance.
fn releases(run: &Attempt, ds: &[Decision], stats: &mut Metrics) {
    let labels = super::transition::labels(run, ds);
    let mut press = None;
    let mut confirmed = false;
    for (d, context) in ds.iter().zip(labels) {
        if d.action.press() {
            press = Some(d.action);
            confirmed = false;
        }
        if d.action != Action::Release {
            confirmed |= d.evidence.latch;
            continue;
        }
        let shot = matches!(press.take(), Some(Action::Grapple | Action::Transfer));
        if !matches!(d.reason, "lost-player" | "rush-transition" | "empty-gauge") {
            continue;
        }
        if context.ending || context.rush_entry {
            stats.ending_releases += usize::from(context.ending);
            stats.rush_releases += usize::from(context.rush_entry);
            stats.censored_shots += usize::from(shot && !confirmed);
        } else if shot {
            stats.early_releases += 1;
            stats.confirmed_pose_losses += usize::from(confirmed);
        } else {
            stats.tap_pose_losses += 1;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/releases.rs"]
mod release_tests;

// Use identical eligible measurement histories to compare timing models.
// This comparison never substitutes a recorded action for a proposal.
fn score_timing(decisions: &[Decision], stats: &mut Metrics) {
    let mut predictions = 0;
    let mut previous = None;
    let mut loss = 0.;
    for d in decisions {
        let e = d.evidence;
        let progress = e
            .progress
            .filter(|_| !e.ambiguous && d.frame.active && d.frame.motion.speed.is_some());
        if let Some((p, rush)) = previous.take()
            && let Some(observation) = progress
            && rush == d.rush
        {
            let dist: [f64; 4] = p;
            predictions += 1;
            loss += dist
                .iter()
                .enumerate()
                .map(|(j, p)| (p - f64::from(j == observation as usize)).powi(2))
                .sum::<f64>();
        }
        if progress.is_some() && d.reason != "stationary" {
            previous = Some((e.learned.map_or(e.cadence, |m| m.cadence), d.rush));
        }
    }
    stats.brier = loss / (predictions as f64).max(1.);
    stats.timing_samples = predictions;
}

fn grouped(stats: &[Metrics], output: &Path) -> Result<()> {
    let mut groups = vec![];
    for split in ["training", "development", "validation", "regression"] {
        for mode in ["Phase55", "Frozen", "Online", "Batch"] {
            let rows = stats
                .iter()
                .filter(|r| r.mode == mode && r.split == split)
                .collect::<Vec<_>>();
            if rows.is_empty() {
                continue;
            }
            let mut sessions = std::collections::BTreeMap::<u32, Vec<f64>>::new();
            let mut count = 0;
            let mut sum = 0.;
            for r in &rows {
                count += r.timing_samples;
                sum += r.brier * r.timing_samples as f64;
                sessions.entry(r.session).or_default().push(r.brier);
            }
            // Sampling intervals are correlated within an attempt.
            // Report between-attempt dispersion and the range of
            // session means rather than a per-frame confidence claim.
            let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
            let session_means = sessions.values().map(|a| avg(a)).collect::<Vec<_>>();
            let per_run = rows.iter().map(|r| r.brier).collect::<Vec<_>>();
            let mean = avg(&per_run);
            let half = (per_run.len() > 1).then(|| {
                1.96 * (per_run.iter().map(|x| (x - mean).powi(2)).sum::<f64>()
                    / (per_run.len() * (per_run.len() - 1)) as f64)
                    .sqrt()
            });
            groups.push(
                serde_json::json!({"split":split,"mode":mode,"runs":rows.len(),"observations":count,
                "brier":sum/count.max(1) as f64,"run_mean":mean,"run_half_width_95_approx":half,
                "session_means":session_means,"sessions":sessions.keys().collect::<Vec<_>>(),
                "latches":rows.iter().map(|r|r.latches).sum::<usize>(),
                "confirmed_pose_losses":rows.iter().map(|r|r.confirmed_pose_losses).sum::<usize>(),
                "tap_pose_losses":rows.iter().map(|r|r.tap_pose_losses).sum::<usize>(),
                "rush_releases":rows.iter().map(|r|r.rush_releases).sum::<usize>(),
                "ending_releases":rows.iter().map(|r|r.ending_releases).sum::<usize>(),
                "censored_shots":rows.iter().map(|r|r.censored_shots).sum::<usize>(),
                "unknown_coasts":rows.iter().map(|r|r.unknown_coasts).sum::<usize>()}),
            );
        }
    }
    save(&output.join("groups.json"), &groups)
}

fn pass(
    run: &Attempt,
    model: Option<(Arc<ModelSnapshot>, Mode)>,
) -> Result<(Vec<Decision>, Metrics, Audit, Vec<usize>)> {
    let model_mode = matches!(
        model.as_ref().map(|v| v.1),
        Some(Mode::Batch | Mode::Shadow)
    );
    let mut p = Player::new(Policy::predictive(true), model);
    let mut balance = Balance::default();
    let mut metrics = Metrics {
        session: run.id.session,
        run: run.id.run,
        frames: run.inputs.len(),
        ..Metrics::default()
    };
    let mut times = Vec::with_capacity(run.inputs.len());
    let mut out = Vec::with_capacity(run.inputs.len());
    let mut audit = Audit::default();
    for (i, f) in run.inputs.iter().enumerate() {
        let start = Instant::now();
        let (active, shadow) =
            p.step_with_face(&f.scene, f.capture, f.observed, f.focus, f.rush_face);
        let d = shadow.unwrap_or(active);
        let elapsed = start.elapsed();
        if run.armed[i] {
            times.push(elapsed.as_secs_f64() * 1e6);
        }
        metrics.objects += f.scene.objects().len();
        balance.check(i, &d, f.observed, &mut metrics)?;
        audit.push(i, f.capture, f.observed, &d)?;
        if model_mode {
            audit
                .tape
                .push(&f.scene, f.capture, f.observed, f.focus, d.rush_face);
        }

        out.push(d);
    }
    ensure!(balance.down.is_none(), "held input at EOF");
    if !times.is_empty() {
        metrics.policy_p99_us = quantile(&times, 0.99);
    }
    score_timing(&out, &mut metrics);
    releases(run, &out, &mut metrics);
    Ok((out, metrics, audit, balance.catches))
}

fn report(run: &Attempt, a: &Archive, audit: &Audit) -> AttemptReport {
    AttemptReport {
        attempt: run.id.run,
        score: run.score,
        stop: a.stop.clone(),
        key_up: a.balanced,
        complete: true,
        frames_blake3: audit.digest(),
        summary: audit.summary.clone(),
    }
}

fn csv(dir: &Path, name: &str, header: &str) -> Result<BufWriter<fs::File>> {
    let mut out = BufWriter::new(crate::recording::create_output(&dir.join(name))?);
    writeln!(out, "{header}")?;
    Ok(out)
}

fn builtin_or_load(path: Option<PathBuf>) -> Result<Arc<ModelSnapshot>> {
    crate::model::Options {
        phase56: Some(Mode::Frozen),
        phase6: None,
        model: path,
    }
    .load()?
    .context("model missing")
}

pub fn evaluate(opts: Evaluate) -> Result<()> {
    let m = Manifest::read(&opts.manifest)?;
    let mut base = builtin_or_load(opts.model)?;
    if opts.phase6 {
        Arc::make_mut(&mut base).enable_collection()?;
    }
    if opts.visibility_stress {
        return stress::evaluate(&m, &base, &opts.output);
    }
    ensure!(
        !opts.ablations || base.schema >= 3,
        "ablations need a schema 3 model"
    );
    let incumbent = opts
        .incumbent
        .map(|p| builtin_or_load(Some(p)))
        .transpose()?;
    let output = &opts.output;
    ensure!(!output.exists(), "choose a new output directory");
    fs::create_dir_all(output)?;
    save(
        &output.join("baseline.json"),
        &serde_json::json!({
            "candidate":base.id(),"reference":incumbent.as_ref().map_or_else(||"phase55".to_owned(),|m|m.id())
        }),
    )?;
    let mut changes = csv(
        output,
        "changes.csv",
        "session,run,mode,frame,capture_us,observed_us,incumbent,reason,candidate,new_reason,confirmed_press",
    )?;
    let mut cases = csv(
        output,
        "events.csv",
        "session,run,mode,frame,action,reason,hook,latch,hook_x,anchor,face_y,feet_y,deadline_us,progress,coast,choice,now_core,wait_core,now_possible,wait_possible,model,reference,rank,now_value,wait_value,uncertainty,short",
    )?;
    let mut stats = Vec::new();
    let mut ablations = opts.ablations.then(|| ablation::Study::new(base.clone()));
    let mut guards = guards::Checks::default();
    let mut routes = routes::output(output)?;
    let mut primary = opts
        .ablations
        .then(|| objective::Comparison::new(output))
        .transpose()?;
    let mut journal = vec![];
    let mut batch = BatchLearner::new(base.clone());
    let mut prior_batch = None;
    for (index, a) in m.archives.iter().enumerate() {
        if a.id.run == 1 {
            batch = BatchLearner::new(base.clone());
            prior_batch = incumbent.clone().map(BatchLearner::new);
        }
        let mut run = load(a).with_context(|| a.id.name())?;
        if base.uses_rush_face() || incumbent.as_ref().is_some_and(|s| s.uses_rush_face()) {
            run.measure_rush(&a.id.path())?;
        }
        if let Some(study) = &mut ablations {
            study.begin(a.id);
        }
        let (phase55, mut metric, _, phase55_caught) = pass(&run, None)?;
        let another = m
            .archives
            .get(index + 1)
            .is_some_and(|n| n.id.session == a.id.session);
        let split = if a.id.session <= base.train_through {
            "training"
        } else if a.id.session <= base.development_through {
            "development"
        } else if a.id.session >= 33 {
            "regression"
        } else {
            "validation"
        };
        metric.mode = "Phase55".into();
        metric.split = split.into();
        stats.push(metric);
        for mode in [Mode::Frozen, Mode::Online, Mode::Batch] {
            let prior;
            let (reference, caught) = if let (Some(model), Some(learner)) =
                (&incumbent, &mut prior_batch)
            {
                let pin = if mode == Mode::Batch {
                    learner.snapshot()
                } else {
                    model.clone()
                };
                let (actions, _, audit, confirmed) = pass(&run, Some((pin, mode)))?;
                if mode == Mode::Batch {
                    learner.record(report(&run, a, &audit), mode, another, audit.tape, || false)?;
                }
                prior = (actions, confirmed);
                (&prior.0, &prior.1)
            } else {
                (&phase55, &phase55_caught)
            };
            let snapshot = if mode == Mode::Batch {
                batch.snapshot()
            } else {
                base.clone()
            };
            let (decisions, mut metric, audit, new_catches) =
                pass(&run, Some((snapshot.clone(), mode)))?;
            if mode == Mode::Online
                && let Some(candidate) = &mut primary
            {
                candidate.measure(&run, snapshot.clone(), &decisions, &new_catches)?;
            }
            metric.missing_confirmations = caught
                .iter()
                .filter(|k| new_catches.binary_search(k).is_err())
                .count();
            metric.mode = format!("{mode:?}");
            metric.split = split.into();
            metric.model = snapshot.id();
            if base.schema >= 3 {
                guards.record(a.id, &metric.mode, &decisions);
            }
            for (i, (before, after)) in reference.iter().zip(&decisions).enumerate() {
                let src = &run.inputs[i];
                let key = caught.binary_search(&i).is_ok();
                if base.schema >= 3 {
                    metric.routes.observe(
                        &mut routes,
                        (a.id, &metric.mode),
                        (i, src.observed),
                        before,
                        after,
                    )?;
                }
                if before.action != after.action {
                    metric.changed_actions += 1;
                    metric.first_difference.get_or_insert(i);
                    metric.displaced_presses += usize::from(before.action.press());
                    metric.displaced_catches += usize::from(key);
                    metric.changed_releases += usize::from(before.action == Action::Release);
                    writeln!(
                        changes,
                        "{},{},{mode:?},{i},{},{},{:?},{},{:?},{},{key}",
                        a.id.session,
                        a.id.run,
                        src.capture,
                        src.observed,
                        before.action,
                        before.reason,
                        after.action,
                        after.reason
                    )?;
                }
                metric.changed_stops +=
                    usize::from((before.reason == "stationary") != (after.reason == "stationary"));
                if before.action != after.action
                    || after.action.press()
                    || after.action == Action::Release
                    || after.evidence.latch
                    || !after.comparison.gap.reason.is_empty()
                    || a.id.session >= 33
                {
                    let f = after.frame;
                    let g = after.comparison.gap;
                    writeln!(
                        cases,
                        "{},{},{mode:?},{i},{:?},{},{:?},{},{},{},{},{},{},{},{:?},{},{:.4},{:.4},{:.4},{:.4},{},{},{},{:.4},{:.4},{:.4},{}",
                        a.id.session,
                        a.id.run,
                        after.action,
                        after.reason,
                        after.evidence.hook,
                        after.evidence.latch,
                        f.hook.map_or(0, |p| p.0),
                        after.anchor.unwrap_or(0),
                        f.face.map_or(0, |p| p.1),
                        f.feet.map_or(0, |p| p.1),
                        after.deadline.map_or(0, |t| (t * 1e6).round() as u64),
                        after
                            .evidence
                            .progress
                            .map(|p| p.to_string())
                            .unwrap_or_default(),
                        g.coast,
                        g.reason,
                        g.now.core,
                        g.wait.core,
                        g.now.possible,
                        g.wait.possible,
                        metric.model,
                        after.comparison.rank.reference.unwrap_or(""),
                        after.comparison.rank.choice,
                        after.comparison.rank.now,
                        after.comparison.rank.wait,
                        after.comparison.rank.uncertainty,
                        g.short
                    )?;
                }
            }
            if mode == Mode::Batch {
                let update = Instant::now();
                let log =
                    batch.record(report(&run, a, &audit), mode, another, audit.tape, || false)?;
                metric.update_us = update.elapsed().as_micros() as u64;
                metric.change = log.change.disposition.clone();
                if let Some(study) = &mut ablations {
                    study.record(&metric, &decisions, Some(&log.change));
                    study.isolate(&run, a, another, &mut guards)?;
                }
                journal.push(Entry {
                    id: a.id,
                    source: a.archive_blake3.clone(),
                    log,
                });
            } else if let Some(study) = &mut ablations {
                study.record(&metric, &decisions, None);
            }
            stats.push(metric);
        }
    }
    changes.flush()?;
    cases.flush()?;
    routes.flush()?;
    if let Some(candidate) = primary {
        candidate.finish(output)?;
    }
    save(&output.join("protected-cases.json"), &guards)?;
    save(&output.join("journal.json"), &journal)?;
    save(&output.join("metrics.json"), &stats)?;
    grouped(&stats, output)?;
    if let Some(study) = ablations {
        study.finish(output, opts.strict)?;
    }
    for mode in ["Phase55", "Frozen", "Online", "Batch"] {
        let group = stats.iter().filter(|m| m.mode == mode);
        println!(
            "{mode} {} attempts {} frames {} changes {} displaced presses {} displaced catches {} stop differences, {:.2} us worst run p99",
            group.clone().count(),
            group.clone().map(|m| m.frames).sum::<usize>(),
            group.clone().map(|m| m.changed_actions).sum::<usize>(),
            group.clone().map(|m| m.displaced_presses).sum::<usize>(),
            group.clone().map(|m| m.displaced_catches).sum::<usize>(),
            group.clone().map(|m| m.changed_stops).sum::<usize>(),
            group.map(|m| m.policy_p99_us).fold(0., f64::max)
        );
    }
    if opts.strict {
        ensure!(
            guards.failed() == 0,
            "failed independent gameplay cases; review protected-cases.json"
        );
        ensure!(
            stats.iter().all(|s| s.displaced_catches == 0
                && s.missing_confirmations == 0
                && s.changed_stops == 0),
            "regression in a previously confirmed shot or safety stop; review changes.csv"
        );
    }
    Ok(())
}

pub fn reproduce(opts: Reproduce) -> Result<()> {
    if opts.journal.is_dir() {
        ensure!(
            opts.manifest.is_none() && opts.session.is_none(),
            "use a session directory on its own"
        );
        return reproduce_live(&opts.journal);
    }
    let source = Manifest::read(
        opts.manifest
            .as_deref()
            .context("an evaluation journal requires --manifest")?,
    )?;
    let entries: Vec<Entry> = serde_json::from_slice(&fs::read(&opts.journal)?)?;
    ensure!(entries.len() == source.archives.len(), "incomplete journal");
    let mut active = None;
    let mut count = 0;
    for (i, (a, item)) in source.archives.iter().zip(entries).enumerate() {
        let log = item.log;
        ensure!(
            a.id == item.id && a.archive_blake3 == item.source && log.mode == Mode::Batch,
            "journal order or source mismatch"
        );
        log.start.validate()?;
        if a.id.run == 1 {
            active = Some(BatchLearner::new(Arc::new(log.start.clone())));
        }
        let batch = active.as_mut().context("session did not start at run 1")?;
        if opts.session.is_some()
            && (Some(a.id.session) != opts.session || Some(a.id.run) != opts.run)
        {
            continue;
        }
        let m = if opts.session.is_some() {
            Arc::new(log.start.clone())
        } else {
            batch.snapshot()
        };
        ensure!(
            m.id() == log.start.id() && m.id() == log.change.parent,
            "starting snapshot mismatch"
        );
        let mut run = load(a)?;
        if m.uses_rush_face() {
            run.measure_rush(&a.id.path())?;
        }
        let (_, _, audit, _) = pass(&run, Some((m, Mode::Batch)))?;
        let current = report(&run, a, &audit);
        ensure!(
            current == log.report,
            "{} decisions, clocks, or learning events differ",
            a.id.name()
        );
        if opts.session.is_none() {
            let next = source
                .archives
                .get(i + 1)
                .is_some_and(|n| n.id.session == a.id.session);
            ensure!(
                batch.record(current, Mode::Batch, next, audit.tape, || false)? == log,
                "{} snapshot or rollback differs",
                a.id.name()
            );
        }
        count += 1;
    }
    ensure!(count > 0, "requested attempt absent");
    println!("Exactly reproduced {count} attempts");
    Ok(())
}

pub(crate) fn reproduce_live(dir: &Path) -> Result<()> {
    let scores = fs::read_to_string(dir.join("runs.csv"))?;
    let count = scores.lines().skip(1).count();
    ensure!(
        (1..=crate::session::MAX_ATTEMPTS as usize).contains(&count),
        "incomplete or oversized session"
    );
    let mut learner = None;
    let mut mode = None;
    for (index, line) in scores.lines().skip(1).enumerate() {
        let n = index as u32 + 1;
        ensure!(
            line.split(',')
                .next()
                .context("missing attempt")?
                .parse::<u32>()?
                == n,
            "unordered attempts"
        );
        let path = dir.join(format!("run-{n:02}"));
        let log: AttemptLog = serde_json::from_slice(&fs::read(path.join("attempt.json"))?)?;
        let pin = ModelSnapshot::parse(&fs::read(path.join("snapshot.json"))?)?;
        ensure!(
            pin == log.start && log.report.attempt == n && mode.is_none_or(|v| v == log.mode),
            "inconsistent attempt identity"
        );
        mode = Some(log.mode);
        let batch = learner.get_or_insert_with(|| BatchLearner::new(Arc::new(pin.clone())));
        ensure!(*batch.snapshot() == pin, "changed starting model");
        let (mut run, archive) = super::corpus::saved(dir, n)?;
        if pin.uses_rush_face() {
            run.measure_rush(&path)?;
        }
        let (_, _, audit, _) = pass(&run, Some((batch.snapshot(), log.mode)))?;
        let actual = report(&run, &archive, &audit);
        ensure!(
            actual == log.report,
            "decision or event mismatch in attempt {n}"
        );
        if index + 1 < count {
            ensure!(
                log.another && actual.eligible(),
                "continued beyond an unverified result"
            );
        }
        ensure!(
            batch.record(actual, log.mode, log.another, audit.tape, || false)? == log,
            "update mismatch in attempt {n}"
        );
    }
    println!("Reproduced {count} recorded attempts and their model snapshots");
    Ok(())
}
