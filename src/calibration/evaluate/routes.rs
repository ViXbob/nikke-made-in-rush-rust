//! Matched first actions under a common forecast. Only the first divergence
//! has a common causal prefix. Never add hypothetical contacts or coins
//! over adjacent frames to produce a new run outcome.
use super::{Action, Decision, Path, Result, Serialize, Write, csv};
use crate::calibration::corpus::Id;
use std::fs::File;
use std::io::BufWriter;

type Rows = BufWriter<File>;
pub(super) fn output(dir: &Path) -> Result<Rows> {
    csv(
        dir,
        "routes.csv",
        "session,run,mode,frame,observed_us,common_prefix,reference,candidate,immediate,choice,paired,fatal_delta,hp_delta,unresolved_delta,surviving_coin_points_delta",
    )
}

#[derive(Default, Serialize)]
pub(super) struct Review {
    pub comparisons: usize,
    pub paired_changes: usize,
    pub abstained_changes: usize,
    pub first: Option<Contrast>,
}

#[derive(Default, Serialize)]
pub(super) struct Contrast {
    frame: usize,
    fatal_delta: f64,
    expected_hp_loss_delta: f64,
    unresolved_delta: f64,
    surviving_coin_points_delta: f64,
}

impl Review {
    pub(super) fn observe(
        &mut self,
        out: &mut Rows,
        (id, mode): (Id, &str),
        (frame, observed): (usize, u64),
        before: &Decision,
        after: &Decision,
    ) -> Result<()> {
        let r = after.comparison.rank;
        self.comparisons += usize::from(r.evaluated);
        if before.action == after.action {
            return Ok(());
        }
        let first = self.paired_changes + self.abstained_changes == 0;
        let option = |a| {
            let immediate = r.immediate?;
            if !r.evaluated {
                return None;
            }
            if a == immediate {
                Some(r.options[0])
            } else if a
                == (if immediate == Action::Release {
                    Action::Hold
                } else {
                    Action::Wait
                })
            {
                Some(r.options[1])
            } else {
                None
            }
        };
        write!(
            out,
            "{},{},{mode},{frame},{observed},{first},{:?},{:?},{:?},{},",
            id.session, id.run, before.action, after.action, r.immediate, r.choice
        )?;
        if let Some((a, b)) = option(before.action).zip(option(after.action)) {
            let change = Contrast {
                frame,
                fatal_delta: b.fatal - a.fatal,
                expected_hp_loss_delta: b.damage - a.damage,
                unresolved_delta: b.unresolved - a.unresolved,
                surviving_coin_points_delta: b.reward - a.reward,
            };
            writeln!(
                out,
                "true,{},{},{},{}",
                change.fatal_delta,
                change.expected_hp_loss_delta,
                change.unresolved_delta,
                change.surviving_coin_points_delta
            )?;
            self.paired_changes += 1;
            if first {
                self.first = Some(change);
            }
        } else {
            self.abstained_changes += 1;
            writeln!(out, "false,,,,")?;
        }
        Ok(())
    }
}
