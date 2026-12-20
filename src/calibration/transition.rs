//! Offline labels. Only this layer may look past a release to verify a
//! terminal interruption. The player does not consume these outcomes.
use super::corpus::Attempt;
use crate::control::{Decision, STALE_US, fresh, gauge::Gauge};

#[derive(Clone, Copy, Default)]
pub(super) struct Label {
    pub hp: Option<i32>,
    pub rush_entry: bool,
    pub ending: bool,
    pub active: bool,
}

pub(super) fn labels(run: &Attempt, ds: &[Decision]) -> Vec<Label> {
    let mut gauge = Gauge::default();
    let mut labels = Vec::with_capacity(run.inputs.len());
    for (i, (input, d)) in run.inputs.iter().zip(ds).enumerate() {
        let s = &input.scene;
        let active = run.armed[i]
            && input.focus
            && d.frame.active
            && s.total_score < 0
            && s.overflow == 0
            && fresh(input.capture, input.observed);
        if !active {
            gauge = Gauge::default();
            labels.push(Label::default());
            continue;
        }
        if let Some(last) = i.checked_sub(1).map(|j| &run.inputs[j])
            && !(1..=STALE_US).contains(&input.observed.saturating_sub(last.observed))
        {
            gauge = Gauge::default();
        }
        let hp = gauge.observe(s);
        labels.push(Label {
            hp,
            rush_entry: gauge.entering(),
            active,
            ending: false,
        });
    }
    // HP can round to zero well before game over. Require a verified
    // stationary result and a terminal suffix with no restored pose.
    if run.verified
        && let Some(end) = labels.iter().rposition(|l| l.active)
    {
        for (label, d) in labels[..=end].iter_mut().zip(ds).rev() {
            if !label.active
                || label.hp != Some(0)
                || (d.frame.face.is_some() && d.frame.feet.is_some())
            {
                break;
            }
            label.ending = true;
        }
    }
    labels
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/transition.rs"]
mod tests;
