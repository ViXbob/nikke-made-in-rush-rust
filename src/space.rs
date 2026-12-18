//! Foreground-scoped Space timing. The capture thread samples this timeline
//! independently of the thread receiving Windows keyboard messages.
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use windows_capture::window::Window;
use windows_sys::{
    Win32::{
        Foundation::{HANDLE, HWND, WAIT_FAILED},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{
            Input::{
                GetRawInputData, KeyboardAndMouse::VK_SPACE, RAWINPUT, RAWINPUTDEVICE,
                RAWINPUTHEADER, RAWKEYBOARD, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
                RIM_TYPEKEYBOARD, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_MESSAGE,
                MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW,
                QS_ALLINPUT, RI_KEY_BREAK, WM_INPUT,
            },
        },
    },
    core::w,
};

use crate::capture::{clock_us, focused};

fn elevated(process: HANDLE) -> Result<bool> {
    let mut token = ptr::null_mut();
    // SAFETY: the caller holds a process handle. We only query its token.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error()).context("query process token");
    }
    // SAFETY: a successful OpenProcessToken returns an owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut info = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: info has the required type and size for TokenElevation.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            ptr::from_mut(&mut info).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error()).context("query process elevation");
    }
    Ok(info.TokenIsElevated != 0)
}

fn check_access(target: Window) -> Result<()> {
    // SAFETY: GetCurrentProcess returns a borrowed pseudo-handle.
    if elevated(unsafe { GetCurrentProcess() })? {
        return Ok(());
    }
    let pid = target.process_id()?;
    // SAFETY: only request metadata for the selected window's process.
    let game = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if game.is_null() {
        return Err(io::Error::last_os_error()).context("query NIKKE process");
    }
    // SAFETY: a non-null OpenProcess result is owned by this caller.
    let game = unsafe { OwnedHandle::from_raw_handle(game) };
    ensure!(
        !elevated(game.as_raw_handle())?,
        "NIKKE runs as administrator. This standard process can miss Space events. \
         Run both at standard permissions if possible, or run rush.exe from an administrator terminal. \
         For recording without Space, add --video-only to capture --record FILE."
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub at_us: u64,
    pub down: bool,
}

#[derive(Default)]
struct State {
    active: bool,
    held: bool,
    changes: Vec<Change>,
}

impl State {
    fn focus(&mut self, active: bool) {
        self.active = active;
        if !active {
            // Keep already observed transitions. Never invent a release on blur.
            self.held = false;
        }
    }

    fn input(&mut self, key: RAWKEYBOARD, at_us: u64) {
        if !self.active || key.VKey != VK_SPACE {
            return;
        }
        let down = u32::from(key.Flags) & RI_KEY_BREAK == 0;
        if down != self.held {
            self.held = down;
            self.changes.push(Change { at_us, down });
        }
    }
}

#[derive(Clone, Default)]
pub struct Timeline(Arc<Mutex<State>>);

impl Timeline {
    // Keep the trigger and all subsequent transitions, including a release
    // that arrived before the first captured frame.
    pub fn ready_on_press(&self) -> bool {
        let mut state = self.0.lock().unwrap();
        if !state.active {
            state.changes.clear();
            return false;
        }
        let skip = state.changes.iter().take_while(|c| !c.down).count();
        state.changes.drain(..skip);
        !state.changes.is_empty()
    }

    pub fn take(&self) -> (Option<bool>, Vec<Change>) {
        let mut state = self.0.lock().unwrap();
        let held = state.active.then_some(state.held);
        (held, std::mem::take(&mut state.changes))
    }
}

// This message-only window is owned and polled by the creating thread.
// Registration is process-local and never suppresses the game's keyboard input.
pub struct Reader {
    target: Window,
    sink: HWND,
    registered: bool,
    pub timeline: Timeline,
}

impl Reader {
    pub fn new(target: Window) -> Result<Self> {
        check_access(target).context("cannot verify Space input access")?;
        // SAFETY: STATIC is a system class. HWND_MESSAGE creates no UI.
        let sink = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if sink.is_null() {
            return Err(io::Error::last_os_error()).context("create Space receiver");
        }
        Ok(Self {
            target,
            sink,
            registered: false,
            timeline: Timeline::default(),
        })
    }

    fn register(&mut self, active: bool) -> Result<()> {
        if active == self.registered {
            return Ok(());
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: 1, // Generic Desktop
            usUsage: 6,     // Keyboard
            dwFlags: if active {
                RIDEV_INPUTSINK
            } else {
                RIDEV_REMOVE
            },
            hwndTarget: if active { self.sink } else { ptr::null_mut() },
        };
        // SAFETY: device has the documented size and the sink lives until drop.
        if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
            return Err(io::Error::last_os_error()).context("update Space event registration");
        }
        self.registered = active;
        self.timeline.0.lock().unwrap().focus(active);
        Ok(())
    }

    fn receive(&self, message: &MSG) -> Result<()> {
        // Recheck the target before decoding a queued event. Discard every
        // non-Space packet immediately, without retaining codes or text.
        if !self.registered || !focused(self.target) {
            return Ok(());
        }
        let mut packet = RAWINPUT::default();
        let mut bytes = size_of::<RAWINPUT>() as u32;
        // SAFETY: this WM_INPUT was dequeued for our window. The system
        // validates its handle and the output capacity before writing.
        let written = unsafe {
            GetRawInputData(
                message.lParam as _,
                RID_INPUT,
                ptr::from_mut(&mut packet).cast(),
                &mut bytes,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if written == u32::MAX {
            return Err(io::Error::last_os_error()).context("read Space event");
        }
        if packet.header.dwType == RIM_TYPEKEYBOARD
            && written as usize >= size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>()
        {
            // SAFETY: the packet type and length identify the keyboard union member.
            let key = unsafe { packet.data.keyboard };
            if key.VKey == VK_SPACE && focused(self.target) {
                self.timeline.0.lock().unwrap().input(key, clock_us());
            }
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<()> {
        self.register(focused(self.target))?;
        // SAFETY: no handles are supplied. Wake for keyboard input or
        // periodically to unregister as soon as the target loses focus.
        let status = unsafe {
            MsgWaitForMultipleObjectsEx(0, ptr::null(), 4, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if status == WAIT_FAILED {
            return Err(io::Error::last_os_error()).context("wait for Space events");
        }
        self.register(focused(self.target))?;
        let mut msg = MSG::default();
        // SAFETY: the window was created on this thread and is still alive.
        while unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message != WM_INPUT || msg.hwnd != self.sink {
                // SAFETY: msg came from this thread's message queue.
                unsafe {
                    DispatchMessageW(&msg);
                }
                continue;
            }
            let result = self.receive(&msg);
            // SAFETY: let Windows perform the standard cleanup after reading the packet.
            unsafe {
                DefWindowProcW(msg.hwnd, msg.message, msg.wParam, msg.lParam);
            }
            result?;
        }
        Ok(())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.register(false);
        // SAFETY: only the creating thread owns this window.
        unsafe {
            DestroyWindow(self.sink);
        }
    }
}

pub fn check(window: Window) -> Result<()> {
    let mut reader = Reader::new(window)?;
    let start = Instant::now();
    let mut pressed = None;
    let mut announced = false;
    println!("Waiting for NIKKE. Press and release Space with the game active.");
    while start.elapsed() < Duration::from_secs(180) {
        reader.poll()?;
        let (state, changes) = reader.timeline.take();
        if state.is_none() {
            pressed = None;
            continue;
        }
        if !announced {
            println!("NIKKE is active. Listening for Space.");
            announced = true;
        }
        for change in changes {
            if change.down {
                println!("Space pressed.");
                pressed = Some(change.at_us);
            } else if let Some(down) = pressed {
                println!(
                    "Space down and up confirmed, held for {:.2} ms",
                    (change.at_us - down) as f64 / 1000.0
                );
                return Ok(());
            }
        }
    }
    ensure!(announced, "NIKKE never received focus");
    bail!("no complete Space press and release was observed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(down: bool) -> RAWKEYBOARD {
        RAWKEYBOARD {
            VKey: VK_SPACE,
            Flags: if down { 0 } else { RI_KEY_BREAK as u16 },
            ..Default::default()
        }
    }

    #[test]
    fn trigger_keeps_a_complete_tap_between_frames() {
        let timeline = Timeline::default();
        {
            let mut state = timeline.0.lock().unwrap();
            state.focus(true);
            state.input(space(true), 10);
        }
        // The key was already held at the end of warm-up.
        timeline.take();
        timeline.0.lock().unwrap().input(space(false), 120);
        assert!(!timeline.ready_on_press());
        {
            let mut state = timeline.0.lock().unwrap();
            state.input(space(true), 1000);
            state.input(space(false), 6500);
        }
        assert!(timeline.ready_on_press());
        assert_eq!(
            timeline.take(),
            (
                Some(false),
                vec![
                    Change {
                        at_us: 1000,
                        down: true
                    },
                    Change {
                        at_us: 6500,
                        down: false
                    },
                ]
            )
        );
        assert!(!timeline.ready_on_press());
    }

    #[test]
    fn long_hold_ignores_repeat_and_preserves_state_across_frames() {
        let timeline = Timeline::default();
        {
            let mut state = timeline.0.lock().unwrap();
            state.focus(true);
            state.input(space(true), 100);
            state.input(space(true), 400100);
        }
        assert_eq!(
            timeline.take(),
            (
                Some(true),
                vec![Change {
                    at_us: 100,
                    down: true
                }]
            )
        );
        assert_eq!(timeline.take(), (Some(true), vec![]));
        timeline.0.lock().unwrap().input(space(false), 500100);
        assert_eq!(
            timeline.take(),
            (
                Some(false),
                vec![Change {
                    at_us: 500100,
                    down: false
                }]
            )
        );
    }

    #[test]
    fn ignores_other_keys_and_resets_hold_on_focus_loss() {
        let timeline = Timeline::default();
        {
            let mut state = timeline.0.lock().unwrap();
            state.input(space(true), 1);
            state.focus(true);
            state.input(
                RAWKEYBOARD {
                    VKey: 0x41,
                    ..Default::default()
                },
                2,
            );
            state.input(space(true), 3);
            state.focus(false);
            state.input(space(false), 4);
        }
        assert_eq!(
            timeline.take(),
            (
                None,
                vec![Change {
                    at_us: 3,
                    down: true
                }]
            )
        );
        let mut state = timeline.0.lock().unwrap();
        state.focus(true);
        state.input(space(false), 5);
        assert!(!state.held);
        assert!(state.changes.is_empty());
    }
}
