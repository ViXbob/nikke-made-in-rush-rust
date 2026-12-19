//! The callback contributes a bounded observation. A worker summarizes
//! independent time blocks. Only the between-attempt owner can adopt it.
use super::{
    Counts, Distribution, ModelSnapshot, ROWS,
    validation::{Comparison, Tape, marker_proposal},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Event {
    pub row: u8,
    pub step: u8,
    pub dt_us: u32,
}

pub(super) const BLOCK: usize = 120; // two seconds at the reference cadence
pub(super) const MAX_BLOCKS: usize = 320; // more than 600 seconds of sampled observations

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Summary {
    pub frames: usize,
    pub observations: usize,
    pub last: [u64; 2],
    pub blocks: Vec<Counts>,
    pub sum_us: u64,
    pub squared_us: u64,
}

impl Summary {
    pub fn add(
        &mut self,
        frame: usize,
        capture: u64,
        observed: u64,
        event: Option<Event>,
    ) -> Result<()> {
        ensure!(
            frame == self.frames
                && (frame == 0 || (capture > self.last[0] && observed > self.last[1])),
            "duplicate or unordered learning event"
        );
        self.last = [capture, observed];
        self.frames += 1;
        if let Some(e) = event {
            let (row, step) = (usize::from(e.row), usize::from(e.step));
            ensure!(
                row < ROWS && step < 4 && e.dt_us > 0 && e.dt_us <= crate::control::STALE_US as u32,
                "invalid timing event"
            );
            let b = self.observations / BLOCK;
            ensure!(b < MAX_BLOCKS, "observation budget exhausted");
            if b == self.blocks.len() {
                self.blocks.push([[0; 4]; ROWS]);
            }
            self.blocks[b][row][step] += 1;
            let dt = u64::from(e.dt_us);
            self.sum_us += dt;
            self.squared_us += dt * dt;
            self.observations += 1;
        }
        Ok(())
    }

    fn valid(&self) -> bool {
        self.blocks.len() == self.observations.div_ceil(BLOCK)
            && self.blocks.len() <= MAX_BLOCKS
            && self.observations <= self.frames
            && self.blocks.iter().enumerate().all(|(i, b)| {
                b.iter().flatten().map(|&n| u64::from(n)).sum::<u64>()
                    == BLOCK.min(self.observations - i * BLOCK) as u64
            })
    }
}

pub(crate) fn totals(blocks: &[Counts]) -> Counts {
    let mut counts = [[0; 4]; ROWS];
    for b in blocks {
        for (n, x) in counts.iter_mut().flatten().zip(b.iter().flatten()) {
            *n += x;
        }
    }
    counts
}

/// Expected multiclass Brier loss for a fixed forecast, grouped by
/// context. Zero denotes no evidence and is never grounds for acceptance.
pub(crate) fn loss(p: &Distribution, c: &Counts) -> f64 {
    let mut sum = 0.;
    let mut n = 0.;
    for (row, counts) in p.iter().zip(c) {
        let sq = 1. + row.iter().map(|x| x * x).sum::<f64>();
        for (&v, &k) in row.iter().zip(counts) {
            sum += f64::from(k) * (sq - 2. * v);
            n += f64::from(k);
        }
    }
    sum / n.max(1.)
}

fn paired(incumbent: &Distribution, proposed: &Distribution, blocks: &[Counts]) -> (f64, f64) {
    let n = blocks.len() as f64;
    let deltas = blocks
        .iter()
        .map(|b| loss(proposed, b) - loss(incumbent, b));
    let mean = deltas.clone().sum::<f64>() / n.max(1.);
    let var = deltas.map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.).max(1.);
    (mean, 1.96 * (var / n.max(1.)).sqrt())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    pub runs: usize,
    pub weight: Distribution,
    pub squares: [f64; ROWS],
    #[serde(default)]
    pub residuals: [(f64, u32); 2],
}

impl Evidence {
    fn include(&mut self, counts: &Counts, prior: f64) {
        self.runs += 1;
        for (row, raw) in counts.iter().enumerate() {
            let n = f64::from(raw.iter().sum::<u32>());
            // A correlated run can supply at most one prior's worth of
            // influence in any context. Pool only sufficient statistics.
            let weight = (prior / n.max(1.)).min(1.);
            for (slot, &x) in self.weight[row].iter_mut().zip(raw) {
                *slot += weight * f64::from(x);
            }
            self.squares[row] += weight * weight * n;
        }
    }
    fn apply(&self, base: &ModelSnapshot) -> ModelSnapshot {
        let mut candidate = base.clone();
        for ((sum, count), value) in self.residuals.into_iter().zip([
            &mut candidate.physics.scroll_error,
            &mut candidate.physics.cross_offset,
        ]) {
            if count > 0 {
                let carry = base.carry_fraction / (1. - base.carry_fraction);
                *value = (*value + sum * carry) / (1. + f64::from(count) * carry);
            }
        }
        for (r, counts) in self.weight.iter().enumerate() {
            let n = counts.iter().sum::<f64>();
            if n == 0. {
                continue;
            }
            let prior = base.cadence[r];
            let post = std::array::from_fn::<_, 4, _>(|i| {
                (prior[i] * base.prior_strength + counts[i]) / (base.prior_strength + n)
            });
            let shift = (0..4)
                .map(|i| (post[i] - prior[i]).abs())
                .fold(0., f64::max);
            let scale = if shift > base.max_shift {
                base.max_shift / shift
            } else {
                1.
            };
            candidate.cadence[r] = std::array::from_fn(|i| prior[i] + scale * (post[i] - prior[i]));
        }
        candidate
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    pub attempt: u32,
    pub parent: String,
    pub proposed: Option<String>,
    pub next: String,
    pub disposition: String,
    pub evidence: Evidence,
    pub brier_delta: Option<f64>,
    pub half_width: Option<f64>,
    pub guard_delta: Option<f64>,
    #[serde(default)]
    pub validation: Option<Comparison>,
    #[serde(default)]
    pub monitoring: Option<Comparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screening: Option<Screening>,
}

/// Keep unsupported and rejected proposals visible in the journal. A
/// visibility challenge uses earlier attempts, never its own outcomes.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Screening {
    pub prior_episodes: usize,
    pub proposed_offset: Option<f64>,
    pub trial: Comparison,
    pub guard_failure: Option<String>,
}

/// Historical ablations use independent learners and the same acceptance
/// and rollback code as live play. The live session always uses All.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    All,
    Timing,
    Motion,
    Visibility,
}
impl Family {
    fn includes(self, other: Self) -> bool {
        self == Self::All || self == other
    }
}

pub(crate) struct BatchLearner {
    base: Arc<ModelSnapshot>,
    active: Arc<ModelSnapshot>,
    evidence: Evidence,
    last: u32,
    previous: Option<Tape>,
    family: Family,
    pending_markers: Vec<f64>,
}

impl BatchLearner {
    pub fn new(m: Arc<ModelSnapshot>) -> Self {
        Self::with_family(m, Family::All)
    }
    pub(crate) fn with_family(m: Arc<ModelSnapshot>, family: Family) -> Self {
        Self {
            active: m.clone(),
            base: m,
            evidence: Evidence::default(),
            last: 0,
            previous: None,
            family,
            pending_markers: Vec::new(),
        }
    }
    pub fn snapshot(&self) -> Arc<ModelSnapshot> {
        self.active.clone()
    }

    /// Ordered once-only submission. A report may describe a last attempt
    /// that has no authorized successor. It never starts another run.
    #[cfg(test)]
    pub fn finish(
        &mut self,
        attempt: u32,
        data: &Summary,
        verified: bool,
        another: bool,
    ) -> Result<Change> {
        self.advance(attempt, data, verified, another, None, &mut || false)
    }

    fn advance(
        &mut self,
        attempt: u32,
        data: &Summary,
        verified: bool,
        another: bool,
        tape: Option<&Tape>,
        cancel: &mut impl FnMut() -> bool,
    ) -> Result<Change> {
        ensure!(
            attempt == self.last + 1,
            "duplicate or out-of-order attempt"
        );
        self.last = attempt;
        let mut log = Change {
            attempt,
            parent: self.active.id(),
            next: self.active.id(),
            proposed: None,
            disposition: "terminal".into(),
            evidence: self.evidence.clone(),
            brier_delta: None,
            half_width: None,
            guard_delta: None,
            validation: None,
            monitoring: None,
            screening: None,
        };
        if !verified || !data.valid() {
            log.disposition = "ineligible".into();
            return Ok(log);
        }
        if !another {
            return Ok(log);
        }
        // At least four validation blocks after the timing prefix.
        let split = data.blocks.len() / 2;
        if split < 4 {
            log.disposition = "insufficient".into();
            return Ok(log);
        }
        let (prefix, validation) = data.blocks.split_at(split);
        let actual = if let Some(tape) = tape {
            ensure!(tape.len() == data.frames, "incomplete validation tape");
            let score = tape.score(&self.active, cancel)?;
            ensure!(
                score.events == data.observations,
                "learning observation mismatch"
            );
            if self.evidence.runs > 0 {
                let prior = tape.score(&self.base, cancel)?;
                log.monitoring = Some(prior.compare(&score, 0, tape.len()));
            }
            Some(score)
        } else {
            None
        };
        let (drift, error) = paired(&self.base.cadence, &self.active.cadence, &data.blocks);
        let modern = self.base.schema >= 3;
        let mut new_markers = Vec::new();
        if self.evidence.runs != 0
            && log
                .monitoring
                .as_ref()
                .map_or(drift > error, Comparison::worse)
        {
            self.active = self.base.clone();
            self.evidence = Evidence::default();
            self.pending_markers.clear();
            log.disposition = "rollback".into();
        } else {
            let mut trial = self.evidence.clone();
            let carry = self.base.carry_fraction;
            if let Some(actual) = &actual {
                let mut suggestions = actual.suggestions(split, &self.base);
                if modern {
                    suggestions[1] = marker_proposal(&self.pending_markers, &self.base);
                    new_markers.extend(actual.marker_medians());
                }
                for (i, family) in [Family::Motion, Family::Visibility].into_iter().enumerate() {
                    let (sum, n) = &mut trial.residuals[i];
                    let measurement = suggestions[i].filter(|_| self.family.includes(family));
                    if let Some(value) = measurement {
                        *sum += value;
                        *n += 1;
                    }
                }
            }
            if self.family.includes(Family::Timing) {
                trial.include(
                    &totals(prefix),
                    self.base.prior_strength * carry / (1. - carry),
                );
            } else {
                trial.runs += 1;
            }
            let mut candidate = Arc::new(trial.apply(&self.base));
            candidate.validate()?;
            if let (Some(tape), Some(actual)) = (tape, actual.as_ref()) {
                let proposed = tape.score(&candidate, cancel)?;
                let check = actual.compare(&proposed, split, tape.len());
                if modern {
                    log.screening = Some(Screening {
                        prior_episodes: self.pending_markers.len(),
                        proposed_offset: (trial.residuals[1] != self.evidence.residuals[1])
                            .then_some(candidate.physics.cross_offset),
                        trial: check.clone(),
                        guard_failure: None,
                    });
                }
                // A gain in one model must never authorize an untested
                // change in another. Filter independently, then rerun the
                // final composition against the same causal controller.
                if !check.timing.better() {
                    trial.weight = self.evidence.weight;
                    trial.squares = self.evidence.squares;
                }
                if !check.motion.better() {
                    trial.residuals[0] = self.evidence.residuals[0];
                }
                if !check.visibility.better() || !actual.matches(&proposed) {
                    trial.residuals[1] = self.evidence.residuals[1];
                }
                candidate = Arc::new(trial.apply(&self.base));
                candidate.validate()?;
            }
            log.proposed = Some(candidate.id());
            let (delta, half) = paired(&self.active.cadence, &candidate.cadence, validation);
            let mut guard = loss(&candidate.cadence, &self.base.guards)
                - loss(&self.active.cadence, &self.base.guards);
            // A rare context can degrade even when the much larger
            // ordinary running sample improves. Check each supported
            // row separately against the untouched development counts.
            for (i, row) in self.base.guards.iter().enumerate() {
                if row.iter().map(|&n| f64::from(n)).sum::<f64>() >= self.base.prior_strength {
                    let mut selected = [[0; 4]; ROWS];
                    selected[i] = *row;
                    guard = guard.max(
                        loss(&candidate.cadence, &selected) - loss(&self.active.cadence, &selected),
                    );
                }
            }
            log.brier_delta = Some(delta);
            log.half_width = Some(half);
            log.guard_delta = Some(guard);
            // Validation tolerances derive from grouped development
            // dispersion. Marker proposals only use earlier attempts.
            if let (Some(tape), Some(actual)) = (tape, actual) {
                let proposed = tape.score(&candidate, cancel)?;
                let mut check = actual.compare(&proposed, split, tape.len());
                if check.unchanged
                    && check.better()
                    && let Some(guard) = &self.previous
                {
                    let reference = guard.score(&self.active, cancel)?;
                    let next = guard.score(&candidate, cancel)?;
                    check.unchanged = reference.digest == next.digest && reference.matches(&next);
                    check.protected_frames += guard.len();
                }
                if check.unchanged
                    && check.better()
                    && let Some(screening) = &mut log.screening
                {
                    screening.guard_failure =
                        super::validation::guards::check(&self.active, &candidate, cancel)?;
                }
                log.validation = Some(check);
            }
            if log
                .screening
                .as_ref()
                .is_some_and(|s| s.guard_failure.is_some())
            {
                log.disposition = "case-rejected".into();
            } else if log.validation.as_ref().is_some_and(|c| !c.unchanged) {
                log.disposition = "behavior-rejected".into();
            } else if log
                .validation
                .as_ref()
                .map_or(delta + half >= 0., |c| !c.better())
            {
                log.disposition = "uncertain".into();
            } else if guard > self.base.guard_tolerance {
                log.disposition = "guard-rejected".into();
            } else {
                if trial.residuals[1] != self.evidence.residuals[1] {
                    // A prior episode must never train a second posterior.
                    self.pending_markers.clear();
                }
                self.active = candidate;
                self.evidence = trial;
                log.disposition = "accepted".into();
            }
        }
        if self.family.includes(Family::Visibility) {
            self.pending_markers.extend(new_markers);
        }
        log.next = self.active.id();
        log.evidence = self.evidence.clone();
        Ok(log)
    }
}

/// Compact worker record also used by the offline verifier. The digest
/// excludes wall-clock profiling and hardware input.
#[derive(Debug, Default)]
pub(crate) struct Audit {
    pub summary: Summary,
    pub tape: Tape,
    hash: blake3::Hasher,
}

impl Audit {
    pub fn push(
        &mut self,
        frame: usize,
        capture: u64,
        observed: u64,
        d: &crate::control::Decision,
    ) -> Result<()> {
        let event = d.evidence.learned.and_then(|m| m.event);
        self.summary.add(frame, capture, observed, event)?;
        self.hash
            .update(&capture.to_le_bytes())
            .update(&observed.to_le_bytes())
            .update(&[d.action as u8, d.state as u8])
            .update(d.reason.as_bytes())
            .update(&d.deadline.unwrap_or_default().to_bits().to_le_bytes());
        if let Some(m) = d.evidence.learned {
            for x in m
                .cadence
                .into_iter()
                .chain([m.noise, m.speed, m.cross_offset])
            {
                self.hash.update(&x.to_bits().to_le_bytes());
            }
            if let Some(ev) = event {
                self.hash
                    .update(&[ev.row, ev.step])
                    .update(&ev.dt_us.to_le_bytes());
            }
        }
        Ok(())
    }
    pub fn digest(&self) -> String {
        self.hash.finalize().to_hex().to_string()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttemptReport {
    pub attempt: u32,
    pub score: Option<i32>,
    pub complete: bool,
    pub stop: String,
    pub key_up: bool,
    pub frames_blake3: String,
    pub summary: Summary,
}
impl AttemptReport {
    pub fn eligible(&self) -> bool {
        self.complete
            && self.key_up
            && self.score.is_some()
            && self.stop == "stationary"
            && self.summary.frames > 0
    }
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttemptLog {
    pub mode: super::Mode,
    pub start: ModelSnapshot,
    pub report: AttemptReport,
    pub change: Change,
    pub another: bool,
}

impl BatchLearner {
    pub fn record(
        &mut self,
        report: AttemptReport,
        mode: super::Mode,
        another: bool,
        tape: Tape,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<AttemptLog> {
        let start = (*self.active).clone();
        let adapt = matches!(mode, super::Mode::Batch | super::Mode::Shadow);
        let checked = adapt && self.base.physics.measured.is_some();
        let change = self.advance(
            report.attempt,
            &report.summary,
            report.eligible(),
            another && adapt,
            checked.then_some(&tape),
            &mut cancel,
        )?;
        if checked && report.eligible() {
            self.previous = Some(tape);
        }
        Ok(AttemptLog {
            mode,
            start,
            report,
            change,
            another,
        })
    }
}
