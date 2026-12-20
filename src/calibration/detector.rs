//! Review each recorded detector against one current version. No
//! annotation can supply a measurement to a controller. The two digests
//! bind every row of the original log to the complete new scene sequence.
use crate::{
    model,
    vision::{Scene, kind},
};
use anyhow::{Result, ensure};

const CHECKS: &str = include_str!("detector_checks.csv");

pub(crate) struct Review {
    expected: Option<&'static str>,
    added: usize,
}

impl Review {
    pub(crate) fn new(source: u64, frames: &str) -> Result<Self> {
        for line in CHECKS.lines().skip(1) {
            let fields: Vec<_> = line.split(',').collect();
            let &[_, detector, log, scenes, added, _, _] = fields.as_slice() else {
                anyhow::bail!("invalid detector review row");
            };
            if log == frames {
                ensure!(
                    source == detector.parse::<u64>()?
                        && model::detector() == model::UNIFIED_DETECTOR,
                    "unreviewed detector migration"
                );
                blake3::Hash::from_hex(scenes)?;
                return Ok(Self {
                    expected: Some(scenes),
                    added: added.parse()?,
                });
            }
        }
        ensure!(
            source == model::detector(),
            "unreviewed historical detector or changed frames.csv"
        );
        Ok(Self {
            expected: None,
            added: 0,
        })
    }

    // The previous detector truncated a rising projectile. The only
    // reviewed count change is a single additional measured hook.
    pub(crate) fn count(&mut self, i: usize, recorded: usize, s: &Scene) -> Result<()> {
        let actual = s.objects().len();
        if actual != recorded {
            ensure!(
                self.added > 0
                    && recorded.checked_add(1) == Some(actual)
                    && s.objects().iter().filter(|m| m.kind == kind::HOOK).count() == 1,
                "unreviewed object count at {i}"
            );
            self.added -= 1;
        }
        Ok(())
    }

    pub(crate) fn finish(self, scenes: &str, comparable_counts: bool) -> Result<()> {
        if let Some(expected) = self.expected {
            ensure!(
                expected == scenes && (!comparable_counts || self.added == 0),
                "detection sequence differs from the reviewed migration"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/detector.rs"]
mod tests;
