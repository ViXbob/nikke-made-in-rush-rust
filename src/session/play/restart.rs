//! Explicit starts from the event menus or a verified training result.
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use windows_capture::window::Window;
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
            SendInput, VK_LBUTTON, VK_RBUTTON,
        },
        WindowsAndMessaging::{
            GetPhysicalCursorPos, SetForegroundWindow, SetPhysicalCursorPos,
            WindowFromPhysicalPoint,
        },
    },
};

use super::keyboard;
use crate::{
    capture,
    control::{Action, State, fresh},
    physics::REFERENCE,
    vision::{Detector, Input, Scene, Size, menu},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Restart,
    Start,
    SettingsStart,
    Resume,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    Click(Button),
    Arm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    // Only the first attempt of --start may choose an entry screen.
    Identify,
    Training(Option<i32>),
    Settings { opened: u64 },
    AwaitRun { clicked: u64, resume: bool },
}

pub(super) struct Restart {
    phase: Phase,
    candidate: Option<Button>,
    matches: u8,
}

impl Default for Restart {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Restart {
    pub fn automatic() -> Self {
        Self {
            phase: Phase::Identify,
            ..Self::default()
        }
    }

    pub fn new(score: Option<i32>) -> Self {
        Self {
            phase: Phase::Training(score),
            candidate: None,
            matches: 0,
        }
    }

    pub fn advance(
        &mut self,
        scene: &Scene,
        state: State,
        action: Action,
        now: u64,
    ) -> Result<Step> {
        if let Phase::AwaitRun { clicked, resume } = self.phase {
            ensure!(
                now.saturating_sub(clicked) < 12_000_000,
                "no grounded run after startup click"
            );
            // Running requires three supported poses. Old results, loading
            // screens and the countdown cannot arm or request another click.
            let ready = state == State::Running
                && action == Action::Wait
                && scene.total_score < 0
                && scene.training_restart == 0
                && scene.menu == 0
                && scene.overflow == 0
                && if resume {
                    scene.fragments >= 0 && (scene.hp > 0 || scene.rush > 0)
                } else {
                    scene.fragments == 0 && (90..=100).contains(&scene.hp)
                };
            return Ok(if ready { Step::Arm } else { Step::Wait });
        }
        // Commit to a verified training card as soon as it appears.
        // A changing score or disappearing card must never route to START.
        if self.phase == Phase::Identify && scene.total_score >= 0 {
            self.phase = Phase::Training(None);
        }
        let button = match self.phase {
            Phase::Training(score) => {
                ensure!(
                    state == State::GameOver
                        && action == Action::Wait
                        && scene.menu == 0
                        && scene.training_restart == 1
                        && scene.total_score >= 0
                        && scene.overflow == 0
                        && score.is_none_or(|v| v == scene.total_score),
                    "expected a stable MADE IN RUSH training result with a restart button"
                );
                self.phase = Phase::Training(Some(scene.total_score));
                Button::Restart
            }
            Phase::Settings { opened } => {
                let elapsed = now.saturating_sub(opened);
                ensure!(elapsed < 5_000_000, "status settings not recognized");
                // The title can still be visible while the panel slides in.
                if elapsed < 500_000 || scene.menu != menu::SETTINGS {
                    self.matches = 0;
                    return Ok(Step::Wait);
                }
                Button::SettingsStart
            }
            Phase::Identify => match scene.menu {
                menu::TITLE => Button::Start,
                menu::SETTINGS => Button::SettingsStart,
                menu::PAUSE => Button::Resume,
                _ => anyhow::bail!("unrecognized MADE IN RUSH entry screen"),
            },
            Phase::AwaitRun { .. } => unreachable!(),
        };
        if button != Button::Restart {
            ensure!(
                scene.total_score < 0
                    && scene.training_restart == 0
                    && scene.fragments < 0
                    && scene.overflow == 0
                    && state == State::Suspended
                    && action == Action::Wait,
                "conflicting MADE IN RUSH screen signals"
            );
        }
        if self.candidate.replace(button) != Some(button) {
            self.matches = 0;
        }
        self.matches += 1;
        if self.matches < 5 {
            return Ok(Step::Wait);
        }
        self.phase = if button == Button::Start {
            Phase::Settings { opened: now }
        } else {
            Phase::AwaitRun {
                clicked: now,
                resume: button == Button::Resume,
            }
        };
        Ok(Step::Click(button))
    }
}

/// Scrolling can stop before the score appears. Only a verified training
/// card can pass a score back to the batch loop after input has stopped.
pub(super) fn result_after_stop(
    automatic: bool,
    reason: &str,
    verify: impl FnOnce() -> Result<Option<i32>>,
) -> Result<Option<i32>> {
    if !automatic || !matches!(reason, "unknown-screen" | "result screen" | "stationary") {
        return Ok(None);
    }
    let score = verify()?;
    if score.is_none() {
        println!("No stable training result. Ending the session.");
    }
    Ok(score)
}

/// A result transition often hides the HUD before rendering the score.
/// Only read frames here. The next attempt independently verifies the same
/// training card and never refocuses a window that lost foreground.
pub(super) fn result(window: Window) -> Result<Option<i32>> {
    let result = Arc::new(OnceLock::new());
    let found = Arc::clone(&result);
    let mut detector = None;
    let mut stable = None;
    let stopped = move || keyboard::interrupted() || !capture::focused(window);
    capture::run(
        window,
        Duration::from_secs(6),
        None,
        stopped,
        move |frame| {
            if stopped() {
                return Ok(true);
            }
            ensure!(
                Size::normalized(frame.width(), frame.height())? == REFERENCE,
                "result window resized"
            );
            if detector.is_none() {
                detector = Some(Detector::new(REFERENCE, Some(frame))?);
            }
            let scene = detector
                .as_mut()
                .unwrap()
                .detect(Input::Live(frame), None)?;
            let t = u64::try_from(frame.timestamp()?.Duration)? / 10;
            if !fresh(t, capture::clock_us())
                || scene.training_restart != 1
                || scene.total_score < 0
                || scene.overflow != 0
            {
                stable = None;
            } else if let Some((score, start)) = stable
                && score == scene.total_score
            {
                // The buttons can be drawn before the result animation
                // accepts input. Do not click while the card is settling.
                if t.saturating_sub(start) >= 2_000_000 {
                    let _ = found.set(score);
                    return Ok(true);
                }
            } else {
                stable = Some((scene.total_score, t));
            }
            Ok(false)
        },
    )?;
    Ok(result.get().copied().filter(|_| !stopped()))
}

pub(super) fn focus(window: Window) -> Result<()> {
    if !capture::focused(window) {
        // An elevated process can start while Windows is still switching
        // back from the UAC desktop. Let the transition settle before our
        // one foreground request. No key or mouse input is enabled here.
        let settle = Instant::now() + Duration::from_millis(250);
        while !capture::focused(window) && Instant::now() < settle {
            ensure!(!keyboard::interrupted(), "startup interrupted");
            thread::sleep(Duration::from_millis(20));
        }
    }
    if !capture::focused(window) {
        // SAFETY: request foreground for the selected game window once.
        unsafe { SetForegroundWindow(window.as_raw_hwnd()) };
        // Windows can decline the request. Give the user time to focus
        // the game manually before startup. Never reacquire during play.
        let end = Instant::now() + Duration::from_secs(20);
        while !capture::focused(window) && Instant::now() < end {
            ensure!(!keyboard::interrupted(), "startup interrupted");
            thread::sleep(Duration::from_millis(20));
        }
    }
    ensure!(
        capture::focused(window) && !keyboard::interrupted(),
        "NIKKE did not take focus"
    );
    Ok(())
}

fn target(rect: RECT, size: (u32, u32), button: Button) -> Result<POINT> {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    ensure!(
        w > 0 && h > 0 && (w as u32, h as u32) == size,
        "capture and window bounds differ"
    );
    let (x, y) = match button {
        Button::Restart => (552, 657),
        Button::Start => (480, 560),
        Button::SettingsStart => (480, 684),
        // Close the pause panel. Neither of its bottom buttons resumes.
        Button::Resume => (644, 273),
    };
    Ok(POINT {
        x: rect.left + w * x / 960,
        y: rect.top + h * y / 740,
    })
}

pub(super) fn click(window: Window, size: (u32, u32), captured: u64, button: Button) -> Result<()> {
    // DWM uses physical pixels. Match its coordinate space for hit testing
    // even when Windows virtualizes the capture worker's desktop at 200%.
    // SAFETY: the previous context is restored on this thread on all returns.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    ensure!(
        !previous.is_null(),
        "cannot enter physical screen coordinates"
    );
    let result = click_physical(window, size, captured, button);
    unsafe { SetThreadDpiAwarenessContext(previous) };
    result
}

fn click_physical(window: Window, size: (u32, u32), captured: u64, button: Button) -> Result<()> {
    let hwnd = window.as_raw_hwnd();
    let mut rect = RECT::default();
    // SAFETY: DWM writes a RECT in physical pixels, matching the capture.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
    };
    ensure!(hr >= 0, "cannot read NIKKE window bounds");
    let point = target(rect, size, button)?;
    let valid = || {
        ensure!(
            capture::focused(window) && !keyboard::interrupted(),
            "restart lost focus or interrupted"
        );
        ensure!(
            !keyboard::pressed(VK_LBUTTON) && !keyboard::pressed(VK_RBUTTON),
            "mouse button already down"
        );
        ensure!(fresh(captured, capture::clock_us()), "stale restart frame");
        // SAFETY: the query does not dereference the window handle.
        ensure!(
            unsafe { WindowFromPhysicalPoint(point) } == hwnd,
            "restart is covered at ({}, {})",
            point.x,
            point.y
        );
        Ok::<_, anyhow::Error>(())
    };
    valid()?;
    let mut cursor = POINT::default();
    // SAFETY: move to the verified in-window point, then reject any clipping or movement.
    ensure!(
        unsafe {
            SetPhysicalCursorPos(point.x, point.y) != 0 && GetPhysicalCursorPos(&mut cursor) != 0
        } && (cursor.x, cursor.y) == (point.x, point.y),
        "restart target changed"
    );
    valid()?;
    let mouse = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let events = [mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)];
    // SAFETY: both events are initialized and contiguous. Only retry a
    // missing release after a partial dispatch, never the click.
    let sent = unsafe { SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32) };
    if sent == 1 {
        unsafe { SendInput(1, &events[1], size_of::<INPUT>() as i32) };
    }
    ensure!(sent == 2, "Windows rejected the restart click");
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/session/restart.rs"]
mod tests;
