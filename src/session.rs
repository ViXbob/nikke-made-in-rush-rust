use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, OnceLock,
    mpsc::{self, TrySendError},
};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;

use crate::capture;
use crate::recording::{self, Format, Packet, Recorder, Replay, Sample};
use crate::space::Reader;
use crate::tracking::Tracker;
use crate::view::{self, Info, PreviewFrame, Viewer};
use crate::vision::{Detector, Edge, Input, Size, kind};

#[derive(Args)]
pub struct CaptureOptions {
    /// Seconds of capture. Output files can grow by 170 MB/s at 960x740.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..=600))]
    seconds: u32,
    /// Save normalized frames and focused Space events to a new local .rush file.
    #[arg(long, value_name = "FILE")]
    record: Option<PathBuf>,
    /// Wait up to five minutes, then start after two seconds of NIKKE focus.
    #[arg(long, requires = "record")]
    wait_for_focus: bool,
    /// Wait up to five minutes for the first Space press in NIKKE. Include it in frame 0.
    #[arg(long, requires = "record", conflicts_with_all = ["wait_for_focus", "video_only"])]
    wait_for_space: bool,
    /// End an active recording after NIKKE loses focus for five seconds.
    #[arg(long, requires = "record")]
    stop_on_blur: bool,
    /// Record frames without opening a Space reader.
    #[arg(long, requires = "record")]
    video_only: bool,
    /// Show detections in a separate non-activating window.
    #[arg(long)]
    preview: bool,
}

#[derive(Args)]
pub struct ReplayOptions {
    file: PathBuf,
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
    #[arg(long,conflicts_with_all=["step","frame"])]
    preview: bool,
    /// Export frame timestamps, observed Space state, and GPU results.
    #[arg(long, value_name = "FILE")]
    csv: Option<PathBuf>,
}

#[derive(Default)]
struct Stats {
    callbacks: usize,
    stale: usize,
    first_us: u64,
    last_us: u64,
    timestamps: Vec<u64>,
    processing_us: Vec<u64>,
    hits: usize,
    dropped: usize,
    last_edge: Option<Edge>,
}

#[derive(Default)]
struct KeyStats {
    focused: usize,
    down: usize,
    presses: usize,
    releases: usize,
}

impl KeyStats {
    fn observe(&mut self, sample: &Sample) {
        self.focused += usize::from(sample.space.is_some());
        self.down += usize::from(sample.space == Some(true));
        for change in &sample.changes {
            if change.down {
                self.presses += 1;
            } else {
                self.releases += 1;
            }
        }
    }

    fn report(self, legacy: bool) {
        if self.focused == 0 && self.presses + self.releases == 0 {
            println!("No Space observations for these frames.");
            return;
        }
        println!(
            "Space detected in {} of {} focused frames",
            self.down, self.focused
        );
        if !legacy {
            println!(
                "Space transitions: {} presses, {} releases",
                self.presses, self.releases
            );
        }
        if self.down + self.presses + self.releases == 0 {
            println!("No confirmed Space events. Key timing is unavailable for this clip.");
        }
    }
}

const FPS: u64 = 60;
const ARM_TIMEOUT: Duration = Duration::from_secs(300);

fn away_for_five_seconds(away_since: &mut Option<Instant>, now: Instant, focused: bool) -> bool {
    if focused {
        *away_since = None;
        return false;
    }
    now.duration_since(*away_since.get_or_insert(now)) >= Duration::from_secs(5)
}

// Windows can report the same presentation more than once. Use a fixed
// 60 Hz timeline, skipping missed slots rather than queuing catch-up frames.
#[derive(Default)]
struct Cadence {
    origin: Option<u64>,
    latest: Option<u64>,
    next_slot: u64,
}

impl Cadence {
    fn take(&mut self, timestamp: u64, stats: &mut Stats) -> bool {
        if self.latest.is_some_and(|last| timestamp <= last) {
            stats.stale += 1;
            return false;
        }
        self.latest = Some(timestamp);
        let elapsed = timestamp - *self.origin.get_or_insert(timestamp);
        // Allow 1 ms of timestamp jitter around a nominal 60 Hz boundary.
        let slot = (elapsed + 1000) * FPS / 1_000_000;
        if slot < self.next_slot {
            return false;
        }
        self.next_slot = slot + 1;
        true
    }
}

fn p99(mut values: Vec<u64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    values[(values.len() * 99).div_ceil(100) - 1] as f64 / 1000.0
}

impl Stats {
    fn report(self) {
        let count = self.timestamps.len();
        let intervals: Vec<_> = self
            .timestamps
            .windows(2)
            .map(|pair| pair[1].saturating_sub(pair[0]))
            .collect();
        let span = (self.last_us - self.first_us).max(1) as f64;
        let gaps = intervals.iter().filter(|&&us| us > 25_000).count();
        let delivered = self.callbacks.saturating_sub(1) as f64 * 1e6 / span;
        let fps = count.saturating_sub(1) as f64 * 1e6 / span;
        println!(
            "Windows delivered {delivered:.2} FPS ({} repeated or older timestamps)",
            self.stale
        );
        println!(
            "{count} processed frames, {fps:.2} FPS, {gaps} intervals over 25 ms, {} recording drops",
            self.dropped
        );
        println!(
            "Platform in {}/{} frames, last detection {:?}",
            self.hits, count, self.last_edge
        );
        println!(
            "p99 callback to result {:.3} ms (warm-up excluded)",
            p99(self.processing_us)
        );
    }
}

fn write_recording(path: PathBuf, packets: mpsc::Receiver<Packet>) -> Result<()> {
    let Ok(first) = packets.recv() else {
        return Ok(());
    };
    let mut keys = KeyStats::default();
    keys.observe(&first.sample);
    let file = recording::create_output(&path)?;
    let mut writer = Recorder::new(BufWriter::new(file), first.format)?;
    writer.append(&first)?;
    let mut count = 1;
    for packet in packets {
        keys.observe(&packet.sample);
        writer.append(&packet)?;
        count += 1;
    }
    writer.finish()?;
    println!("Saved {count} frames to {}", path.display());
    keys.report(false);
    Ok(())
}

pub fn live(options: CaptureOptions) -> Result<()> {
    let window = capture::game_window()?;
    let duration = Duration::from_secs(options.seconds.into());
    let mut worker = None;
    let mut sender = None;
    let mut input = None;
    if let Some(path) = options.record {
        ensure!(!path.exists(), "{} already exists", path.display());
        if !options.video_only {
            input = Some(Reader::new(window)?);
        }
        let (tx, rx) = mpsc::sync_channel(6);
        worker = Some(thread::spawn(move || write_recording(path, rx)));
        sender = Some(tx);
    }
    let stats = Arc::new(Mutex::new(Stats::default()));
    let shared = Arc::clone(&stats);
    let mut detector = None;
    let mut cadence = Cadence::default();
    let mut armed = options.wait_for_focus || options.wait_for_space;
    let timeout =
        duration + Duration::from_secs(1) + if armed { ARM_TIMEOUT } else { Duration::ZERO };
    let mut ready_at = None;
    let mut focus_since = None;
    let timeline = input.as_ref().map(|reader| reader.timeline.clone());
    let mut pending = Vec::new();
    let mut tracker = Tracker::default();
    let (preview, display) = options.preview.then(view::start).unzip();
    // Keep the timer and focus check running even if a minimized game
    // stops presenting frames. Time spent waiting for Space doesn't count.
    let started = Arc::new(OnceLock::<Instant>::new());
    let clock = started.clone();
    let mut away_since = None;
    let should_stop = move || {
        let Some(start) = clock.get() else {
            return false;
        };
        start.elapsed() >= duration
            || (options.stop_on_blur
                && away_for_five_seconds(&mut away_since, Instant::now(), capture::focused(window)))
    };
    let outcome = capture::run(window, timeout, input, should_stop, move |frame| {
        let start = Instant::now();
        let timestamp_us = u64::try_from(frame.timestamp()?.Duration)? / 10;
        let observed_us = capture::clock_us();
        let source = Size {
            width: frame.width(),
            height: frame.height(),
        };
        let size = Size::normalized(source.width, source.height)?;
        if detector.is_none() {
            let mut device = Detector::new(size, Some(frame))?;
            device.detect(Input::Live(frame), None)?;
            detector = Some(device);
            println!(
                "D3D11 {}x{} -> CUDA {}x{}",
                source.width, source.height, size.width, size.height
            );
            if armed {
                ready_at = Some(Instant::now());
                if options.wait_for_space {
                    timeline.as_ref().unwrap().take();
                    println!("Armed for five minutes. Press Space in NIKKE to start.");
                } else {
                    println!("Armed for five minutes. Activate NIKKE for two seconds to start.");
                }
            }
            return Ok(false);
        }
        if armed {
            ensure!(
                ready_at.unwrap().elapsed() < ARM_TIMEOUT,
                "timed out waiting for the recording trigger"
            );
            if options.wait_for_space {
                if !timeline.as_ref().unwrap().ready_on_press() {
                    return Ok(false);
                }
            } else {
                if !capture::focused(window) {
                    focus_since = None;
                    return Ok(false);
                }
                if focus_since.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(2) {
                    return Ok(false);
                }
            }
            armed = false;
            println!("Recording started.");
        }
        let mut stats = shared.lock().unwrap();
        if stats.callbacks == 0 {
            stats.first_us = observed_us;
            started.get_or_init(Instant::now);
        }
        stats.last_us = observed_us;
        stats.callbacks += 1;
        if observed_us - stats.first_us >= duration.as_micros() as u64 {
            return Ok(true);
        }
        if !cadence.take(timestamp_us, &mut stats) {
            return Ok(false);
        }
        let (space, mut changes) = timeline
            .as_ref()
            .map(|keys| keys.take())
            .unwrap_or_default();
        if stats.timestamps.is_empty() && !options.wait_for_space {
            // Carry through a held Space but exclude taps during warm-up/arming.
            changes.clear();
        }
        pending.append(&mut changes);
        let mut rgba = (sender.is_some() || preview.is_some()).then(|| vec![0u8; size.bytes()]);
        let scene = detector
            .as_mut()
            .unwrap()
            .detect(Input::Live(frame), rgba.as_deref_mut())?;
        tracker.update(&scene, size, timestamp_us);
        let edge = scene.edge;
        let elapsed = start.elapsed().as_micros() as u64;
        if let Some(tx) = &preview {
            let pixels = if sender.is_some() {
                rgba.as_ref().unwrap().clone()
            } else {
                rgba.take().unwrap()
            };
            let info = Info::new(
                stats.timestamps.len(),
                observed_us - stats.first_us,
                space,
                true,
                &tracker,
            );
            view::submit(
                tx,
                PreviewFrame {
                    size,
                    pixels,
                    scene,
                    info,
                },
            )?;
        }
        stats.processing_us.push(elapsed);
        stats.timestamps.push(timestamp_us);
        if edge.support > 0 {
            stats.hits += 1;
            stats.last_edge = Some(edge);
        }
        if let (Some(tx), Some(rgba)) = (&sender, rgba) {
            let packet = Packet {
                format: Format { source, size },
                sample: Sample {
                    timestamp_us,
                    observed_us,
                    space,
                    changes: std::mem::take(&mut pending),
                    edge,
                },
                rgba,
            };
            match tx.try_send(packet) {
                Ok(()) => {}
                Err(TrySendError::Full(dropped)) => {
                    stats.dropped += 1;
                    pending = dropped.sample.changes;
                }
                Err(TrySendError::Disconnected(_)) => bail!("recording writer stopped"),
            }
        }
        Ok(stats.timestamps.len() as u64 >= duration.as_secs() * FPS)
    });
    if let Some(handle) = display {
        handle
            .join()
            .map_err(|_| anyhow::anyhow!("preview worker panicked"))??;
    }
    if let Some(handle) = worker {
        handle
            .join()
            .map_err(|_| anyhow::anyhow!("recording worker panicked"))??;
    }
    outcome?;
    let stats = std::mem::take(&mut *stats.lock().unwrap());
    ensure!(
        !stats.timestamps.is_empty(),
        "no NIKKE frames after CUDA warm-up"
    );
    stats.report();
    Ok(())
}

pub fn replay(options: ReplayOptions) -> Result<()> {
    let mut file = Replay::open(&options.file)?;
    let size = file.format.size;
    let mut detector = Detector::new(size, None)?;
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
    let mut rgba = vec![0; size.bytes()];
    let mut tracker = Tracker::default();
    let mut timings = Vec::new();
    let mut coverage = [0usize; kind::BUBBLE as usize + 1];
    let mut objects = options
        .detections
        .as_deref()
        .map(recording::create_output)
        .transpose()?
        .map(BufWriter::new);
    if let Some(out) = &mut objects {
        writeln!(
            out,
            "frame,capture_us,track_id,kind,left,top,right,bottom,confidence,vx_px_s,vy_px_s"
        )?;
    }
    let mut csv = options
        .csv
        .as_deref()
        .map(recording::create_output)
        .transpose()?
        .map(BufWriter::new);
    if let Some(out) = csv.as_mut() {
        writeln!(
            out,
            "frame,capture_us,observed_us,space,left,right,y,support,match,space_events_us,metres,gold,silver,hp_pct,rush_pct,fragments,scroll_px_s,objects,overflow,total_score"
        )?;
    }
    let mut index = 0;
    let mut keys = KeyStats::default();
    let mut first = None;
    let (mut checked, mut hits, mut changed) = (0, 0, 0);
    loop {
        let select = options.frame.is_none_or(|n| n == index);
        let Some(sample) = file
            .next(select.then_some(&mut rgba))
            .with_context(|| format!("read frame {index}"))?
        else {
            break;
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
        let before = Instant::now();
        let scene = detector.detect(Input::Replay(&rgba), None)?;
        if checked > 0 {
            timings.push(before.elapsed().as_micros() as u64);
        }
        if options.verify_scene {
            ensure!(
                scene.overflow == 0,
                "detection buffer full in frame {index}"
            );
            ensure!(
                scene == detector.detect(Input::Replay(&rgba), None)?,
                "CUDA scene changed on repeat at frame {index}"
            );
        }
        tracker.update(&scene, size, sample.timestamp_us);
        if let Some(v) = &mut viewer {
            let observed = sample.space.filter(|&held| held || !file.legacy);
            let info = Info::new(index, elapsed, observed, false, &tracker);
            v.draw(&rgba, size, &scene, info, offset, still)?;
        }
        for (k, total) in coverage.iter_mut().enumerate().skip(1) {
            *total += usize::from(scene.find(k as i32).is_some());
        }
        if let Some(out) = &mut objects {
            for t in &tracker.tracks {
                let m = t.mark;
                let speed = t
                    .velocity
                    .map_or_else(|| ",".to_owned(), |(vx, vy)| format!("{vx},{vy}"));
                writeln!(
                    out,
                    "{index},{},{},{},{},{},{},{},{},{speed}",
                    sample.timestamp_us,
                    t.id,
                    kind::name(m.kind),
                    m.left,
                    m.top,
                    m.right,
                    m.bottom,
                    m.quality
                )?;
            }
        }
        let edge = scene.edge;
        let matches = edge == sample.edge;
        checked += 1;
        hits += usize::from(edge.support > 0);
        changed += usize::from(!matches);
        keys.observe(&sample);
        let key = match sample.space {
            None => "",
            Some(true) => "down",
            Some(false) if file.legacy => "not_detected",
            Some(false) => "up",
        };
        let events = sample
            .changes
            .iter()
            .map(|event| format!("{}@{}", if event.down { "down" } else { "up" }, event.at_us))
            .collect::<Vec<_>>()
            .join("|");
        if let Some(out) = csv.as_mut() {
            let val = |n: i32| if n < 0 { String::new() } else { n.to_string() };
            writeln!(
                out,
                "{index},{},{},{key},{},{},{},{},{matches},{events},{},{},{},{},{},{},{},{},{},{}",
                sample.timestamp_us,
                sample.observed_us,
                edge.left,
                edge.right,
                edge.y,
                edge.support,
                val(scene.metres),
                val(scene.gold),
                val(scene.silver),
                val(scene.hp),
                val(scene.rush),
                val(scene.fragments),
                tracker.scroll.map(|v| v.to_string()).unwrap_or_default(),
                scene.objects().len(),
                scene.overflow,
                val(scene.total_score)
            )?;
        }
        if options.step || options.frame.is_some() {
            if scene.total_score >= 0 {
                println!("Total score {}", scene.total_score);
            }
            let reading = |n: i32| {
                if n < 0 {
                    "--".to_owned()
                } else {
                    n.to_string()
                }
            };
            let gauge = if scene.rush >= 0 {
                format!("Rush {}%", scene.rush)
            } else if scene.hp >= 0 {
                format!("HP {}%", scene.hp)
            } else {
                "HUD unavailable".to_owned()
            };
            println!(
                "Distance {} m, gold {}, silver {}, {gauge}, fragments {}. {} objects.",
                reading(scene.metres),
                reading(scene.gold),
                reading(scene.silver),
                reading(scene.fragments),
                scene.objects().len()
            );
            for mark in scene.objects() {
                println!(
                    "{} {:?} {}..{} q{}",
                    kind::name(mark.kind),
                    mark.center(),
                    mark.left,
                    mark.right,
                    mark.quality
                );
            }
            println!(
                "frame {index} @ {} us, Space {}, events=[{events}], {edge:?}, matches={matches}",
                sample.timestamp_us,
                if key.is_empty() { "unobserved" } else { key }
            );
        }
        if let Some(path) = &options.png {
            recording::save_png(path, size, &rgba)?;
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
    if let Some(out) = csv.as_mut() {
        out.flush()?;
    }
    if let Some(out) = objects.as_mut() {
        out.flush()?;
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
        println!(
            "Replay CUDA p99 {:.3} ms including upload and readback (warm-up excluded)",
            p99(timings)
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brief_focus_changes_reset_the_early_stop_timer() {
        let now = Instant::now();
        let mut away = None;
        let mut check = |seconds, focus| {
            away_for_five_seconds(&mut away, now + Duration::from_secs(seconds), focus)
        };
        assert!(!check(0, false));
        assert!(!check(4, true));
        assert!(!check(5, false));
        assert!(!check(9, false));
        assert!(check(10, false));
    }

    #[test]
    fn paces_144_hz_without_drift_or_repeated_timestamps() {
        let mut gate = Cadence::default();
        let mut stats = Stats::default();
        let accepted = (0..144)
            .filter(|i| gate.take(i * 1_000_000 / 144, &mut stats))
            .count();
        assert_eq!(accepted, 60);
        assert!(!gate.take(143 * 1_000_000 / 144, &mut stats));
        assert!(!gate.take(1, &mut stats));
        assert_eq!(stats.stale, 2);
    }

    #[test]
    fn accepts_60_hz_and_skips_missed_slots() {
        let mut gate = Cadence::default();
        let mut stats = Stats::default();
        for t in [0, 16666, 33333, 50002, 100000] {
            assert!(gate.take(t, &mut stats));
        }
        assert!(!gate.take(100100, &mut stats));
    }

    #[test]
    #[ignore = "requires the local four-second space-validation.rush clip"]
    fn manual_space_events() -> Result<()> {
        let mut replay = Replay::open(std::path::Path::new("recordings/space-validation.rush"))?;
        assert!(!replay.legacy);
        let mut stats = KeyStats::default();
        let mut held = false;
        let mut last = 0;
        while let Some(sample) = replay.next(None)? {
            if stats.focused == 0 {
                assert!(sample.changes.first().is_some_and(|event| event.down));
            }
            for change in &sample.changes {
                assert_ne!(held, change.down);
                assert!(last < change.at_us && change.at_us <= sample.observed_us);
                last = change.at_us;
                held = change.down;
            }
            assert_eq!(sample.space, Some(held), "frame {}", stats.focused);
            stats.observe(&sample);
        }
        assert_eq!((stats.focused, stats.down), (240, 100));
        assert_eq!((stats.presses, stats.releases), (7, 6));
        assert!(held);
        Ok(())
    }

    #[test]
    #[ignore = "requires the local 12-second manual-run.rush calibration clip"]
    fn labeled_gameplay_frames() -> Result<()> {
        let mut replay = Replay::open(std::path::Path::new("recordings/manual-run.rush"))?;
        let size = replay.format.size;
        assert_eq!((size.width, size.height), (960, 740));
        let mut gpu = Detector::new(size, None)?;
        let mut pixels = vec![0; size.bytes()];
        // Manually inspected full floors, exposed ends, gaps, and Rush flashes.
        // Old detector results are not ground truth for the revised kernel.
        let labels = [
            (76, Some((209, 751))),
            (210, Some((209, 751))),
            (270, None),
            (330, Some((209, 751))),
            (360, Some((209, 640))),
            (395, Some((674, 751))),
            (450, Some((209, 751))),
            (510, None),
            (550, None),
            (561, Some((209, 751))),
            (583, None),
            (597, None),
            (600, None),
            (606, None),
            (702, Some((209, 751))),
        ];
        let mut index = 0;
        for (target, expected) in labels {
            while index < target {
                replay.next(None)?.context("missing frame")?;
                index += 1;
            }
            replay
                .next(Some(&mut pixels))?
                .context("missing labeled frame")?;
            let edge = gpu.detect(Input::Replay(&pixels), None)?.edge;
            if let Some((left, right)) = expected {
                assert!(
                    edge.left.abs_diff(left) <= 3
                        && edge.right.abs_diff(right) <= 3
                        && edge.y.abs_diff(582) <= 2,
                    "frame {target}: {edge:?}"
                );
            } else {
                assert_eq!(edge.support, 0, "frame {target}: {edge:?}");
            }
            index += 1;
        }
        Ok(())
    }
}
