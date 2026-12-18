mod capture;
#[cfg(test)]
mod phase2_tests;
mod physics;
mod recording;
mod session;
mod space;
mod tracking;
mod view;
mod vision;

use std::{path::PathBuf, time::Duration};

use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use vision::{Detector, Input, Size};
use windows_capture::encoder::ImageFormat;

#[derive(Parser)]
#[command(about = "Read-only NIKKE capture and CUDA replay")]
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
    /// Run the same GPU detector on a recording without opening the game.
    Replay(session::ReplayOptions),
    /// Fit motion on two independent manual runs and cross-check their landings.
    Calibrate(physics::Options),
    /// Inspect a trajectory using the calibrated model without opening NIKKE.
    Predict(physics::Forecast),
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::CheckSpace => space::check(capture::game_window()?),
        Command::Capture(options) => session::live(options),
        Command::Replay(options) => session::replay(options),
        Command::Calibrate(options) => physics::calibrate(options),
        Command::Predict(options) => physics::predict(options),
        Command::Check => capture::run(
            capture::game_window()?,
            Duration::from_secs(15),
            None,
            || false,
            |frame| {
                let size = Size::normalized(frame.width(), frame.height())?;
                let mut rgba = vec![0; size.bytes()];
                let mut live = Detector::new(size, Some(frame))?;
                let scene = live.detect(Input::Live(frame), Some(&mut rgba))?;
                let replay = Detector::new(size, None)?.detect(Input::Replay(&rgba), None)?;
                ensure!(scene == replay, "live and replay detections disagree");
                println!(
                    "{}x{} -> {}x{} live and replay: {:?}, {} objects",
                    frame.width(),
                    frame.height(),
                    size.width,
                    size.height,
                    scene.edge,
                    scene.objects().len()
                );
                Ok(true)
            },
        ),
        Command::Snapshot { output } => {
            ensure!(!output.exists(), "{} already exists", output.display());
            if let Some(dir) = output.parent() {
                std::fs::create_dir_all(dir)?;
            }
            capture::run(
                capture::game_window()?,
                Duration::from_secs(10),
                None,
                || false,
                move |frame| {
                    frame.save_as_image(&output, ImageFormat::Png)?;
                    println!(
                        "Saved {}x{} to {}",
                        frame.width(),
                        frame.height(),
                        output.display()
                    );
                    Ok(true)
                },
            )
        }
    }
}
