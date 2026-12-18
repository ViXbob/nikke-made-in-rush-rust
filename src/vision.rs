use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use anyhow::{Result, bail, ensure};
use windows_capture::frame::Frame;
use windows_core::Interface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub fn validate(self) -> Result<Self> {
        ensure!(
            (128..=1920).contains(&self.width) && (128..=2160).contains(&self.height),
            "unsupported analysis size {self:?}"
        );
        Ok(self)
    }

    pub fn normalized(width: u32, height: u32) -> Result<Self> {
        ensure!(
            (128..=16384).contains(&width) && (128..=16384).contains(&height),
            "invalid source dimensions {width}x{height}"
        );
        let w = width.min(960);
        Self {
            width: w,
            height: (height * w + width / 2) / width,
        }
        .validate()
    }

    pub fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Edge {
    pub left: i32,
    pub right: i32,
    pub y: i32,
    pub support: i32,
}

pub mod kind {
    pub const PLAYER: i32 = 1;
    pub const FEET: i32 = 2;
    pub const FLOOR: i32 = 3;
    pub const GAP: i32 = 4;
    pub const LASER: i32 = 5;
    pub const ANCHOR: i32 = 6;
    pub const HOOK: i32 = 7;
    pub const GOLD: i32 = 8;
    pub const SILVER: i32 = 9;
    pub const FRAGMENT: i32 = 10;
    pub const SHIELD: i32 = 11;
    pub const MAGNET: i32 = 12;
    pub const BUBBLE: i32 = 13;
    pub fn name(kind: i32) -> &'static str {
        match kind {
            PLAYER => "player",
            FEET => "feet",
            FLOOR => "floor",
            GAP => "gap",
            LASER => "laser",
            ANCHOR => "anchor",
            HOOK => "hook",
            GOLD => "gold",
            SILVER => "silver",
            FRAGMENT => "fragment",
            SHIELD => "shield",
            MAGNET => "magnet",
            BUBBLE => "bubble",
            _ => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(C)]
pub struct Mark {
    pub kind: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub quality: i32,
}

impl Mark {
    pub fn center(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Scene {
    pub edge: Edge,
    pub hp: i32,
    pub rush: i32,
    pub fragments: i32,
    pub metres: i32,
    pub gold: i32,
    pub silver: i32,
    pub total_score: i32,
    count: i32,
    pub overflow: i32,
    marks: [Mark; 128],
}
const _: () = assert!(size_of::<Scene>() == 3124);

impl Scene {
    pub fn objects(&self) -> &[Mark] {
        &self.marks[..self.count as usize]
    }
    pub fn find(&self, kind: i32) -> Option<Mark> {
        self.objects().iter().copied().find(|m| m.kind == kind)
    }
    fn normalize(&mut self, size: Size) {
        self.count = self.count.clamp(0, self.marks.len() as i32);
        let (w, h) = (size.width as i32, size.height as i32);
        let x = |u: i32| ((w * 370 + (u - 480) * h + 370) / 740).clamp(0, w);
        let y = |v: i32| ((v * h + 370) / 740).clamp(0, h);
        let marks = &mut self.marks[..self.count as usize];
        for m in marks.iter_mut() {
            m.left = x(m.left);
            m.right = x(m.right);
            m.top = y(m.top);
            m.bottom = y(m.bottom);
        }
        // Atomic insertion order varies by GPU scheduling.
        marks.sort_unstable();
        if self.fragments < 0 {
            self.gold = -1;
            self.silver = -1;
            self.metres = -1;
        }
    }
}

unsafe extern "C" {
    fn rush_create(
        w: i32,
        h: i32,
        source: *mut c_void,
        ptx: *const u8,
        out: *mut *mut c_void,
    ) -> *const c_char;
    fn rush_destroy(device: *mut c_void);
    fn rush_detect(
        device: *mut c_void,
        source: *mut c_void,
        input: *const u8,
        save: *mut u8,
        scene: *mut Scene,
    ) -> *const c_char;
}

pub struct Detector {
    handle: *mut c_void,
    size: Size,
}

// SAFETY: the detector is uniquely owned, every native call selects its CUDA
// device, and the D3D context is only used inside serialized frame callbacks.
unsafe impl Send for Detector {}

impl Drop for Detector {
    fn drop(&mut self) {
        // SAFETY: the native destructor accepts null and partial initialization.
        unsafe { rush_destroy(self.handle) }
    }
}

fn check(error: *const c_char) -> Result<()> {
    if !error.is_null() {
        // SAFETY: the native call returns a NUL-terminated string valid until
        // the next call on this thread. Copy it before returning.
        bail!("{}", unsafe { CStr::from_ptr(error) }.to_string_lossy());
    }
    Ok(())
}

impl Detector {
    pub fn new(size: Size, frame: Option<&Frame<'_>>) -> Result<Self> {
        let size = size.validate()?;
        let source = frame.map_or(ptr::null_mut(), |f| f.as_raw_texture().as_raw());
        let mut detector = Self {
            handle: ptr::null_mut(),
            size,
        };
        // SAFETY: source is null or a borrowed ID3D11Texture2D for this call.
        let ptx = include_bytes!(concat!(env!("OUT_DIR"), "/terrain.ptx"));
        check(unsafe {
            rush_create(
                size.width as i32,
                size.height as i32,
                source,
                ptx.as_ptr(),
                &mut detector.handle,
            )
        })?;
        Ok(detector)
    }

    pub fn detect(&mut self, input: Input<'_>, save: Option<&mut [u8]>) -> Result<Scene> {
        let (source, pixels) = match input {
            Input::Live(frame) => (frame.as_raw_texture().as_raw(), ptr::null()),
            Input::Replay(data) => {
                ensure!(
                    data.len() == self.size.bytes(),
                    "incorrect replay frame size"
                );
                (ptr::null_mut(), data.as_ptr())
            }
        };
        let out = if let Some(buffer) = save {
            ensure!(
                buffer.len() == self.size.bytes(),
                "incorrect capture buffer size"
            );
            buffer.as_mut_ptr()
        } else {
            ptr::null_mut()
        };
        // SAFETY: Scene contains only integers. A zeroed scene has no objects.
        let mut scene: Scene = unsafe { std::mem::zeroed() };
        // SAFETY: all buffers have the exact size checked above, and detect
        // finishes copying before the frame and slice borrows expire.
        check(unsafe { rush_detect(self.handle, source, pixels, out, &mut scene) })?;
        scene.normalize(self.size);
        Ok(scene)
    }
}

pub enum Input<'a> {
    Live(&'a Frame<'a>),
    Replay(&'a [u8]),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_native_and_untrusted_sizes() {
        assert_eq!(
            Size::normalized(2764, 2130).unwrap(),
            Size {
                width: 960,
                height: 740
            }
        );
        assert!(Size::normalized(0, 0).is_err());
        assert!(Size::normalized(u32::MAX, 2048).is_err());
        assert!(Size::normalized(128, 16384).is_err());
    }

    #[test]
    fn gpu_detects_lit_and_dimmed_platforms_and_rejects_partial_stripes() -> Result<()> {
        let size = Size {
            width: 320,
            height: 260,
        };
        let mut detector = Detector::new(size, None)?;
        let mut pixels = vec![0; size.bytes()];
        assert_eq!(
            detector.detect(Input::Replay(&pixels), None)?.edge,
            Edge::default()
        );
        assert!(
            detector
                .detect(Input::Replay(&pixels[..128]), None)
                .is_err()
        );
        for scale in [1, 2] {
            pixels.fill(0);
            for y in 205..=210 {
                let color = if y == 205 || y == 210 {
                    [100 * scale, 78 * scale, 32 * scale, 255]
                } else {
                    [68 * scale, 24 * scale, 13 * scale, 255]
                };
                for x in 30..190 {
                    if (84..88).contains(&x) {
                        continue;
                    }
                    let i = (y * 320 + x) * 4;
                    pixels[i..i + 4].copy_from_slice(&color);
                }
                if y == 205 {
                    assert_eq!(
                        detector.detect(Input::Replay(&pixels), None)?.edge,
                        Edge::default()
                    );
                }
            }
            let expected = Edge {
                left: 30,
                right: 190,
                y: 205,
                support: 156,
            };
            assert_eq!(
                detector.detect(Input::Replay(&pixels), None)?.edge,
                expected
            );
        }
        Ok(())
    }
}
