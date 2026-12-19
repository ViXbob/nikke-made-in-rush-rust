//! One-shot checks that do not start a recording.
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, ensure};
use windows_capture::encoder::ImageFormat;

use crate::{
    capture, space,
    vision::{Detector, Input, Size, menu},
};

pub fn check_space() -> Result<()> {
    space::check(capture::game_window()?)
}

pub fn check() -> Result<()> {
    capture::run(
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
            if scene.total_score >= 0 {
                println!(
                    "Result score {}  training restart visible: {}",
                    scene.total_score,
                    scene.training_restart == 1
                );
            }
            match scene.menu {
                menu::TITLE => println!("Event title START visible"),
                menu::SETTINGS => println!("Status settings START visible"),
                menu::PAUSE => println!("Pause panel with resume X visible"),
                _ => (),
            }
            Ok(true)
        },
    )
}

pub fn snapshot(output: PathBuf) -> Result<()> {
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
