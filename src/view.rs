//! Optional display and export. Live rendering owns a separate thread and a
//! one-frame queue. All GDI and Media Foundation handles stay on one thread.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};

use anyhow::{Result, bail, ensure};

use crate::recording;
use crate::tracking::Tracker;
use crate::vision::{Scene, Size, kind};

const CANVAS: Size = Size {
    width: 1152,
    height: 768,
};

#[repr(C)]
pub struct Info {
    index: i32,
    ms: i32,
    space: i32,
    live: i32,
    scroll: i32,
    vy: i32,
}

impl Info {
    pub fn new(
        frame: usize,
        elapsed_us: u64,
        space: Option<bool>,
        live: bool,
        tracker: &Tracker,
    ) -> Self {
        let vy = tracker
            .tracks
            .iter()
            .find(|t| t.mark.kind == kind::PLAYER)
            .and_then(|t| t.velocity);
        Self {
            index: frame as i32,
            ms: (elapsed_us / 1000).min(i32::MAX as u64) as i32,
            space: space.map_or(-1, i32::from),
            live: i32::from(live),
            scroll: tracker.scroll.unwrap_or(i32::MIN),
            vy: vy.map_or(i32::MIN, |(_, y)| y),
        }
    }
}

unsafe extern "C" {
    fn rush_view_open(show: bool, movie: *const u16, out: *mut *mut c_void) -> i32;
    fn rush_view_draw(
        view: *mut c_void,
        pixels: *const u8,
        w: i32,
        h: i32,
        scene: *const Scene,
        info: *const Info,
        png: *mut u8,
    ) -> i32;
    fn rush_view_encode(view: *mut c_void, us: i64, duration: i64) -> i32;
    fn rush_view_finish(view: *mut c_void) -> i32;
    fn rush_view_destroy(view: *mut c_void);
}

fn check(hr: i32, action: &str) -> Result<()> {
    ensure!(hr >= 0, "{action} failed (HRESULT 0x{hr:08x})");
    Ok(())
}

pub struct Viewer {
    raw: *mut c_void,
    movie: bool,
    previous: Option<u64>,
}

impl Drop for Viewer {
    fn drop(&mut self) {
        // SAFETY: unique handle, including partially initialized/null handles.
        unsafe {
            rush_view_destroy(self.raw);
        }
    }
}

impl Viewer {
    pub fn new(show: bool, movie: Option<&Path>) -> Result<Self> {
        let mut path = Vec::new();
        if let Some(file) = movie {
            ensure!(!file.exists(), "{} already exists", file.display());
            let abs = std::path::absolute(file)?;
            if let Some(dir) = abs.parent() {
                std::fs::create_dir_all(dir)?;
            }
            path.extend(abs.as_os_str().encode_wide());
            ensure!(!path.contains(&0), "invalid movie path");
            path.push(0);
        }
        let mut viewer = Self {
            raw: ptr::null_mut(),
            movie: movie.is_some(),
            previous: None,
        };
        let filename = if path.is_empty() {
            ptr::null()
        } else {
            path.as_ptr()
        };
        // SAFETY: filename is null or NUL-terminated. Native code copies the
        // path and writes one owned pointer before returning.
        check(
            unsafe { rush_view_open(show, filename, &mut viewer.raw) },
            "initialize preview or MP4",
        )?;
        Ok(viewer)
    }

    fn encode_previous(&mut self, end: Option<u64>) -> Result<()> {
        if let Some(previous) = self.previous.take() {
            let duration = end.map_or(16667, |t| t.saturating_sub(previous).max(1));
            // SAFETY: a previous frame means the sink and canvas are initialized.
            check(
                unsafe { rush_view_encode(self.raw, previous as i64, duration as i64) },
                "encode MP4",
            )?;
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        pixels: &[u8],
        size: Size,
        scene: &Scene,
        info: Info,
        offset: u64,
        png: Option<&Path>,
    ) -> Result<()> {
        ensure!(pixels.len() == size.bytes(), "invalid preview buffer");
        if self.movie {
            ensure!(offset <= 3_600_000_000, "movie duration exceeds one hour");
            self.encode_previous(Some(offset))?;
            self.previous = Some(offset);
        }
        let mut image = png.map(|_| vec![0; CANVAS.bytes()]);
        let dst = image.as_mut().map_or(ptr::null_mut(), |p| p.as_mut_ptr());
        // SAFETY: both image lengths match the dimensions in view.cpp.
        // The call is synchronous and retains no references to Rust data.
        check(
            unsafe {
                rush_view_draw(
                    self.raw,
                    pixels.as_ptr(),
                    size.width as i32,
                    size.height as i32,
                    scene,
                    &info,
                    dst,
                )
            },
            "render overlay",
        )?;
        if let (Some(file), Some(pixel_data)) = (png, image) {
            recording::save_png(file, CANVAS, &pixel_data)?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.encode_previous(None)?;
        // SAFETY: finish consumes the viewer before its handle is destroyed.
        check(unsafe { rush_view_finish(self.raw) }, "finalize MP4")
    }
}

pub struct PreviewFrame {
    pub size: Size,
    pub pixels: Vec<u8>,
    pub scene: Scene,
    pub info: Info,
}

pub type Preview = SyncSender<Box<PreviewFrame>>;
pub fn start() -> (Preview, JoinHandle<Result<()>>) {
    let (tx, rx): (Preview, Receiver<_>) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        // An armed recorder can wait for several minutes. Create the
        // window only when it has a frame to display.
        let mut frames = rx.into_iter().peekable();
        if frames.peek().is_none() {
            return Ok(());
        }
        let mut viewer = Viewer::new(true, None)?;
        for f in frames {
            viewer.draw(&f.pixels, f.size, &f.scene, f.info, 0, None)?;
        }
        viewer.finish()
    });
    (tx, worker)
}
pub fn submit(tx: &Preview, frame: PreviewFrame) -> Result<()> {
    match tx.try_send(Box::new(frame)) {
        Ok(()) | Err(TrySendError::Full(_)) => Ok(()),
        Err(TrySendError::Disconnected(_)) => bail!("preview worker stopped"),
    }
}
