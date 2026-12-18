//! One live session. Only an explicitly armed play command can own a key.
mod keyboard;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use clap::Args;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;

use super::live::{Cadence, Stats};
use crate::control::{Action, Controller, State};
use crate::physics::REFERENCE;
use crate::tracking::Tracker;
use crate::view::{self, Info, PreviewFrame};
use crate::vision::{Detector, Input, Size};
use crate::{capture, space};
use keyboard::{Gate, Signal};

#[derive(Args)]
pub struct PlayOptions {
    /// Session length, including time spent previewing or waiting for F8.
    #[arg(long, default_value_t = 180, value_parser = clap::value_parser!(u32).range(1..=600))]
    seconds: u32,
    /// Show live detections and proposed actions in a separate window.
    #[arg(long)]
    preview: bool,
    /// Allow F8 to arm while grounded in focused NIKKE. F12 stops the session.
    #[arg(long)]
    send_input: bool,
    /// Shared jump and grapple binding. Defaults to Space. Also accepts A-Z.
    #[arg(long, requires = "send_input", value_parser = keyboard::binding)]
    key: Option<u16>,
}

pub fn run(options: PlayOptions) -> Result<()> {
    let window = capture::game_window()?;
    let enabled = options.send_input;
    if enabled {
        space::check_access(window)?;
    }
    let _console = keyboard::Console::install()?;
    let key = options.key.unwrap_or(VK_SPACE);
    let scan = keyboard::scan_code(key)?;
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
    let mut jump_at = None;
    let mut source = None;
    let (preview, display) = options.preview.then(view::start).unzip();
    if enabled {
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
                gate.apply(Signal {
                    now: capture::clock_us(),
                    captured: timestamp,
                    focused: focused && capture::focused(window),
                    emergency: keyboard::interrupted(),
                    arm: enabled && keyboard::arm_key(),
                    busy: enabled && focused && keyboard::pressed(key),
                    state: decision.state,
                    action: decision.action,
                })?;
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
            if armed && decision.action == Action::Jump {
                jump_at = Some(observed);
            }
            // Keep the final sample even when the no-takeoff guard stopped play.
            if let Some(start) = jump_at {
                let dt = observed - start;
                let pose = decision.frame;
                println!(
                    "Takeoff +{} ms  face_y {:?}  feet_y {:?}  {}",
                    dt / 1000,
                    pose.face.map(|p| p.1),
                    pose.feet.map(|p| p.1),
                    decision.reason
                );
                if dt >= 200_000 || stopped {
                    jump_at = None;
                }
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
    result
}
