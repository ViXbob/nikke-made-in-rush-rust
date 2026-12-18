use std::io;
use std::mem::size_of;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SPACE},
        WindowsAndMessaging::{GetForegroundWindow, IsIconic},
    },
};

// Match executable names using the OS process list. No access to game memory.
fn nikke_pids() -> Result<Vec<u32>> {
    let mut pids = Vec::new();
    // SAFETY: entry has the requested ABI size. The snapshot stays open during
    // enumeration, and is closed exactly once on the successful creation path.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry);
        while found != 0 {
            let name = entry.szExeFile.split(|&ch| ch == 0).next().unwrap();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("nikke.exe") {
                pids.push(entry.th32ProcessID);
            }
            found = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    Ok(pids)
}

pub fn game_window() -> Result<Window> {
    let pids = nikke_pids()?;
    ensure!(!pids.is_empty(), "nikke.exe is not running");
    let window = Window::enumerate()?
        .into_iter()
        .filter(|w| w.process_id().is_ok_and(|id| pids.contains(&id)))
        .max_by_key(|w| i64::from(w.width().unwrap_or(0)) * i64::from(w.height().unwrap_or(0)))
        .context("no NIKKE window visible on this desktop")?;
    // SAFETY: the handle comes from EnumWindows. IsIconic only queries it.
    ensure!(
        unsafe { IsIconic(window.as_raw_hwnd()) } == 0,
        "restore the NIKKE window first"
    );
    Ok(window)
}

type OnFrame = Box<dyn FnMut(&mut Frame<'_>) -> Result<bool> + Send>;
struct Handler(OnFrame);

impl GraphicsCaptureApiHandler for Handler {
    type Flags = OnFrame;
    type Error = anyhow::Error;

    fn new(ctx: Context<OnFrame>) -> Result<Self> {
        Ok(Self(ctx.flags))
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame<'_>,
        control: InternalCaptureControl,
    ) -> Result<()> {
        if (self.0)(frame)? {
            control.stop();
        }
        Ok(())
    }
}

pub fn focused(window: Window) -> bool {
    // SAFETY: querying the HWND does not transfer ownership.
    unsafe { GetForegroundWindow() == window.as_raw_hwnd() }
}

pub fn space_down(window: Window) -> Option<bool> {
    if !focused(window) {
        return None;
    }
    // SAFETY: only query Space's high bit while NIKKE has focus.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_SPACE)) } < 0;
    focused(window).then_some(down)
}

pub fn clock_us() -> u64 {
    let (mut ticks, mut frequency) = (0, 0);
    // SAFETY: both pointers refer to writable i64 values. Windows capture
    // uses this same monotonic clock for SystemRelativeTime.
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut frequency);
    }
    (i128::from(ticks) * 1_000_000 / i128::from(frequency)) as u64
}

pub fn run(
    window: Window,
    duration: Duration,
    mut on_frame: impl FnMut(&mut Frame<'_>) -> Result<bool> + Send + 'static,
) -> Result<()> {
    let seen = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&seen);
    let settings = Settings::new(
        window,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        Box::new(move |frame: &mut Frame<'_>| {
            let done = on_frame(frame)?;
            signal.store(true, Ordering::Release);
            Ok(done)
        }) as OnFrame,
    );
    let session = Handler::start_free_threaded(settings)?;
    let started = Instant::now();
    let mut first = None;
    while !session.is_finished() {
        if seen.load(Ordering::Acquire) {
            if first.get_or_insert_with(Instant::now).elapsed() >= duration {
                session.stop()?;
                return Ok(());
            }
        } else if started.elapsed() >= Duration::from_secs(15) {
            session.stop()?;
            bail!("timed out waiting for a NIKKE frame");
        }
        thread::sleep(Duration::from_millis(20));
    }
    session.wait()?;
    ensure!(
        seen.load(Ordering::Acquire),
        "NIKKE closed before capture started"
    );
    Ok(())
}
