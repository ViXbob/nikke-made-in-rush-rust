//! Overlap sequential archive decoding with an ordered CUDA batch.
//! Only pixel detection runs ahead. Consumers receive the original samples
//! in order, without seeing the next frame's measurements or key events.
use crate::recording::{Replay, Sample};
use crate::vision::{BatchDetector, Scene, Size};
use anyhow::{Context, Result};
use std::io::{Read, Seek};
use std::iter::{Enumerate, Zip};
use std::vec::IntoIter;

pub(crate) const DEFAULT_BATCH: usize = 16;

type Ready = Enumerate<Zip<IntoIter<Sample>, IntoIter<Scene>>>;

pub(crate) struct BatchReplay {
    gpu: BatchDetector,
    bytes: usize,
    slot: bool,
    pending: Vec<Sample>,
    ready: Option<Ready>,
    read: usize,
    eof: bool,
}

impl BatchReplay {
    pub fn new(size: Size, capacity: usize) -> Result<Self> {
        Ok(Self {
            gpu: BatchDetector::new(size, capacity)?,
            bytes: size.bytes(),
            slot: false,
            pending: Vec::new(),
            ready: None,
            read: 0,
            eof: false,
        })
    }

    fn fill(&mut self, file: &mut Replay<impl Read + Seek>, slot: bool) -> Result<Vec<Sample>> {
        let mut samples = Vec::new();
        if !self.eof {
            for pixels in self.gpu.input(slot).chunks_exact_mut(self.bytes) {
                let Some(sample) = file
                    .next(Some(pixels))
                    .with_context(|| format!("decode frame {}", self.read))?
                else {
                    self.eof = true;
                    break;
                };
                self.read += 1;
                samples.push(sample);
            }
        }
        Ok(samples)
    }

    fn advance(&mut self, file: &mut Replay<impl Read + Seek>) -> Result<()> {
        if self.pending.is_empty() {
            self.pending = self.fill(file, self.slot)?;
            if self.pending.is_empty() {
                return Ok(());
            }
            self.gpu.submit(self.slot, self.pending.len())?;
        }
        let next = self.fill(file, !self.slot)?;
        let scenes = self.gpu.collect()?;
        let samples = std::mem::replace(&mut self.pending, next);
        self.ready = Some(samples.into_iter().zip(scenes).enumerate());
        self.slot = !self.slot;
        if !self.pending.is_empty() {
            self.gpu.submit(self.slot, self.pending.len())?;
        }
        Ok(())
    }

    /// Use one instance per archive. A returned image borrows the completed
    /// host slot until the caller advances to the next observation.
    pub fn next(
        &mut self,
        file: &mut Replay<impl Read + Seek>,
    ) -> Result<Option<(Sample, Scene, &[u8])>> {
        if self.ready.as_ref().is_none_or(|r| r.len() == 0) {
            self.advance(file)?;
        }
        let Some((i, (sample, scene))) = self.ready.as_mut().and_then(Iterator::next) else {
            return Ok(None);
        };
        let start = i * self.bytes;
        let pixels = &self.gpu.input(!self.slot)[start..start + self.bytes];
        Ok(Some((sample, scene, pixels)))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session/batch.rs"]
mod tests;
