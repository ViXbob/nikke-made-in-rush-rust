//! The only keyboard dispatch path. Both the capture callback and an independent
//! watchdog can stop the session. Only the callback can initiate a press.
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, ensure};
use windows_sys::Win32::{
    System::Console::SetConsoleCtrlHandler,
    UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_F8, VK_F12, VK_SPACE,
    },
};

use crate::control::{Action, State, fresh};
use crate::{capture, space::Change};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn stop_signal(_: u32) -> i32 {
    INTERRUPTED.store(true, Ordering::Release);
    1
}

pub(super) struct Console;

impl Console {
    pub fn install() -> Result<Self> {
        INTERRUPTED.store(false, Ordering::Release);
        // SAFETY: the handler only stores to a process-lifetime atomic.
        if unsafe { SetConsoleCtrlHandler(Some(stop_signal), 1) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Self)
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: unregister the function installed by this guard.
        unsafe {
            SetConsoleCtrlHandler(Some(stop_signal), 0);
        }
    }
}

pub(super) fn binding(name: &str) -> Result<u16, String> {
    if name.eq_ignore_ascii_case("space") {
        Ok(VK_SPACE)
    } else if let [key] = name.as_bytes()
        && key.is_ascii_alphabetic()
    {
        Ok(u16::from(key.to_ascii_uppercase()))
    } else {
        Err("use Space or a single letter A-Z".into())
    }
}

pub(super) fn pressed(key: u16) -> bool {
    // SAFETY: query only the high bit, which represents the current state.
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

pub(super) fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Acquire) || pressed(VK_F12)
}

pub(super) fn arm_key() -> bool {
    pressed(VK_F8)
}

pub(super) fn scan_code(key: u16) -> Result<u16> {
    // Space and the supported letters are non-extended keys. Resolve once so
    // even a keyboard layout change cannot redirect the matching release.
    // SAFETY: MapVirtualKeyW takes just the key and translation mode.
    let scan = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) };
    ensure!((1..=0xff).contains(&scan), "no scan code for key {key:#x}");
    Ok(scan as u16)
}

fn event(scan: u16, down: bool) -> KEYBDINPUT {
    KEYBDINPUT {
        wScan: scan,
        dwFlags: KEYEVENTF_SCANCODE | if down { 0 } else { KEYEVENTF_KEYUP },
        ..Default::default()
    }
}

pub(super) fn send(scan: u16, down: bool) -> Result<()> {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: event(scan, down),
        },
    };
    // SAFETY: one initialized keyboard event with the Win32 INPUT size.
    ensure!(
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1,
        "Windows rejected key {} for the selected binding",
        if down { "down" } else { "up" }
    );
    Ok(())
}

pub(super) struct Gate<F: FnMut(bool) -> Result<()>> {
    emit: F,
    enabled: bool,
    armed: bool,
    arm_was_down: bool,
    /// Last successful dispatch, including releases between frames by the watchdog.
    pub last_key: Option<Change>,
    last: Option<u64>,
    pub stop: Option<&'static str>,
}

impl<F: FnMut(bool) -> Result<()>> Gate<F> {
    pub fn new(enabled: bool, emit: F) -> Self {
        Self {
            enabled,
            emit,
            armed: false,
            arm_was_down: true,
            last_key: None,
            last: None,
            stop: None,
        }
    }

    pub fn armed(&self) -> bool {
        self.armed
    }

    fn held(&self) -> bool {
        self.last_key.is_some_and(|key| key.down)
    }

    fn set(&mut self, down: bool) -> Result<()> {
        if self.held() != down {
            (self.emit)(down)?;
            self.last_key = Some(Change {
                at_us: capture::clock_us(),
                down,
            });
        }
        Ok(())
    }

    pub fn halt(&mut self, reason: &'static str) -> Result<()> {
        self.stop.get_or_insert(reason);
        self.armed = false;
        self.set(false)
    }

    pub fn poll(&mut self, now: u64, focused: bool, emergency: bool) -> Result<()> {
        if emergency {
            self.halt("emergency stop")?;
        } else if self.armed && !focused {
            self.halt("focus lost")?;
        } else if self.armed && self.last.is_none_or(|ts| !fresh(ts, now)) {
            self.halt("capture stalled")?;
        }
        Ok(())
    }

    pub fn apply(&mut self, signal: Signal) -> Result<()> {
        let Signal {
            now,
            captured,
            focused,
            emergency,
            arm,
            busy,
            state,
            action,
        } = signal;
        self.poll(now, focused, emergency)?;
        if self.stop.is_some() || !self.enabled {
            return Ok(());
        }
        let start = match arm {
            Arm::Hotkey(down) => {
                let edge = down && !self.arm_was_down;
                self.arm_was_down = down;
                edge
            }
            Arm::Restart => true,
        };
        if !fresh(captured, now) || self.last.is_some_and(|t| captured <= t) {
            if self.armed {
                self.halt("stale frame")?;
            }
            return Ok(());
        }
        self.last = Some(captured);
        if !self.armed {
            // Arming on a grounded idle frame cannot replay a
            // previous preview press or take ownership of a physical hold.
            self.armed =
                start && focused && !busy && state == State::Running && action == Action::Wait;
            return Ok(());
        }
        if state == State::GameOver {
            return self.halt("result screen");
        }
        if state == State::Suspended {
            return self.set(false);
        }
        if action.press() && !self.held() && busy {
            return self.halt("binding already held");
        }
        if action == Action::Hold && !self.held() {
            return self.halt("missed key transition");
        }
        self.set(action.down())
    }
}

impl<F: FnMut(bool) -> Result<()>> Drop for Gate<F> {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

pub(super) enum Arm {
    Hotkey(bool),
    Restart,
}

pub(super) struct Signal {
    pub now: u64,
    pub captured: u64,
    pub focused: bool,
    pub emergency: bool,
    pub arm: Arm,
    pub busy: bool,
    pub state: State,
    pub action: Action,
}

#[cfg(test)]
#[path = "../../../tests/unit/session/keyboard.rs"]
mod tests;
