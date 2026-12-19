use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use rush::{calibration, physics, session};

#[derive(Parser)]
#[command(about = "MADE IN RUSH capture, CUDA replay and optional automatic play")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Save one original NIKKE window frame for calibration.
    Snapshot { output: PathBuf },
    /// Compare the live CUDA result and a second pass over the same pixels.
    Check,
    /// Verify one manual Space press and release in NIKKE without recording.
    CheckSpace,
    /// Run live GPU detection with optional recording.
    Capture(session::CaptureOptions),
    /// Preview live decisions. Control requires --send-input and F8, --restart or --start.
    Play(session::PlayOptions),
    /// Run the same GPU detector on a recording without opening the game.
    Replay(Box<session::ReplayOptions>),
    /// Fit motion on two independent manual runs and cross-check their landings.
    Calibrate(physics::Options),
    /// Index complete automatic runs and verify source clocks, decisions and scene metadata.
    ImportAuto(calibration::Import),
    /// Fit a versioned Phase 5.6 profile from a verified manifest.
    CalibrateAuto(calibration::Fit),
    /// Compare Phase 5.5 and frozen, online and batch Phase 5.6 on complete attempts.
    EvaluateModel(calibration::Evaluate),
    /// Reproduce a chronological learning journal or one pinned attempt.
    ReplayBatch(calibration::Reproduce),
    /// Inspect a trajectory using the calibrated model without opening NIKKE.
    Predict(physics::Forecast),
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::CheckSpace => session::check_space(),
        Command::Capture(options) => session::live(options),
        Command::Play(options) => session::play(options),
        Command::Replay(options) => session::replay(*options),
        Command::Calibrate(options) => physics::calibrate(options),
        Command::ImportAuto(options) => calibration::import(options),
        Command::CalibrateAuto(options) => calibration::fit(options),
        Command::EvaluateModel(options) => calibration::evaluate(options),
        Command::ReplayBatch(options) => calibration::reproduce(options),
        Command::Predict(options) => physics::predict(options),
        Command::Check => session::check(),
        Command::Snapshot { output } => session::snapshot(output),
    }
}
