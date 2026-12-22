//! Offline automatic-run import, fitting and matched policy evaluation.
pub(crate) mod coins;
mod corpus;
#[cfg(test)]
#[path = "../../tests/unit/calibration/handoff_replay.rs"]
mod handoff_replay;
#[cfg(test)]
#[path = "../../tests/unit/calibration/pickup_replay.rs"]
mod pickup_replay;
#[cfg(test)]
pub(crate) use corpus::{Manifest, load};
pub(crate) mod detector;
mod evaluate;
#[cfg(test)]
pub(crate) use evaluate::reproduce_live;
mod hazards;
mod inventory;
mod motion;
mod reviewed;
mod transition;
pub use evaluate::{Evaluate, Reproduce, evaluate, reproduce};
mod fit;
mod shots;
pub use fit::{Fit, fit};
pub use shots::{ShotFit, fit_shots};

use anyhow::Result;
use clap::Args;
use std::{io::Write, path::PathBuf};

#[derive(Args)]
pub struct Import {
    /// Write a new manifest for all complete sessions starting at live-23.
    #[arg(long)]
    output: PathBuf,
    #[arg(long, default_value_t = 33)]
    through: u32,
    /// Force a fresh decode and CUDA detection instead of using validated scenes.
    #[arg(long)]
    fresh: bool,
    /// Concurrent archive readers. Limit CUDA and disk use on cold imports.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u8).range(1..=5))]
    workers: u8,
}

pub fn import(options: Import) -> Result<()> {
    anyhow::ensure!(!options.output.exists(), "manifest already exists");
    let manifest = corpus::import(options.through, options.fresh, options.workers)?;
    let mut out = crate::recording::create_output(&options.output)?;
    out.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    out.flush()?;
    println!(
        "Imported {} attempts and {} observations",
        manifest.archives.len(),
        manifest.archives.iter().map(|a| a.frames).sum::<usize>()
    );
    Ok(())
}
