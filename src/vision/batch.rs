//! Offline-only pinned inputs and asynchronous detection. A slot stays
//! borrowed by CUDA until the corresponding batch has been collected.
use super::{Detector, Scene, Size, check};
use anyhow::{Result, ensure};
use std::ffi::{c_char, c_void};

unsafe extern "C" {
    fn rush_batch_inputs(handle: *mut c_void) -> *mut u8;
    fn rush_batch_submit(handle: *mut c_void, slot: i32, count: i32) -> *const c_char;
    fn rush_batch_collect(handle: *mut c_void, count: i32, output: *mut Scene) -> *const c_char;
}

pub(crate) struct BatchDetector {
    detector: Detector,
    capacity: usize,
    pending: Option<(bool, usize)>,
}

impl BatchDetector {
    pub fn new(size: Size, capacity: usize) -> Result<Self> {
        ensure!((1..=32).contains(&capacity), "invalid replay batch size");
        Ok(Self {
            detector: Detector::create(size, None, capacity as i32)?,
            capacity,
            pending: None,
        })
    }

    pub fn input(&mut self, slot: bool) -> &mut [u8] {
        assert!(self.pending.is_none_or(|(active, _)| active != slot));
        let stride = self.capacity * self.detector.size.bytes();
        // SAFETY: creation initialized two contiguous pinned buffers of
        // this size. The borrowed slot cannot be in flight or resubmitted
        // during this exclusive borrow. Native destruction drains the stream.
        unsafe {
            let base = rush_batch_inputs(self.detector.handle);
            std::slice::from_raw_parts_mut(base.add(usize::from(slot) * stride), stride)
        }
    }

    pub fn submit(&mut self, slot: bool, count: usize) -> Result<()> {
        ensure!(
            self.pending.is_none() && (1..=self.capacity).contains(&count),
            "invalid replay submission"
        );
        // Reserve the slot even on failure: the upload may already be
        // queued. Zero keeps a failed batch uncollectable until drop.
        self.pending = Some((slot, 0));
        // SAFETY: native inputs remain allocated and inaccessible to writes
        // for this slot until collect or destruction synchronizes the stream.
        check(unsafe { rush_batch_submit(self.detector.handle, i32::from(slot), count as i32) })?;
        self.pending = Some((slot, count));
        Ok(())
    }

    pub fn collect(&mut self) -> Result<Vec<Scene>> {
        let (_, count) = self
            .pending
            .filter(|&(_, count)| count > 0)
            .ok_or_else(|| anyhow::anyhow!("no pending replay batch"))?;
        let mut scenes = Vec::with_capacity(count);
        // SAFETY: on success the native bridge has synchronized and copied
        // exactly count fully initialized integer-only Scene records.
        unsafe {
            check(rush_batch_collect(
                self.detector.handle,
                count as i32,
                scenes.as_mut_ptr(),
            ))?;
            scenes.set_len(count);
        }
        self.pending = None;
        for scene in &mut scenes {
            scene.normalize(self.detector.size);
        }
        Ok(scenes)
    }
}
