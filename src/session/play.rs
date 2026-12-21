//! One live session. Only an explicitly armed play command can own a key.
mod annotations;
mod damage;
mod ending;
mod keyboard;
mod restart;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use clap::Args;
use windows_capture::window::Window;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;

use super::live::{Cadence, Stats};
use crate::control::{Action, Decision, State, fresh, learning::Player};
use crate::model::{
    ModelSnapshot,
    batch::{AttemptReport, Audit, BatchLearner},
};
use crate::physics::REFERENCE;
use crate::recording::{Format, Packet, Sample};
use crate::tracking::Tracker;
use crate::view::{self, Info, PreviewFrame};
use crate::vision::{Detector, Input, Scene, Size};
use crate::{capture, space};
use keyboard::{Arm, Gate, Signal};
use restart::{Restart, Step};

#[derive(Args, Clone)]
pub struct PlayOptions {
    /// Use Phase 5.5 tracking and timing. Save diagnostics with annotations.
    #[arg(long)]
    phase55: bool,
    #[command(flatten)]
    learning: crate::model::Options,
    /// Seconds per attempt, including preview and arming time.
    #[arg(long, default_value_t = 180, value_parser = clap::value_parser!(u32).range(1..=600))]
    seconds: u32,
    /// Show live detections and proposed actions in a separate window.
    #[arg(long)]
    preview: bool,
    /// Save lossless 960x740 frames and CSVs. Automatic under recordings/ with --send-input.
    #[arg(long, value_name = "DIR")]
    data: Option<PathBuf>,
    #[command(flatten)]
    clips: damage::ClipOptions,
    /// Skip the full frames.rush recording while keeping CSVs and requested clips.
    #[arg(long, conflicts_with = "no_data")]
    no_frames: bool,
    /// Disable automatic annotation export.
    #[arg(long, requires = "send_input", conflicts_with = "data")]
    no_data: bool,
    /// Allow F8 to arm while grounded in focused NIKKE. F12 stops the session.
    #[arg(long)]
    send_input: bool,
    /// Focus NIKKE and restart from a verified training result without F8.
    #[arg(long, requires = "send_input", group = "automatic")]
    restart: bool,
    /// Auto-detect title, settings, pause or training result on the first run. The score may count.
    #[arg(
        long,
        requires = "send_input",
        group = "automatic",
        conflicts_with = "restart"
    )]
    start: bool,
    /// Maximum attempts (1-10). Each repeat requires a verified training result.
    #[arg(long, requires = "automatic", value_parser = clap::value_parser!(u32).range(1..=i64::from(super::MAX_ATTEMPTS)))]
    runs: Option<u32>,
    /// Repeat only after confirmed HP depletion. Disables the score cutoff.
    #[arg(long, requires = "runs", conflicts_with = "stop_score")]
    repeat_after_depletion: bool,
    /// End the training batch at this verified score or higher.
    #[arg(long, requires = "runs", value_parser = clap::value_parser!(i32).range(1..))]
    stop_score: Option<i32>,
    /// Shared jump and grapple binding. Defaults to Space. Also accepts A-Z.
    #[arg(long, requires = "send_input", value_parser = keyboard::binding)]
    key: Option<u16>,
}

impl PlayOptions {
    fn repeat(&self, attempt: u32, score: Option<i32>, stationary: bool, depleted: bool) -> bool {
        attempt < self.runs.unwrap_or(1)
            && score.is_some_and(|s| {
                if self.repeat_after_depletion {
                    stationary && depleted
                } else {
                    s < self.stop_score.unwrap_or(200_000)
                }
            })
    }
    fn startup(&self, previous_score: Option<i32>) -> Option<Restart> {
        // Only the first iteration has no verified score. Never go back
        // through START if a subsequent training card disappears.
        if self.start && previous_score.is_none() {
            Some(Restart::automatic())
        } else {
            (self.start || self.restart).then(|| Restart::new(previous_score))
        }
    }
}

/// Print the response to a dispatched press until takeoff can be checked
/// or a rope settles. The input lock must be released before logging.
fn trace_response(action: Action, dt: u64, decision: &Decision, scene: &Scene) -> bool {
    let pose = decision.frame;
    let face = pose.face.map(|p| p.1);
    if action == Action::Jump {
        println!(
            "Takeoff +{} ms  face_y {:?}  feet_y {:?}  {}",
            dt / 1000,
            face,
            pose.feet.map(|p| p.1),
            decision.reason
        );
        dt >= 200_000
    } else {
        println!(
            "Rope {action:?} +{} ms  face_y {:?}  anchor {:?}  hook {:?}  speed {:?}  hp {}  rush {}  {}",
            dt / 1000,
            face,
            decision.anchor,
            pose.hook,
            pose.motion.speed.map(|v| v.round() as i32),
            scene.hp,
            scene.rush,
            decision.reason
        );
        matches!(decision.reason, "attached" | "tracking-hook")
            || decision.action == Action::Release
    }
}

pub fn run(mut options: PlayOptions) -> Result<()> {
    // Validate the entire artifact before looking for a window or
    // enabling any input. The learner belongs to this invocation alone.
    let mut learner = options.learning.load()?.map(BatchLearner::new);
    let window = capture::game_window()?;
    let enabled = options.send_input;
    if enabled {
        space::check_access(window)?;
    }
    let _console = keyboard::Console::install()?;
    let mut data =
        (options.clips.enabled() || options.data.is_some() || (enabled && !options.no_data))
            .then(|| annotations::Session::create(options.data.take()))
            .transpose()?;
    let automatic = options.restart || options.start;
    if automatic && let Err(error) = restart::focus(window) {
        if let Some(data) = &mut data {
            let stop = annotations::Stop {
                reason: "startup focus cancelled",
                last_key: None,
            };
            data.finish(1, &stop, None)?;
        }
        return Err(error);
    }
    let runs = options.runs.unwrap_or(1);
    let mut previous_score = None;
    for attempt in 1..=runs {
        if automatic {
            println!("Attempt {attempt}/{runs}");
        }
        let snapshot = learner.as_ref().map(BatchLearner::snapshot);
        let (report, tape, ending) = play_once(
            window,
            &options,
            previous_score,
            data.as_mut(),
            attempt,
            snapshot,
        )?;
        let score = report.score;
        let stationary = report.stop == "stationary" && report.key_up;
        let repeat = options.repeat(attempt, score, stationary, ending.depleted());
        if options.repeat_after_depletion
            && let Some(data) = &data
        {
            serde_json::to_writer_pretty(
                crate::recording::create_output(&data.attempt(attempt).join("ending.json"))?,
                &serde_json::json!({"evidence":ending, "verified_depletion":stationary && score.is_some() && ending.depleted(),
                    "eligible_for_repeat":repeat,"limit":runs}),
            )?;
        }
        if let (Some(learner), Some(mode)) = (&mut learner, options.learning.mode()) {
            let started = Instant::now();
            let ready = || !keyboard::interrupted() && capture::focused(window);
            let another = repeat && ready();
            let log = learner.record(report, mode, another, tape, || !ready())?;
            let update_us = started.elapsed().as_micros();
            if let Some(data) = &data {
                let dir = data.attempt(attempt);
                serde_json::to_writer_pretty(
                    crate::recording::create_output(&dir.join("snapshot.json"))?,
                    &log.start,
                )?;
                serde_json::to_writer_pretty(
                    crate::recording::create_output(&dir.join("attempt.json"))?,
                    &log,
                )?;
                serde_json::to_writer(
                    crate::recording::create_output(&dir.join("update.json"))?,
                    &serde_json::json!({"update_us":update_us,"schema":log.start.schema,"mode":mode}),
                )?;
            }
            // Worker drain, scoring, adoption and logging are outside
            // the input lock. Restart rechecks the same result in full.
            if repeat && (!another || !ready()) {
                break;
            }
        }
        let Some(score) = score else { break };
        println!("Training result {attempt}/{runs}  score {score}");
        if !repeat {
            if options.repeat_after_depletion && !ending.depleted() {
                println!("HP depletion was not confirmed. Ending the batch.");
            } else if attempt < runs {
                println!("Training stop score reached.");
            }
            break;
        }
        previous_score = Some(score);
    }
    Ok(())
}

fn play_once(
    window: Window,
    options: &PlayOptions,
    previous_score: Option<i32>,
    data: Option<&mut annotations::Session>,
    attempt: u32,
    snapshot: Option<Arc<ModelSnapshot>>,
) -> Result<(
    AttemptReport,
    crate::model::validation::Tape,
    ending::Ending,
)> {
    let enabled = options.send_input;
    let key = options.key.unwrap_or(VK_SPACE);
    let scan = keyboard::scan_code(key)?;
    let save_frames = data.is_some() && !options.no_frames;
    let save_pixels = save_frames || options.clips.enabled();
    let (annotations, writer) = data
        .as_ref()
        .map(|session| {
            annotations::Writer::start(&session.attempt(attempt), options.clips, save_frames)
        })
        .transpose()?
        .unzip();
    let mut startup = options.startup(previous_score);
    let automatic = startup.is_some();
    let guard = Arc::new(Mutex::new(Gate::new(enabled, move |down| {
        // Recheck foreground immediately before Windows dispatches a press.
        // Always permit cleanup of a hold that belongs to this session.
        ensure!(
            !down || (capture::focused(window) && !keyboard::interrupted()),
            "input cancelled before dispatch"
        );
        keyboard::send(scan, down)
    })));
    let output = Arc::clone(&guard);
    let learning = snapshot.zip(options.learning.mode());
    let record_learning = learning.is_some();
    let mut controller = Player::new(
        crate::control::Policy::predictive(options.phase55),
        learning,
    );
    let rush_pixels = controller.needs_rush_face();
    let mut cadence = Cadence::default();
    let mut stats = Stats::default();
    let mut tracker = Tracker::default();
    let mut detector = None;
    let mut index = 0;
    let mut first = None;
    let mut previous = None;
    let mut trace = None;
    let mut source = None;
    let (preview, display) = options.preview.then(view::start).unzip();
    if options.start && previous_score.is_none() {
        println!("Checking the MADE IN RUSH entry screen. F12 stops.");
    } else if automatic {
        println!("Checking the training result for one restart. F12 stops.");
    } else if enabled {
        println!(
            "Previewing. Focus NIKKE and press F8 while running on a platform to arm. F12 stops."
        );
    } else {
        println!("Read-only preview. F12 stops. No keys will be sent.");
    }
    let duration = Duration::from_secs(options.seconds.into());
    let deadline = Instant::now() + duration;
    let end = Arc::new(OnceLock::new());
    let complete = end.clone();
    let mut ending = ending::Ending::default();
    let mut gauge = crate::control::gauge::Gauge::default();
    let check_hp = options.repeat_after_depletion;
    let result = capture::run(
        window,
        duration + Duration::from_secs(1),
        None,
        || {
            // This continues running when frames stop or CUDA is blocked.
            let mut gate = guard.lock().unwrap();
            if Instant::now() >= deadline {
                // Release before asking Windows to join a stalled capture.
                let _ = gate.halt("time limit");
                return true;
            }
            if automatic && !capture::focused(window) {
                let _ = gate.halt("focus lost");
                return true;
            }
            let status = gate.poll(
                capture::clock_us(),
                capture::focused(window),
                keyboard::interrupted(),
            );
            status.is_err() || gate.stop.is_some()
        },
        move |frame| {
            let observed = capture::clock_us();
            let timestamp = u64::try_from(frame.timestamp()?.Duration)? / 10;
            if !cadence.take(timestamp, &mut stats) {
                return Ok(false);
            }
            let actual = (frame.width(), frame.height());
            ensure!(
                *source.get_or_insert(actual) == actual,
                "NIKKE window resized during play"
            );
            let size = Size::normalized(actual.0, actual.1)?;
            ensure!(
                size == REFERENCE,
                "play requires the calibrated 960 x 740 layout"
            );
            if detector.is_none() {
                let mut gpu = Detector::new(size, Some(frame))?;
                gpu.detect(Input::Live(frame), None)?;
                detector = Some(gpu);
                return Ok(false);
            }
            let mut pixels =
                (preview.is_some() || save_pixels || rush_pixels).then(|| vec![0; size.bytes()]);
            let gpu_start = capture::clock_us();
            let scene = detector
                .as_mut()
                .unwrap()
                .detect(Input::Live(frame), pixels.as_deref_mut())?;
            let gpu_end = capture::clock_us();
            let focused = capture::focused(window);
            let policy_start = capture::clock_us();
            let face = rush_pixels
                && crate::rush_pose::candidate(&scene)
                && pixels.as_deref().is_some_and(crate::rush_pose::measured);
            let (mut decision, shadow) =
                controller.step_with_face(&scene, timestamp, observed, focused, face);
            let policy_end = capture::clock_us();
            let mut clicked = None;
            let mut gate = output.lock().unwrap();
            let was_armed = gate.armed();
            let applied = (|| -> Result<()> {
                if Instant::now() >= deadline {
                    return gate.halt("time limit");
                }
                let arm = if let Some(start) = &mut startup {
                    let now = capture::clock_us();
                    ensure!(
                        gate.stop.is_none()
                            && !keyboard::interrupted()
                            && focused
                            && capture::focused(window)
                            && fresh(timestamp, now)
                            && !keyboard::pressed(key),
                        "restart cancelled before arming"
                    );
                    match start.advance(&scene, decision.state, decision.action, now)? {
                        Step::Wait => return Ok(()),
                        Step::Click(button) => {
                            restart::click(window, actual, timestamp, button)?;
                            clicked = Some(button);
                            return Ok(());
                        }
                        Step::Arm => Arm::Restart,
                    }
                } else {
                    Arm::Hotkey(enabled && !automatic && keyboard::arm_key())
                };
                gate.apply(Signal {
                    now: capture::clock_us(),
                    captured: timestamp,
                    focused: focused && capture::focused(window),
                    emergency: keyboard::interrupted(),
                    arm,
                    busy: enabled && focused && keyboard::pressed(key),
                    state: decision.state,
                    action: decision.action,
                })?;
                if record_learning
                    && gate.armed()
                    && gate.last_key.is_some_and(|k| k.down) != decision.action.down()
                {
                    return gate.halt("logical key mismatch");
                }
                if startup.take().is_some() && !gate.armed() {
                    gate.halt("restart could not arm")?;
                }
                if gate.armed()
                    && matches!(
                        decision.reason,
                        "unknown-screen" | "stale" | "no-takeoff" | "stationary"
                    )
                {
                    gate.halt(decision.reason)?;
                }
                Ok(())
            })();
            let armed = gate.armed();
            let stopped = gate.stop.is_some();
            let last_key = gate.last_key;
            let processed_us = capture::clock_us();
            decision.timing_us = [
                gpu_end - gpu_start,
                policy_end - policy_start,
                processed_us - policy_end,
            ];
            drop(gate);
            if check_hp && (armed || was_armed) {
                let pose = decision.frame;
                let hp = if focused
                    && pose.active
                    && scene.total_score < 0
                    && scene.overflow == 0
                    && fresh(timestamp, observed)
                {
                    gauge.observe(&scene)
                } else {
                    None
                };
                ending.observe(
                    observed,
                    hp,
                    scene.metres,
                    pose.face.is_some() && pose.feet.is_some(),
                );
                if stopped {
                    let _ = complete.set(ending);
                }
            }
            // Keep startup, occlusion and terminal observations even on early returns.
            // Only enqueue after dispatch and after releasing the watchdog lock.
            if let Some(tx) = &annotations {
                let packet = save_pixels.then(|| Packet {
                    format: Format {
                        source: Size {
                            width: actual.0,
                            height: actual.1,
                        },
                        size,
                    },
                    // The gate's real key dispatches live in frames.csv.
                    sample: Sample {
                        timestamp_us: timestamp,
                        observed_us: observed,
                        edge: scene.edge,
                        ..Sample::default()
                    },
                    rgba: if preview.is_some() {
                        pixels.as_ref().unwrap().clone()
                    } else {
                        pixels.take().unwrap()
                    },
                });
                annotations::Frame {
                    capture_us: timestamp,
                    observed_us: observed,
                    processed_us,
                    focused,
                    starting: startup.is_some(),
                    clicked,
                    armed,
                    last_key,
                    learning: record_learning.then_some(shadow.unwrap_or(decision)),
                    decision,
                    scene: scene.clone(),
                    packet,
                }
                .submit(tx)?;
            }
            applied?;
            let frame_index = index;
            index += 1;
            if startup.is_some() {
                if let Some(button) = clicked {
                    println!("Clicked verified {button:?} button.");
                }
                return Ok(stopped);
            }
            if !was_armed && armed {
                println!("Input enabled. Scan code {scan:#04x}. F12 stops and releases the key.");
            }
            if armed && decision.action.press() {
                trace = Some((decision.action, observed));
            }
            if armed
                && (decision.action == Action::Release && decision.state == State::Suspended
                    || matches!(
                        decision.reason,
                        "settling-hook" | "tracking-hook" | "healing-swing" | "healing-transfer"
                    ))
            {
                println!(
                    "Occlusion  face {:?}  feet {:?}  hook {:?}  healing_y {:?}  hp {}  rush {}",
                    decision.frame.face,
                    decision.frame.feet,
                    decision.frame.hook,
                    decision.frame.healing_y,
                    scene.hp,
                    scene.rush
                );
            }
            // Include the final frame if a guard stopped play during the shot.
            if let Some((action, start)) = trace
                && trace_response(action, observed - start, &decision, &scene)
            {
                trace = None;
            }
            if scene.total_score >= 0 {
                println!("Result score {}", scene.total_score);
            }
            if stopped {
                return Ok(true);
            }
            let elapsed = observed - *first.get_or_insert(observed);
            let status = (decision.state, decision.action, decision.reason);
            if previous.replace(status) != Some(status) {
                println!(
                    "{} ms  {:?}  {:?}  {}  landing {:?}",
                    elapsed / 1000,
                    decision.state,
                    decision.action,
                    decision.reason,
                    decision.landing
                );
            }
            if let (Some(tx), Some(pixels)) = (&preview, pixels) {
                tracker.update(&scene, size, timestamp);
                let info = Info::new(
                    frame_index,
                    elapsed,
                    Some(decision.action.down()),
                    true,
                    &tracker,
                )
                .with_decision(decision, armed);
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
            Ok(decision.state == State::GameOver)
        },
    );
    // Release before waiting on either worker, even on capture errors.
    let stop = {
        let mut gate = guard.lock().unwrap();
        gate.halt(if result.is_err() {
            "capture error"
        } else {
            "session ended"
        })?;
        annotations::Stop {
            reason: gate.stop.unwrap(),
            last_key: gate.last_key,
        }
    };
    println!("Stopped: {}", stop.reason);
    // Preserve the stop reason even if capture failed or the result can't be read.
    // Input is fully shut down before waiting for the result card to settle.
    let mut audit = Audit::default();
    let score = (|| -> Result<Option<i32>> {
        if let Some(writer) = writer {
            audit = writer.finish()?;
        }
        if let Some(display) = display {
            display
                .join()
                .map_err(|_| anyhow::anyhow!("preview worker panicked"))??;
        }
        result?;
        restart::result_after_stop(automatic, stop.reason, || restart::result(window))
    })();
    if let Some(data) = data {
        data.finish(attempt, &stop, score.as_ref().ok().copied().flatten())?;
    }
    Ok((
        AttemptReport {
            attempt,
            score: score?,
            stop: stop.reason.to_string(),
            key_up: !stop.last_key.is_some_and(|k| k.down),
            complete: save_frames && audit.summary.frames > 0,
            frames_blake3: audit.digest(),
            summary: audit.summary,
        },
        audit.tape,
        end.get().copied().unwrap_or_default(),
    ))
}
