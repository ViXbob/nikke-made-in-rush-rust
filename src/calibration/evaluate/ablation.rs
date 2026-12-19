//! Each history starts from the same offline profile and never borrows an
//! accepted change from another mode. The terminal run is scored even
//! though there is no later attempt on which it could act.
use super::{
    Action, Archive, Attempt, BatchLearner, Decision, Metrics, Mode, ModelSnapshot, Path, Result,
    Serialize, guards, pass, report, save,
};
use crate::{
    calibration::corpus::Id,
    model::{
        batch::{Change, Family},
        validation::{Loss, Score},
    },
};
use anyhow::ensure;
use std::{collections::BTreeMap, sync::Arc};

const SINGLE: [Family; 3] = [Family::Timing, Family::Motion, Family::Visibility];

#[derive(Serialize)]
struct Row {
    id: Id,
    split: String,
    mode: String,
    start: String,
    carried: bool,
    matched: bool,
    loss: Loss,
    delta_vs_online: Option<Deltas>,
    changed_actions: Vec<usize>,
    changed_reasons: usize,
    changed_deadlines: usize,
    changed_stops: usize,
    missing_confirmations: usize,
    update: Option<Change>,
}

#[derive(Serialize)]
struct Deltas {
    brier: Option<f64>,
    scroll_quantile: Option<f64>,
    marker_mae: Option<f64>,
}

impl Deltas {
    fn paired(a: &Loss, b: &Loss) -> Self {
        let delta = |x: Option<f64>, y: Option<f64>| x.zip(y).map(|(x, y)| x - y);
        Self {
            brier: delta(a.brier, b.brier),
            scroll_quantile: delta(a.scroll_quantile, b.scroll_quantile),
            marker_mae: delta(a.marker_mae, b.marker_mae),
        }
    }
}

struct Trial {
    row: Row,
    score: Score,
    actions: Vec<(Action, &'static str, Option<f64>)>,
    catches: Vec<usize>,
}

pub(super) struct Study {
    base: Arc<ModelSnapshot>,
    learners: [BatchLearner; 3],
    runs: Vec<Row>,
    current: Vec<Trial>,
}

impl Study {
    pub fn new(base: Arc<ModelSnapshot>) -> Self {
        Self {
            learners: SINGLE.map(|f| BatchLearner::with_family(base.clone(), f)),
            base,
            runs: vec![],
            current: vec![],
        }
    }
    pub fn begin(&mut self, id: Id) {
        if id.run == 1 {
            self.learners = SINGLE.map(|f| BatchLearner::with_family(self.base.clone(), f));
        }
    }
    pub fn record(&mut self, m: &Metrics, decisions: &[Decision], update: Option<&Change>) {
        let mut score = Score::default();
        let mut actions = Vec::with_capacity(decisions.len());
        let mut catches = Vec::new();
        let mut shot = None;
        for (i, d) in decisions.iter().enumerate() {
            score.observe(d);
            actions.push((d.action, d.reason, d.deadline));
            if matches!(d.action, Action::Grapple | Action::Transfer) {
                shot = Some(i);
            }
            if d.evidence.latch
                && let Some(press) = shot.take()
            {
                catches.push(press);
            }
            if d.action == Action::Release {
                shot = None;
            }
        }
        let row = Row {
            id: Id {
                session: m.session,
                run: m.run,
            },
            split: m.split.clone(),
            mode: m.mode.clone(),
            start: m.model.clone(),
            carried: self.base.id() != m.model,
            matched: false,
            loss: score.loss(),
            delta_vs_online: None,
            changed_actions: vec![],
            changed_reasons: 0,
            changed_deadlines: 0,
            changed_stops: 0,
            missing_confirmations: 0,
            update: update.cloned(),
        };
        self.current.push(Trial {
            row,
            score,
            actions,
            catches,
        });
    }
    pub fn isolate(
        &mut self,
        run: &Attempt,
        a: &Archive,
        another: bool,
        cases: &mut guards::Checks,
    ) -> Result<()> {
        for (i, family) in SINGLE.into_iter().enumerate() {
            let learner = &mut self.learners[i];
            let snapshot = learner.snapshot();
            let (decisions, mut metric, audit, _) =
                pass(run, Some((snapshot.clone(), Mode::Batch)))?;
            let log = learner.record(
                report(run, a, &audit),
                Mode::Batch,
                another,
                audit.tape,
                || false,
            )?;
            metric.split = self.current[0].row.split.clone();
            metric.mode = format!("{family:?}");
            metric.model = snapshot.id();
            cases.record(a.id, &metric.mode, &decisions);
            self.record(&metric, &decisions, Some(&log.change));
        }
        let mut trials = std::mem::take(&mut self.current);
        let reference = trials
            .iter()
            .position(|r| r.row.mode == "Online")
            .expect("online pass");
        let mut online = trials.remove(reference);
        online.row.matched = true;
        online.row.delta_vs_online = Some(Deltas::paired(&online.row.loss, &online.row.loss));
        let baseline = online.score.loss();
        self.runs.push(online.row);
        for trial in trials {
            let mut row = trial.row;
            row.matched = online.score.matches(&trial.score);
            row.delta_vs_online = row.matched.then(|| Deltas::paired(&row.loss, &baseline));
            row.missing_confirmations = online
                .catches
                .iter()
                .filter(|i| trial.catches.binary_search(i).is_err())
                .count();
            for (i, (a, b)) in online.actions.iter().zip(&trial.actions).enumerate() {
                if a.0 != b.0 {
                    row.changed_actions.push(i);
                }
                row.changed_reasons += usize::from(a.1 != b.1);
                row.changed_stops += usize::from((a.1 == "stationary") != (b.1 == "stationary"));
                row.changed_deadlines += usize::from(a.2 != b.2);
            }
            self.runs.push(row);
        }
        Ok(())
    }
    pub fn finish(self, output: &Path, strict: bool) -> Result<()> {
        save(&output.join("ablations.json"), &self.runs)?;
        let mut groups = BTreeMap::<(u32, &str), Vec<&Row>>::new();
        for row in &self.runs {
            // An attempt with no predecessor has zero opportunity for
            // carryover. Keep it in the per-run diagnostics only.
            if row.id.run > 1 {
                groups
                    .entry((row.id.session, &row.mode))
                    .or_default()
                    .push(row);
            }
        }
        let mut out = vec![];
        for ((session, mode), rows) in groups {
            let weighted = |pair: fn(&Loss) -> (usize, Option<f64>),
                            contrast: fn(&Deltas) -> Option<f64>| {
                let mut n = 0;
                let mut sum = 0.;
                let mut change = 0.;
                for row in &rows {
                    if let Some(delta) = row.delta_vs_online.as_ref().and_then(contrast)
                        && let (count, Some(loss)) = pair(&row.loss)
                    {
                        sum += count as f64 * loss;
                        change += count as f64 * delta;
                        n += count;
                    }
                }
                serde_json::json!({"n":n,"loss":(n>0).then(|| sum/n as f64),"delta_vs_online":(n>0).then(||change/n as f64)})
            };
            out.push(serde_json::json!({
                "session":session,"mode":mode,"split":rows[0].split,
                "later_attempts":rows.len(),"matched":rows.iter().filter(|r|r.matched).count(),
                "using_carried_snapshot":rows.iter().filter(|r|r.carried).count(),
                "changed_actions_vs_online":rows.iter().map(|r|r.changed_actions.len()).sum::<usize>(),
                "timing_brier":weighted(|v| (v.forecasts,v.brier),|d|d.brier),
                "scroll_quantile":weighted(|v| (v.steps,v.scroll_quantile),|d|d.scroll_quantile),
                "marker_mae":weighted(|v| (v.episodes,v.marker_mae),|d|d.marker_mae)
            }));
        }
        save(&output.join("ablation-groups.json"), &out)?;
        if strict {
            ensure!(
                self.runs
                    .iter()
                    .filter(|r| r.mode != "Frozen")
                    .all(|r| r.missing_confirmations == 0 && r.changed_stops == 0),
                "a carryover policy displaced an online-only catch or stop; review ablations.json"
            );
        }
        Ok(())
    }
}
