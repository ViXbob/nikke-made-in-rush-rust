//! An offline challenger for the primary objective. The shipped controller
//! and its action history stay independent. Compare on the same snapshots.
use super::{
    Arc, Attempt, Balance, Decision, Metrics, Mode, ModelSnapshot, Path, Player, Policy, Result,
    Serialize, Write, csv, ensure, routes, save,
};
use std::{fs::File, io::BufWriter};

pub(super) struct Comparison {
    changes: BufWriter<File>,
    rows: Vec<Row>,
}
#[derive(Serialize)]
struct Row {
    session: u32,
    run: u32,
    frames: usize,
    baseline_confirmations: usize,
    candidate_confirmations: usize,
    changed_presses: usize,
    changed_releases: usize,
    displaced_confirmations: usize,
    changed_stops: usize,
    first_change: Option<usize>,
    contrast: routes::Review,
}
impl Comparison {
    pub fn new(out: &Path) -> Result<Self> {
        Ok(Self {
            changes: csv(
                out,
                "objective-actions.csv",
                "session,run,mode,frame,observed_us,common_prefix,reference,candidate,immediate,choice,paired,fatal_delta,hp_delta,unresolved_delta,surviving_coin_points_delta",
            )?,
            rows: vec![],
        })
    }
    pub fn measure(
        &mut self,
        run: &Attempt,
        model: Arc<ModelSnapshot>,
        baseline: &[Decision],
        confirmed: &[usize],
    ) -> Result<()> {
        let mut p = Player::new(Policy::predictive(true), Some((model, Mode::Online)));
        p.active.review_primary_points();
        let mut balance = Balance::default();
        let mut metric = Metrics::default();
        let mut row = Row {
            session: run.id.session,
            run: run.id.run,
            frames: run.inputs.len(),
            baseline_confirmations: confirmed.len(),
            candidate_confirmations: 0,
            changed_presses: 0,
            changed_releases: 0,
            displaced_confirmations: 0,
            changed_stops: 0,
            first_change: None,
            contrast: routes::Review::default(),
        };
        for (i, (f, before)) in run.inputs.iter().zip(baseline).enumerate() {
            let d = p
                .active
                .step_with_face(&f.scene, f.capture, f.observed, f.focus, f.rush_face);
            balance.check(i, &d, f.observed, &mut metric)?;
            if (d.reason == "stationary") != (before.reason == "stationary") {
                row.changed_stops += 1;
            }
            if before.action != d.action {
                row.first_change.get_or_insert(i);
                row.changed_presses += usize::from(before.action.press() || d.action.press());
                row.changed_releases += usize::from(
                    before.action == super::Action::Release || d.action == super::Action::Release,
                );
            }
            row.contrast.observe(
                &mut self.changes,
                (run.id, "primary"),
                (i, f.observed),
                before,
                &d,
            )?;
        }
        ensure!(balance.down.is_none(), "unbalanced challenger at EOF");
        row.candidate_confirmations = balance.catches.len();
        row.displaced_confirmations = confirmed
            .iter()
            .filter(|i| balance.catches.binary_search(i).is_err())
            .count();
        self.rows.push(row);
        Ok(())
    }
    pub fn finish(mut self, out: &Path) -> Result<()> {
        self.changes.flush()?;
        save(&out.join("objective.json"), &self.rows)
    }
}
