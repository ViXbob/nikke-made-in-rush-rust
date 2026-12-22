//! Immutable calibration data. Only these data, never executable policy,
//! may cross a run boundary. All positions refer to 960 by 740 images.
pub(crate) mod batch;
pub(crate) mod measured;
pub(crate) mod validation;
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Frozen,
    Online,
    Batch,
    Shadow,
}

#[derive(Args, Clone, Default)]
pub struct Options {
    /// Learned controller mode. Phase 5.7 starts at schema 15. Shadow keeps Phase 5.5 in control.
    #[arg(
        long,
        visible_alias = "phase57",
        group = "learned_mode",
        conflicts_with = "phase6",
        value_enum,
        conflicts_with = "phase55"
    )]
    pub phase56: Option<Mode>,
    /// Opt into Phase 6 pickup shots on a clear landing after a swing.
    #[arg(long, group = "learned_mode", value_enum, conflicts_with = "phase55")]
    pub phase6: Option<Mode>,
    /// A versioned model or the pinned snapshot for one attempt.
    #[arg(long, requires = "learned_mode", value_name = "FILE")]
    pub model: Option<PathBuf>,
}

impl Options {
    pub(crate) fn mode(&self) -> Option<Mode> {
        self.phase6.or(self.phase56)
    }

    pub(crate) fn load(&self) -> Result<Option<Arc<ModelSnapshot>>> {
        let Some(_) = self.mode() else {
            return Ok(None);
        };
        let mut m = if let Some(path) = &self.model {
            ensure!(
                path.metadata()?.len() <= 1024 * 1024,
                "model larger than 1 MiB"
            );
            ModelSnapshot::parse(&fs::read(path)?)?
        } else {
            ModelSnapshot::builtin()?
        };
        if self.phase6.is_some() {
            m.enable_collection()?;
        }
        Ok(Some(Arc::new(m)))
    }
}

// Phase 5.7 remains the default learned policy. A Phase 6 snapshot
// pins the optional decision path for chronological replay.
pub(crate) const VERSION: u32 = 18;
pub(crate) const COLLECTION: u32 = 19;
pub(crate) const MARGINAL: u32 = 20;
pub(crate) const TIMED_COLLECTION: u32 = 21;
pub(crate) const RUSH_ENTRY: u32 = 22;
pub(crate) const CONDITIONAL: u32 = 23;
pub(crate) const STOPPING: u32 = 24;
pub(crate) const FREE_HEIGHT: u32 = 25;
pub(crate) const COAST_FORECAST: u32 = 26;
pub(crate) const HANDOFF: u32 = 27;
pub(crate) const PHASE6: u32 = HANDOFF;

/// Independently pinned transfer and visibility changes for matched replay.
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Handoff {
    pub contact: bool,
    pub phase: bool,
    pub landmarks: bool,
    pub partial_risk: bool,
}

impl Handoff {
    pub const ALL: Self = Self {
        contact: true,
        phase: true,
        landmarks: true,
        partial_risk: true,
    };
}
// Reviewed migrations only. Prior policies can be evaluated on
// current measurements. Offline import binds each historical log to
// its reviewed scene digest. Raw scene caches still require exact PTX.
pub(crate) const ORIGINAL_COUNTERS: u64 = 17_007_148_509_540_138_739;
pub(crate) const REVISED_COUNTERS: u64 = 1_538_240_783_424_452_299;
pub(crate) const UNIFIED_DETECTOR: u64 = 13_880_443_117_688_625_160;

/// Profile compatibility follows detector semantics. A line-ending
/// change or updating unrelated CLI dependencies must not invalidate
/// a shipped fit. The raw replay cache independently checks actual PTX.
pub(crate) fn detector() -> u64 {
    use std::sync::LazyLock;
    static ID: LazyLock<u64> = LazyLock::new(|| {
        let mut h = blake3::Hasher::new();
        for code in [
            include_str!("../../kernels/terrain.cu"),
            include_str!("../../kernels/terrain.h"),
            include_str!("../../kernels/hud.cuh"),
            include_str!("../../kernels/pose.cuh"),
            include_str!("../../kernels/scene.cuh"),
            include_str!("../../native/interop.cpp"),
            include_str!("../vision.rs"),
            include_str!("../vision/batch.rs"),
        ] {
            h.update(code.replace("\r\n", "\n").as_bytes());
            h.update(&[0]);
        }
        u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().unwrap())
    });
    *ID
}
/// Four 56-pixel strata covering the observed terminal descent, from
/// feet Y 356 to the first grounded shoe at 580.
pub(crate) fn descent_bin(y: i32) -> usize {
    ((y - 356).clamp(0, 223) / 56) as usize
}
/// Four contexts (slow/fast, ordinary/Rush), each conditioned on the
/// previous observed progress class (repeat, one, several).
pub(crate) const ROWS: usize = 12;
pub(crate) type Counts = [[u32; 4]; ROWS];
pub(crate) type Distribution = [[f64; 4]; ROWS];

pub(crate) fn context(speed: f64, rush: bool, split: f64) -> usize {
    usize::from(speed >= split) + 2 * usize::from(rush)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelSnapshot {
    pub schema: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Handoff>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rush_entry: Option<crate::control::rush::Study>,
    pub detector: u64,
    pub size: [u32; 2],
    pub training: String,
    pub train_through: u32,
    pub development_through: u32,
    pub counts: Counts,
    pub guards: Counts,
    pub cadence: Distribution,
    pub cutoff_px_s: f64,
    pub repeat_us: [u32; 4],
    pub interval_us: [u32; 4],
    pub prior_strength: f64,
    pub decay_seconds: f64,
    pub carry_fraction: f64,
    pub max_shift: f64,
    pub guard_tolerance: f64,
    pub physics: Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shots: Option<crate::physics::projectile::probability::Fit>,
    pub support: Evidence,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    pub attempts: u32,
    pub repeats: u32,
    pub shots: u32,
    pub overlaps: u32,
    pub jumps: u32,
    pub landings: u32,
    pub fast_train: u32,
    pub fast_validation: u32,
    pub fast_covered: u32,
    pub damage: u32,
    pub heals: u32,
}

/// Units are reference pixels, ticks at 60 Hz, seconds and gauge points.
/// Values near support limits retain their margins and abstention flags.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recovery {
    // Shot timing quantiles in microseconds, [initial grapple, transfer].
    pub first_us: [f64; 2],
    pub progress_us: [f64; 2],
    pub settling_us: [f64; 2],
    pub confirmation_us: [f64; 2],
    pub confirmation_median_us: [f64; 2],
    // Signed lamp center minus hook center at confirmation, in pixels.
    pub contact_offset: [f64; 2],
    pub lamp_error: f64,
    pub initial_rise: f64,
    pub rise_error: f64,
    // Healing evidence by [ascent, descent]. Offsets are in reference
    // pixels, speed in pixels per second of distinct measured motion.
    pub cross_offset: [f64; 2],
    pub cross_spread: [f64; 2],
    pub cross_speed: [f64; 2],
}

impl Recovery {
    fn valid(self) -> bool {
        let bounded = |x: f64, lo: f64, hi: f64| (lo..=hi).contains(&x);
        bounded(self.initial_rise, 1., 120.)
            && bounded(self.rise_error, 0., 120.)
            && bounded(self.lamp_error, 0., 55.)
            && (0..2).all(|i| {
                bounded(self.first_us[i], 1., 260_000.)
                    && bounded(self.progress_us[i], 1., 260_000.)
                    && bounded(self.settling_us[i], 1., 260_000.)
                    && bounded(self.confirmation_us[i], 1., 260_000.)
                    && bounded(self.confirmation_median_us[i], 1., self.confirmation_us[i])
                    && bounded(self.contact_offset[i], -180., 180.)
                    && bounded(self.cross_offset[i], -160., 160.)
                    && bounded(self.cross_spread[i], 0., 160.)
                    && bounded(self.cross_speed[i], 1., 20000.)
            })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<crate::physics::collection::Study>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Recovery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<measured::Motion>,
    /// Horizontal and vertical reference-pixel contact allowances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<measured::Measured>,
    pub cross_offset: f64,
    pub cross_spread: f64,
    pub cross_step: f64,
    pub scroll_error: f64,
    pub hook_dx: f64,
    pub hook_dy: f64,
    pub hook_offset: f64,
    pub hook_drift: f64,
    pub hook_width: f64,
    pub hook_row: f64,
    pub row_error: f64,
    pub transfer_x_max: f64,
    pub launch_dx: f64,
    pub launch_dy: f64,
    pub launch_spread: f64,
    pub first_ticks: [f64; 3],
    /// World steps to the transfer's first outbound position. The
    /// historical first_ticks instead bins elapsed time to visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_ticks: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<crate::physics::launch::Fit>,
    pub response_us: [f64; 4],
    pub settle_us: f64,
    pub tap_visibility_us: f64,
    pub jump_duration: f64,
    pub jump_error: f64,
    pub swing_bias: f64,
    pub swing_error: f64,
    pub fall_ticks: [f64; 4],
    pub fall_error: f64,
    pub max_descent_speed: f64,
    pub damage: f64,
    pub heal: f64,
    pub drain: f64,
    pub score_per_m: f64,
    pub gold: f64,
    pub silver: f64,
    pub pickup_radius: f64,
    pub hazard_margin: f64,
    pub hit_weight: f64,
}

pub(crate) fn probabilities(counts: [u32; 4]) -> [f64; 4] {
    // Jeffreys smoothing keeps a rare or absent bucket finite.
    let total = counts.iter().map(|&n| f64::from(n)).sum::<f64>() + 2.;
    counts.map(|v| (f64::from(v) + 0.5) / total)
}

impl ModelSnapshot {
    pub(crate) fn uses_rush_face(&self) -> bool {
        self.rush_entry.is_some_and(|s| s.face)
    }
    pub(crate) fn enable_collection(&mut self) -> Result<()> {
        ensure!(
            (VERSION..=PHASE6).contains(&self.schema),
            "Phase 6 requires a schema 18 through 27 profile"
        );
        // Preserve explicit historical snapshots and their decision digests.
        if self.schema == VERSION {
            self.schema = PHASE6;
            self.handoff = Some(Handoff::ALL);
            self.physics.collection = Some(crate::physics::collection::Study::CURRENT);
            self.rush_entry = Some(crate::control::rush::Study::ALL);
        }
        self.validate()
    }

    pub fn id(&self) -> String {
        blake3::hash(&serde_json::to_vec(self).expect("serializable model"))
            .to_hex()
            .to_string()
    }
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let m: Self = serde_json::from_slice(bytes).context("invalid Phase 5.6 model")?;
        m.validate()?;
        Ok(m)
    }
    pub fn builtin() -> Result<Self> {
        Self::parse(include_bytes!("default.json"))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(
                (self.schema, self.physics.measured.is_some()),
                (1, false) | (2..=PHASE6, true)
            ) && (self.schema >= MARGINAL) == self.physics.collection.is_some()
                && (self.schema >= RUSH_ENTRY) == self.rush_entry.is_some()
                && (self.schema >= HANDOFF) == self.handoff.is_some()
                && (self.schema >= COAST_FORECAST)
                    == self
                        .physics
                        .collection
                        .is_some_and(|s| s.projection.is_some())
                && (self.schema >= FREE_HEIGHT)
                    == self.physics.collection.is_some_and(|s| s.height.is_some())
                && self
                    .physics
                    .collection
                    .and_then(|s| s.height)
                    .is_none_or(|h| h.valid())
                && (self.schema >= CONDITIONAL)
                    == self
                        .physics
                        .collection
                        .is_some_and(|s| s.conditional.is_some())
                && self
                    .physics
                    .collection
                    .and_then(|s| s.conditional)
                    .is_none_or(|fit| fit.valid())
                && (self.schema >= TIMED_COLLECTION)
                    == self.physics.collection.is_some_and(|s| s.timing.is_some())
                && (self.schema >= 3) == self.physics.motion.is_some()
                && (self.schema >= 3) == self.physics.body.is_some()
                && (self.schema >= 7) == self.physics.recovery.is_some()
                && (self.schema >= 9) == self.physics.transfer_ticks.is_some()
                && (self.schema >= 10) == self.physics.launch.is_some()
                && (self.schema >= 11) == self.shots.is_some()
                && (self.schema >= 12) == self.shots.as_ref().is_some_and(|fit| fit.gap.is_some())
                && self.shots.as_ref().is_none_or(|fit| fit.valid()
                    && (self.schema >= 17 || fit.transfer_study.is_none())
                    && (self.schema >= 18
                        || fit.transfer_study.is_none_or(|s| s.rescue.is_none())))
                && (self.schema >= 16
                    || self.shots.as_ref().is_none_or(|fit| fit.grapple.is_none()))
                && self
                    .physics
                    .launch
                    .is_none_or(|fit| fit.valid() && fit.through >= self.development_through)
                && self.physics.recovery.is_none_or(Recovery::valid)
                && self.size == [960, 740]
                && (self.detector == detector()
                    || (detector() == UNIFIED_DETECTOR
                        && matches!(
                            (self.schema, self.detector),
                            (1..=3, ORIGINAL_COUNTERS) | (4..=5, REVISED_COUNTERS)
                        ))),
            "model schema, reference size or detector mismatch"
        );
        ensure!(
            self.training.len() == 64
                && self.training.bytes().all(|b| b.is_ascii_hexdigit())
                && self.train_through < self.development_through,
            "invalid training lineage"
        );
        ensure!(
            (0.0..=1.).contains(&self.guard_tolerance)
                && (0.0..=0.5).contains(&self.carry_fraction),
            "invalid guard error"
        );
        ensure!(
            self.support.attempts > 1
                && self.support.shots > 0
                && self.support.fast_covered <= self.support.fast_validation,
            "missing model evidence"
        );
        for row in self.cadence {
            ensure!(
                row.iter().all(|v| (0.0..=1.).contains(v))
                    && (row.iter().sum::<f64>() - 1.).abs() < 1e-8,
                "invalid timing distribution"
            );
        }
        ensure!(
            (400.0..=1150.).contains(&self.cutoff_px_s)
                && (1.0..=1e6).contains(&self.prior_strength)
                && (0.01..=60.).contains(&self.decay_seconds)
                && (0.0..=1.).contains(&self.max_shift),
            "invalid adaptation parameters"
        );
        let valid_us = |t: &u32| (1..=100_000).contains(t);
        ensure!(
            self.repeat_us.iter().all(valid_us) && self.interval_us.iter().all(valid_us),
            "invalid observation time"
        );
        let p = &self.physics;
        if let Some(motion) = p.motion {
            ensure!(self.schema >= 3, "motion calibration requires schema 3");
            motion.validate()?;
        }
        ensure!(
            p.body
                .is_none_or(|pad| self.schema >= 3 && pad.iter().all(|v| (0.0..=150.).contains(v))),
            "invalid body contact bounds"
        );
        if let Some(fit) = p.measured {
            fit.validate()?;
        }
        let ranges = [
            (p.cross_offset, -100., 100.),
            (p.cross_spread, 0., 150.),
            (p.cross_step, 0., 150.),
            (p.scroll_error, 0., 60.),
            (p.hook_dx, 1., 120.),
            (p.hook_dy, 1., 120.),
            (p.hook_offset, 0., 180.),
            (p.hook_drift, 0., 60.),
            (p.hook_width, 1., 150.),
            (p.hook_row, 194., 602.),
            (p.row_error, 0., 40.),
            (p.transfer_x_max, 287., 751.),
            (p.launch_dx, -150., 250.),
            (p.launch_dy, -200., 100.),
            (p.launch_spread, 0., 160.),
            (p.settle_us, 0., 300_000.),
            (p.tap_visibility_us, 0., 200_000.),
            (p.jump_duration, 0.1, 1.),
            (p.jump_error, 0., 1.),
            (p.swing_bias, -0.5, 0.5),
            (p.swing_error, 0., 1.),
            (p.fall_error, 0., 60.),
            (p.max_descent_speed, 0., 1150.),
            (p.damage, 1., 100.),
            (p.heal, 1., 100.),
            (p.drain, 0., 100.),
            (p.score_per_m, 0., 1e4),
            (p.gold, 1., 1e4),
            (p.silver, 1., 1e4),
            (p.pickup_radius, 0., 200.),
            (p.hazard_margin, 0., 150.),
            (p.hit_weight, 0., 1e4),
        ];
        for (v, lower, upper) in ranges {
            ensure!(
                (lower..=upper).contains(&v),
                "coefficient outside physical or numerical bounds: {v}"
            );
        }
        ensure!(
            std::iter::once(p.first_ticks)
                .chain(p.transfer_ticks)
                .all(|row| {
                    row.iter().all(|v| (0.0..=1.).contains(v))
                        && (row.iter().sum::<f64>() - 1.).abs() < 1e-8
                }),
            "invalid launch timing"
        );
        ensure!(
            p.response_us.iter().all(|v| (0.0..=1e6).contains(v))
                && p.fall_ticks.iter().all(|v| (0.0..=60.).contains(v))
                && p.fall_ticks.windows(2).all(|v| v[0] >= v[1]),
            "invalid response or landing table"
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/model.rs"]
mod tests;
