//! One live session. Only an explicitly armed play command can own a key.
mod keyboard;
mod restart;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use clap::Args;
use windows_capture::window::Window;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;

use super::live::{Cadence, Stats};
use crate::control::{Action, Controller, Decision, State, fresh};
use crate::physics::REFERENCE;
use crate::tracking::Tracker;
use crate::view::{self, Info, PreviewFrame};
use crate::vision::{Detector, Input, Scene, Size};
use crate::{capture, space};
use keyboard::{Arm, Gate, Signal};
use restart::{Restart, Step};

#[derive(Args, Clone, Copy)]
pub struct PlayOptions {
    /// Seconds per attempt, including preview and arming time.
    #[arg(long, default_value_t = 180, value_parser = clap::value_parser!(u32).range(1..=600))]
    seconds: u32,
    /// Show live detections and proposed actions in a separate window.
    #[arg(long)]
    preview: bool,
    /// Allow F8 to arm while grounded in focused NIKKE. F12 stops the session.
    #[arg(long)]
    send_input: bool,
    /// Focus NIKKE and restart from a verified training result without F8.
    #[arg(long, requires = "send_input")]
    restart: bool,
    /// Maximum training attempts (1-3). Stop early at 200,000 points.
    #[arg(long, requires = "restart", value_parser = clap::value_parser!(u32).range(1..=3))]
    runs: Option<u32>,
    /// Shared jump and grapple binding. Defaults to Space. Also accepts A-Z.
    #[arg(long, requires = "send_input", value_parser = keyboard::binding)]
    key: Option<u16>,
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
        decision.reason == "attached" || decision.action == Action::Release
    }
}

pub fn run(options: PlayOptions) -> Result<()> {
    let window = capture::game_window()?;
    let enabled = options.send_input;
    if enabled {
        space::check_access(window)?;
    }
    let _console = keyboard::Console::install()?;
    if options.restart {
        restart::focus(window)?;
    }
    let runs = options.runs.unwrap_or(1);
    let mut previous_score = None;
    for attempt in 1..=runs {
        if options.restart {
            println!("Training attempt {attempt}/{runs}");
        }
        let reason = play_once(window, options, previous_score)?;
        if !options.restart || !matches!(reason, "unknown-screen" | "result screen") {
            break;
        }
        // Input is fully shut down before reading the result. No keyboard
        // or mouse action is allowed while waiting for the card to settle.
        let Some(score) = restart::result(window)? else {
            println!("No stable training result. Ending the session.");
            break;
        };
        println!("Training result {attempt}/{runs}  score {score}");
        if score >= 200_000 {
            println!("Phase 4 target reached.");
            break;
        }
        previous_score = Some(score);
    }
    Ok(())
}

fn play_once(
    window: Window,
    options: PlayOptions,
    previous_score: Option<i32>,
) -> Result<&'static str> {
    let enabled = options.send_input;
    let key = options.key.unwrap_or(VK_SPACE);
    let scan = keyboard::scan_code(key)?;
    let mut startup = options.restart.then(|| Restart::new(previous_score));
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
    let mut controller = Controller::default();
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
    if options.restart {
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
            if options.restart && !capture::focused(window) {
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
            let mut pixels = preview.as_ref().map(|_| vec![0; size.bytes()]);
            let scene = detector
                .as_mut()
                .unwrap()
                .detect(Input::Live(frame), pixels.as_deref_mut())?;
            let focused = capture::focused(window);
            let decision = controller.step(&scene, timestamp, observed, focused);
            let (armed, newly_armed, stopped) = {
                let mut gate = output.lock().unwrap();
                if Instant::now() >= deadline {
                    gate.halt("time limit")?;
                    return Ok(true);
                }
                let was_armed = gate.armed();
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
                        Step::Wait => return Ok(false),
                        Step::Click => {
                            restart::click(window, actual, timestamp)?;
                            println!(
                                "Clicked training restart once. Previous score {}",
                                scene.total_score
                            );
                            return Ok(false);
                        }
                        Step::Arm => Arm::Restart,
                    }
                } else {
                    Arm::Hotkey(enabled && !options.restart && keyboard::arm_key())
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
                (
                    gate.armed(),
                    !was_armed && gate.armed(),
                    gate.stop.is_some(),
                )
            };
            if newly_armed {
                println!("Input enabled. Scan code {scan:#04x}. F12 stops and releases the key.");
            }
            if armed && decision.action.press() {
                trace = Some((decision.action, observed));
            }
            if armed
                && (decision.action == Action::Release && decision.state == State::Suspended
                    || decision.reason == "tracking-hook")
            {
                println!(
                    "Occlusion  face {:?}  feet {:?}  hook {:?}  hp {}  rush {}",
                    decision.frame.face,
                    decision.frame.feet,
                    decision.frame.hook,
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
                let info = Info::new(index, elapsed, Some(decision.action.down()), true, &tracker)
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
            index += 1;
            Ok(decision.state == State::GameOver)
        },
    );
    // Release before waiting on display shutdown, even on capture errors.
    let reason = {
        let mut gate = guard.lock().unwrap();
        gate.halt("session ended")?;
        gate.stop.unwrap()
    };
    println!("Stopped: {reason}");
    if let Some(display) = display {
        display
            .join()
            .map_err(|_| anyhow::anyhow!("preview worker panicked"))??;
    }
    result.map(|()| reason)
}
