//! Replay timing, CUDA verification and optional export.
mod decisions;
mod output;

use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use clap::Args;

use super::{
    KeyStats,
    batch::{BatchReplay, DEFAULT_BATCH},
    p99,
};
use crate::recording::{self, Replay};
use crate::tracking::Tracker;
use crate::view::{Info, Viewer};
use crate::vision::{Detector, Input, cache, kind};

#[derive(Args)]
pub struct ReplayOptions {
    file: PathBuf,
    /// Images per offline CUDA submission (1-32, default 16). Use 1 for serial replay.
    #[arg(
        long,
        value_parser = clap::value_parser!(u32).range(1..=32),
        conflicts_with_all = ["frame", "realtime", "step", "preview", "scene_cache"]
    )]
    batch_size: Option<u32>,
    /// Use the Phase 5.5 policy for decision replay.
    #[arg(long, requires = "decisions")]
    phase55: bool,
    #[command(flatten)]
    learning: crate::model::Options,
    /// Log Phase 5.6 forecasts and ranking separately, including a shadow proposal.
    #[arg(long,requires_all=["learned_mode","decisions","focus_log"])]
    learning_log: Option<PathBuf>,
    /// Original frames.csv for a live archive. Verify both clocks and read only focus.
    #[arg(long, requires = "decisions", value_name = "CSV")]
    focus_log: Option<PathBuf>,
    /// Read matching cached CUDA scenes for offline decision replay. Misses use fresh CUDA.
    #[arg(
        long,
        value_name = "FILE",
        requires_all = ["decisions", "focus_log"],
        conflicts_with_all = ["frame", "png", "step", "realtime", "verify",
            "verify_scene", "detections", "annotated", "preview", "csv"]
    )]
    scene_cache: Option<PathBuf>,
    /// Save beliefs and risks. With --phase55 also compare a Phase 5 shadow controller.
    #[arg(long, requires = "decisions", value_name = "CSV")]
    diagnostics: Option<PathBuf>,
    /// Read only this zero-based frame.
    #[arg(long, conflicts_with_all = ["step", "realtime"])]
    frame: Option<usize>,
    /// Save the selected normalized RGBA frame as a new PNG.
    #[arg(long, requires = "frame")]
    png: Option<PathBuf>,
    /// Print each frame and wait for Enter, or q to finish.
    #[arg(long, conflicts_with = "realtime")]
    step: bool,
    /// Use the original intervals between frames.
    #[arg(long)]
    realtime: bool,
    /// Check the original platform edge against the stored Phase 1 result.
    #[arg(long)]
    verify: bool,
    /// Run a second CUDA pass and check all current detections for repeatability.
    #[arg(long)]
    verify_scene: bool,
    /// Export a row per detected object with track ID, bounds and velocity.
    #[arg(long, value_name = "FILE")]
    detections: Option<PathBuf>,
    /// Save an annotated MP4, or an annotated PNG with --frame.
    #[arg(long, value_name = "FILE", conflicts_with = "step")]
    annotated: Option<PathBuf>,
    /// Show the annotated replay at the recorded cadence.
    #[arg(long, conflicts_with_all = ["step", "frame"])]
    preview: bool,
    /// Export frame timestamps, observed Space state, and GPU results.
    #[arg(long, value_name = "FILE")]
    csv: Option<PathBuf>,
    /// Write a per-frame automatic play preview and compare manual timing. Never sends input.
    #[arg(long, value_name = "FILE", conflicts_with = "frame")]
    decisions: Option<PathBuf>,
}

pub fn run(options: ReplayOptions) -> Result<()> {
    ensure!(
        options.learning.mode().is_none()
            || (options.decisions.is_some() && options.focus_log.is_some()),
        "Learned replay requires --decisions and the original --focus-log"
    );
    let mut file = Replay::open(&options.file)?;
    let size = file.format.size;
    let cache = options
        .scene_cache
        .as_deref()
        .map(|path| cache::Cache::for_replay(&options.file, path))
        .transpose()?;
    let scenes = cache.as_ref().and_then(cache::Cache::load);
    let mut cached = scenes.as_deref();
    if cached.is_some() {
        println!("Replaying cached CUDA scenes with original frame metadata.");
    } else if cache.is_some() {
        eprintln!("Scene cache unavailable or stale, running CUDA.");
    }
    let capacity = if options.frame.is_some() || options.realtime || options.step || options.preview
    {
        1
    } else {
        options.batch_size.map_or(DEFAULT_BATCH, |n| n as usize)
    };
    let mut batches = (cached.is_none() && capacity > 1)
        .then(|| BatchReplay::new(size, capacity))
        .transpose()?;
    // A repeatability check deliberately compares against an independent
    // single-image dispatch, including for the last partial batch.
    let mut detector = (cached.is_none() && (capacity == 1 || options.verify_scene))
        .then(|| Detector::new(size, None))
        .transpose()?;
    if let Some(path) = &options.annotated {
        let ext = if options.frame.is_some() {
            "png"
        } else {
            "mp4"
        };
        ensure!(
            path.extension()
                .is_some_and(|v| v.eq_ignore_ascii_case(ext)),
            "use --annotated FILE.mp4 for a replay or --frame N --annotated FILE.png for one frame"
        );
        ensure!(!path.exists(), "{} already exists", path.display());
    }
    let (movie, still) = if options.frame.is_none() {
        (options.annotated.as_deref(), None)
    } else {
        (None, options.annotated.as_deref())
    };
    let mut viewer = (options.preview || options.annotated.is_some())
        .then(|| Viewer::new(options.preview, movie))
        .transpose()?;
    let mut recording_start = None;
    let mut single = if cached.is_none() && batches.is_none() {
        vec![0; size.bytes()]
    } else {
        Vec::new()
    };
    let mut tracker = Tracker::default();
    let mut timings = Vec::new();
    let mut coverage = [0usize; kind::KIND_COUNT];
    let mut output = output::FrameOutput::open(&options, file.legacy)?;
    let mut decisions = options
        .decisions
        .as_deref()
        .map(|path| decisions::Decisions::open(path, size, &options))
        .transpose()?;
    let rush_pixels = decisions.as_ref().is_some_and(|d| d.needs_rush_face());
    if rush_pixels && cached.is_some() {
        single.resize(size.bytes(), 0);
    }
    let mut index = 0;
    let mut keys = KeyStats::default();
    let mut first = None;
    let (mut checked, mut hits, mut changed) = (0, 0, 0);
    let started = Instant::now();
    loop {
        let select = options.frame.is_none_or(|n| n == index);
        let (sample, batched, rgba) = if let Some(batch) = &mut batches {
            let Some((sample, scene, pixels)) = batch.next(&mut file)? else {
                break;
            };
            (sample, Some(scene), pixels)
        } else {
            // Peek at the cached scene without consuming its clock record.
            let face = rush_pixels
                && cached.is_some_and(|mut bytes| {
                    cache::decode(&mut bytes)
                        .is_some_and(|(_, _, s)| crate::rush_pose::candidate(&s))
                });
            let Some(sample) = file
                .next((select && (cached.is_none() || face)).then_some(&mut single))
                .with_context(|| format!("read frame {index}"))?
            else {
                break;
            };
            (sample, None, single.as_slice())
        };
        let elapsed = sample.timestamp_us - *recording_start.get_or_insert(sample.timestamp_us);
        if !select {
            index += 1;
            continue;
        }
        let (t0, start) = first.get_or_insert_with(|| (sample.timestamp_us, Instant::now()));
        let offset = sample.timestamp_us - *t0;
        if options.realtime || options.preview {
            ensure!(
                offset <= 3_600_000_000,
                "recorded playback duration exceeds one hour"
            );
            thread::sleep(Duration::from_micros(offset).saturating_sub(start.elapsed()));
        }
        let scene = if let Some(bytes) = &mut cached {
            cache::for_sample(bytes, &sample)
                .with_context(|| format!("scene cache frame {index}"))?
        } else if let Some(scene) = batched {
            scene
        } else {
            let detector = detector.as_mut().context("missing replay detector")?;
            let before = Instant::now();
            let scene = detector.detect(Input::Replay(rgba), None)?;
            if checked > 0 {
                timings.push(before.elapsed().as_micros() as u64);
            }
            scene
        };
        if options.verify_scene {
            ensure!(
                scene.overflow == 0,
                "detection buffer full in frame {index}"
            );
            let detector = detector.as_mut().context("missing verification detector")?;
            ensure!(
                scene == detector.detect(Input::Replay(rgba), None)?,
                "CUDA scene changed on repeat at frame {index}"
            );
        }
        tracker.update(&scene, size, sample.timestamp_us);
        let decision = decisions
            .as_mut()
            .map(|log| log.observe(&scene, &sample, rgba))
            .transpose()?;
        if let Some(v) = &mut viewer {
            let observed = sample.space.filter(|&held| held || !file.legacy);
            let mut info = Info::new(index, elapsed, observed, false, &tracker);
            if let Some(d) = decision {
                info = info.with_decision(d, false);
            }
            v.draw(rgba, size, &scene, info, offset, still)?;
        }
        for (k, total) in coverage.iter_mut().enumerate().skip(1) {
            *total += usize::from(scene.find(k as i32).is_some());
        }
        let edge = scene.edge;
        let matches = edge == sample.edge;
        checked += 1;
        hits += usize::from(edge.support > 0);
        changed += usize::from(!matches);
        keys.observe(&sample);
        output.write(index, &sample, &scene, &tracker, matches)?;
        if let Some(path) = &options.png {
            recording::save_png(path, size, rgba)?;
        }
        if options.frame.is_some() {
            break;
        }
        if options.step {
            let mut line = String::new();
            if io::stdin().read_line(&mut line)? == 0 || line.trim() == "q" {
                break;
            }
        }
        index += 1;
    }
    if let (Some(cache), Some(rest)) = (cache, cached) {
        ensure!(rest.is_empty(), "extra cached scenes after archive EOF");
        cache.check_source(&options.file)?;
    }
    output.finish()?;
    if let Some(log) = decisions {
        log.finish()?;
    }
    if let Some(v) = viewer {
        v.finish()?;
    }
    ensure!(
        checked > 0,
        "no requested frames in {}",
        options.file.display()
    );
    println!(
        "Replayed {checked} frames ({}x{}), {hits} with platform, {changed} changed detections",
        size.width, size.height
    );
    keys.report(file.legacy);
    if checked > 1 {
        println!(
            "Frames with detections  {}",
            coverage
                .iter()
                .enumerate()
                .skip(1)
                .map(|(k, n)| format!("{} {n}", kind::name(k as i32)))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if batches.is_some() {
            println!(
                "Batched replay ({capacity} frames per submission): {:.1} frames/s including decode and output",
                checked as f64 / started.elapsed().as_secs_f64()
            );
        } else if !timings.is_empty() {
            println!(
                "Replay CUDA p99 {:.3} ms including upload and readback (warm-up excluded)",
                p99(timings)
            );
        }
    }
    if options.verify_scene {
        println!("Identical CUDA scene results on both passes of {checked} frames.");
    }
    ensure!(
        !options.verify || changed == 0,
        "replay verification failed"
    );
    Ok(())
}
