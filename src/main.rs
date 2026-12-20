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
    /// Fit response and contact probabilities from labeled shots.
    CalibrateShots(calibration::ShotFit),
    /// Compare Phase 5.5 and frozen, online and batch Phase 5.6 on complete attempts.
    EvaluateModel(calibration::Evaluate),
    /// Reproduce a chronological learning journal or one pinned attempt.
    ReplayBatch(calibration::Reproduce),
    /// Inspect a trajectory using the calibrated model without opening NIKKE.
    Predict(physics::Forecast),
    /// Predict hook contact for each pre-press observation in a JSON Lines file.
    PredictShots {
        input: PathBuf,
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
    },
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
        Command::CalibrateShots(options) => calibration::fit_shots(options),
        Command::EvaluateModel(options) => calibration::evaluate(options),
        Command::ReplayBatch(options) => calibration::reproduce(options),
        Command::Predict(options) => physics::predict(options),
        Command::PredictShots {
            input,
            model,
            output,
        } => predict_shots(input, model, output),
        Command::Check => session::check(),
        Command::Snapshot { output } => session::snapshot(output),
    }
}

fn predict_shots(input: PathBuf, model: Option<PathBuf>, output: PathBuf) -> Result<()> {
    use anyhow::{Context, ensure};
    use std::io::{BufRead, BufReader, BufWriter, Write};
    let reader = BufReader::new(std::fs::File::open(input)?);
    let model = model
        .map(std::fs::read)
        .transpose()?
        .as_deref()
        .map(physics::ShotPredictor::parse)
        .transpose()?;
    let mut rows = Vec::new();
    for (i, line) in reader.lines().enumerate() {
        let shot: physics::ProjectileInput = serde_json::from_str(&line?)
            .with_context(|| format!("invalid shot on line {}", i + 1))?;
        let result = match &model {
            Some(m) => m.predict(&shot),
            None => physics::forecast_shot(&shot),
        };
        rows.push(result.with_context(|| format!("shot on line {}", i + 1))?);
    }
    ensure!(!rows.is_empty(), "no shots supplied");
    let mut out = BufWriter::new(rush::recording::create_output(&output)?);
    for result in &rows {
        serde_json::to_writer(&mut out, result)?;
        writeln!(out)?;
    }
    out.flush()?;
    println!("Predicted {} shots", rows.len());
    Ok(())
}
