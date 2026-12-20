//! Import-only checks for old HUD logs. Never correct a current reading
//! with an older one or admit individual differences by digit, frame or run.
//! A reviewed digest binds the entire ordered pair of streams, including
//! unknown observations and both clocks. New recordings match directly.
use anyhow::{Result, ensure};
use std::path::Path;

const REVIEWED: &str = include_str!("coin_checks.csv");
const TAG: &str = "rush/coin-audit/v1";

pub(crate) struct CoinAudit {
    expected: Option<blake3::Hash>,
    sequence: blake3::Hasher,
    index: usize,
    mismatch: Option<usize>,
}

fn parse(s: &str) -> Result<i32> {
    if s.is_empty() {
        return Ok(-1);
    }
    ensure!(
        s.len() <= 5 && (s == "0" || !s.starts_with('0')) && s.bytes().all(|b| b.is_ascii_digit()),
        "invalid recorded coin count"
    );
    Ok(s.parse()?)
}

impl CoinAudit {
    pub(crate) fn new(dir: &Path) -> Result<Self> {
        let name = dir
            .parent()
            .and_then(Path::file_name)
            .zip(dir.file_name())
            .map(|(session, run)| {
                format!("{}/{}", session.to_string_lossy(), run.to_string_lossy())
            });
        let expected = REVIEWED
            .lines()
            .skip(1)
            .filter_map(|s| s.split_once(','))
            .find(|&(key, _)| Some(key) == name.as_deref())
            .map(|(_, v)| blake3::Hash::from_hex(v))
            .transpose()?;
        Ok(Self {
            expected,
            sequence: blake3::Hasher::new_derive_key(TAG),
            index: 0,
            mismatch: None,
        })
    }
    pub(crate) fn observe(
        &mut self,
        index: usize,
        capture: u64,
        observed: u64,
        recorded: [&str; 2],
        current: [i32; 2],
    ) -> Result<[i32; 2]> {
        ensure!(self.index == index, "unexpected coin frame {index}");
        self.index += 1;
        let [gold, silver] = recorded.map(parse);
        let old = [gold?, silver?];
        if old != current {
            self.mismatch.get_or_insert(index);
        }
        self.sequence
            .update(&(index as u64).to_le_bytes())
            .update(&capture.to_le_bytes())
            .update(&observed.to_le_bytes());
        for n in old.into_iter().chain(current) {
            self.sequence.update(&n.to_le_bytes());
        }
        Ok(old)
    }
    pub(crate) fn finish(self) -> Result<()> {
        let actual = self.sequence.finalize();
        if let Some(expected) = self.expected {
            ensure!(
                actual == expected,
                "recorded or detected coins differ from reviewed sequence"
            );
        } else if let Some(i) = self.mismatch {
            // Standalone replay can receive a renamed archive. Only an
            // exact full sequence already reviewed is valid in this case.
            let hex = actual.to_hex();
            ensure!(
                REVIEWED
                    .lines()
                    .skip(1)
                    .filter_map(|s| s.split_once(','))
                    .any(|(_, h)| h == hex.as_str()),
                "unreviewed coin mismatch at frame {i}"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/coins.rs"]
mod tests;
