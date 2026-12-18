use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use rush::{physics, session};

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
    Replay(session::ReplayOptions),
    /// Fit motion on two independent manual runs and cross-check their landings.
    Calibrate(physics::Options),
    /// Inspect a trajectory using the calibrated model without opening NIKKE.
    Predict(physics::Forecast),
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::CheckSpace => session::check_space(),
        Command::Capture(options) => session::live(options),
        Command::Play(options) => session::play(options),
        Command::Replay(options) => session::replay(options),
        Command::Calibrate(options) => physics::calibrate(options),
        Command::Predict(options) => physics::predict(options),
        Command::Check => session::check(),
        Command::Snapshot { output } => session::snapshot(output),
    }
}
