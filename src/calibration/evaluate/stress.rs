//! A controlled calibration error on real observation sequences. The
//! detector, images and expected heights are never perturbed. Nothing
//! here writes a model, selects a live mode, or changes the normal study.
use super::{
    Arc, Archive, Attempt, BatchLearner, Manifest, Mode, ModelSnapshot, Path, Result, Serialize,
    ensure, fs, load, pass, report, save,
};
use crate::{
    calibration::corpus::Id,
    model::{
        batch::{Change, Family},
        validation::Score,
    },
};

#[derive(Serialize)]
struct Observation {
    id: Id,
    synthetic_bias_px: f64,
    initial_px: f64,
    start_px: f64,
    carried: bool,
    episodes: usize,
    online_mae_px: Option<f64>,
    carried_mae_px: Option<f64>,
    delta_vs_online_px: Option<f64>,
    changed_actions: Vec<usize>,
    changed_stops: usize,
    missing_confirmations: usize,
    update: Change,
}

struct Challenge {
    bias: f64,
    prior: Arc<ModelSnapshot>,
    batch: BatchLearner,
}

impl Challenge {
    fn new(base: &ModelSnapshot, bias: f64) -> Result<Self> {
        let mut prior = base.clone();
        prior.physics.cross_offset += bias;
        prior.validate()?;
        let prior = Arc::new(prior);
        Ok(Self {
            bias,
            batch: BatchLearner::with_family(prior.clone(), Family::Visibility),
            prior,
        })
    }

    fn measure(&mut self, run: &Attempt, archive: &Archive, another: bool) -> Result<Observation> {
        if run.id.run == 1 {
            self.batch = BatchLearner::with_family(self.prior.clone(), Family::Visibility);
        }
        let start = self.batch.snapshot();
        let (actions, _, audit, catches) = pass(run, Some((start.clone(), Mode::Batch)))?;
        let mut active = Score::default();
        for d in &actions {
            active.observe(d);
        }
        let loss = active.loss();
        let carried = start != self.prior;
        let mut changed_actions = vec![];
        let mut changed_stops = 0;
        let mut missing_confirmations = 0;
        // Before any adoption both histories use the exact same snapshot
        // and per-attempt estimator. Always score each later affected run.
        let online_mae_px = if carried {
            let (baseline, _, _, confirmed) = pass(run, Some((self.prior.clone(), Mode::Online)))?;
            let mut online = Score::default();
            for (i, (before, after)) in baseline.iter().zip(&actions).enumerate() {
                online.observe(before);
                if before.action != after.action {
                    changed_actions.push(i);
                }
                changed_stops +=
                    usize::from((before.reason == "stationary") != (after.reason == "stationary"));
            }
            missing_confirmations = confirmed
                .iter()
                .filter(|press| catches.binary_search(press).is_err())
                .count();
            ensure!(
                online.matches(&active),
                "different visibility challenge measurements at {}",
                run.id.name()
            );
            online.loss().marker_mae
        } else {
            loss.marker_mae
        };
        let log = self.batch.record(
            report(run, archive, &audit),
            Mode::Batch,
            another,
            audit.tape,
            || false,
        )?;
        Ok(Observation {
            id: run.id,
            synthetic_bias_px: self.bias,
            initial_px: self.prior.physics.cross_offset,
            start_px: start.physics.cross_offset,
            carried,
            episodes: loss.episodes,
            online_mae_px,
            carried_mae_px: loss.marker_mae,
            delta_vs_online_px: loss.marker_mae.zip(online_mae_px).map(|(a, b)| a - b),
            changed_actions,
            changed_stops,
            missing_confirmations,
            update: log.change,
        })
    }
}

pub(super) fn evaluate(manifest: &Manifest, base: &ModelSnapshot, dir: &Path) -> Result<()> {
    ensure!(
        base.schema >= 3 && base.physics.cross_spread > 0.,
        "visibility stress needs a measured schema 3 marker profile"
    );
    ensure!(!dir.exists(), "choose a new output directory");
    fs::create_dir_all(dir)?;
    // Symmetric perturbations fixed before scoring. A half-spread shift
    // stays inside the fitted overlap envelope in either direction.
    let half = base.physics.cross_spread / 2.;
    let mut studies = [Challenge::new(base, -half)?, Challenge::new(base, half)?];
    let mut runs = vec![];
    for (i, archive) in manifest.archives.iter().enumerate() {
        let mut run = load(archive)?;
        if base.uses_rush_face() {
            run.measure_rush(&archive.id.path())?;
        }
        let another = manifest
            .archives
            .get(i + 1)
            .is_some_and(|a| a.id.session == archive.id.session);
        for study in &mut studies {
            runs.push(study.measure(&run, archive, another)?);
        }
    }
    println!(
        "Visibility sensitivity only: {} historical attempts, {} synthetic conditions, {} accepted updates",
        manifest.archives.len(),
        studies.len(),
        runs.iter()
            .filter(|r| r.update.disposition == "accepted")
            .count()
    );
    save(
        &dir.join("visibility-stress.json"),
        &serde_json::json!({
            "synthetic":true, "profile":base.id(),
            "perturbation":"initial feet-to-marker offset shifted by half the fitted spread in either direction",
            "runs":runs
        }),
    )
}
