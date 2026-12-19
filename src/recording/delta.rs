//! RUSH0003 stores one tag followed by a checksummed Zstandard frame.
//! A repeat has only its tag. A zero record length still terminates the file.
use std::io::{Read, Seek, SeekFrom};

use anyhow::{Context, Result, ensure};
use zstd::bulk::{Compressor, Decompressor};

#[cfg(target_arch = "x86_64")]
mod sse2;

const INTERVAL: usize = 60;
const KEY: u8 = b'K';
const DELTA: u8 = b'D';
const REPEAT: u8 = b'R';

pub(super) fn bound(bytes: usize) -> usize {
    1 + zstd::zstd_safe::compress_bound(bytes)
}

fn planes(bytes: &mut [u8]) -> [&mut [u8]; 4] {
    let n = bytes.len() / 4;
    let (green, rest) = bytes.split_at_mut(n);
    let (red, rest) = rest.split_at_mut(n);
    let (blue, alpha) = rest.split_at_mut(n);
    [green, red, blue, alpha]
}

pub(super) struct Encoder {
    zstd: Compressor<'static>,
    frame: usize,
    previous: Vec<u8>,
    residuals: Vec<u8>,
    payload: Vec<u8>,
}

impl Encoder {
    pub(super) fn new(bytes: usize) -> Result<Self> {
        let mut zstd = Compressor::new(1)?;
        zstd.include_checksum(true)?;
        Ok(Self {
            zstd,
            frame: 0,
            previous: vec![0; bytes],
            residuals: vec![0; bytes],
            payload: vec![0; bound(bytes)],
        })
    }

    pub(super) fn encode(&mut self, rgba: &[u8]) -> Result<&[u8]> {
        let key = self.frame.is_multiple_of(INTERVAL);
        if key {
            self.previous.fill(0);
        } else if self.previous == rgba {
            self.frame += 1;
            return Ok(&[REPEAT]);
        }

        // Subtract green's change from red and blue to decorrelate the channels.
        // All four planes use reversible arithmetic modulo 256, including alpha.
        #[cfg(target_arch = "x86_64")]
        // SAFETY: all x86-64 targets support SSE2.
        let start = unsafe { sse2::encode(rgba, &self.previous, &mut self.residuals) };
        #[cfg(not(target_arch = "x86_64"))]
        let start = 0;
        let [g, r, b, a] = planes(&mut self.residuals);
        let (current, _) = rgba.as_chunks::<4>();
        let (previous, _) = self.previous.as_chunks::<4>();
        for i in start..current.len() {
            let (cur, prev) = (&current[i], &previous[i]);
            let dg = cur[1].wrapping_sub(prev[1]);
            g[i] = dg;
            r[i] = cur[0].wrapping_sub(prev[0]).wrapping_sub(dg);
            b[i] = cur[2].wrapping_sub(prev[2]).wrapping_sub(dg);
            a[i] = cur[3].wrapping_sub(prev[3]);
        }
        self.payload[0] = if key { KEY } else { DELTA };
        let n = self
            .zstd
            .compress_to_buffer(&self.residuals, &mut self.payload[1..])?;
        self.previous.copy_from_slice(rgba);
        self.frame += 1;
        Ok(&self.payload[..1 + n])
    }
}

pub(super) struct Decoder {
    zstd: Decompressor<'static>,
    frame: usize,
    previous: Vec<u8>,
    residuals: Vec<u8>,
    // For metadata-only reads keep just the locations of required predecessors.
    pending: Vec<(u64, usize)>,
}

impl Decoder {
    pub(super) fn new(bytes: usize) -> Result<Self> {
        Ok(Self {
            zstd: Decompressor::new()?,
            frame: 0,
            previous: vec![0; bytes],
            residuals: vec![0; bytes],
            pending: Vec::new(),
        })
    }

    fn apply(&mut self, reader: &mut impl Read, block: &mut [u8]) -> Result<()> {
        reader
            .read_exact(block)
            .context("incomplete Zstandard payload")?;
        let bytes = self
            .zstd
            .decompress_to_buffer(block, &mut self.residuals[..])?;
        ensure!(bytes == self.residuals.len(), "incomplete RGBA residuals");
        #[cfg(target_arch = "x86_64")]
        // SAFETY: all x86-64 targets support SSE2.
        let start = unsafe { sse2::decode(&mut self.residuals, &mut self.previous) };
        #[cfg(not(target_arch = "x86_64"))]
        let start = 0;
        let [g, r, b, a] = planes(&mut self.residuals);
        let (pixels, _) = self.previous.as_chunks_mut::<4>();
        for (i, px) in pixels.iter_mut().enumerate().skip(start) {
            px[0] = px[0].wrapping_add(r[i]).wrapping_add(g[i]);
            px[1] = px[1].wrapping_add(g[i]);
            px[2] = px[2].wrapping_add(b[i]).wrapping_add(g[i]);
            px[3] = px[3].wrapping_add(a[i]);
        }
        Ok(())
    }

    pub(super) fn read_frame(
        &mut self,
        reader: &mut (impl Read + Seek),
        length: usize,
        buffer: &mut [u8],
        rgba: Option<&mut [u8]>,
    ) -> Result<()> {
        let [tag] = super::read(reader)?;
        let n = length - 1;
        if self.frame.is_multiple_of(INTERVAL) {
            ensure!(tag == KEY && n > 0, "missing recording keyframe");
            self.pending.clear();
            self.previous.fill(0);
        } else {
            ensure!(
                (tag == DELTA && n > 0) || (tag == REPEAT && n == 0),
                "invalid delta or repeat record"
            );
        }
        self.frame += 1;
        let Some(dst) = rgba else {
            if n != 0 {
                self.pending.push((reader.stream_position()?, n));
                reader.seek_relative(n as i64)?;
            }
            return Ok(());
        };

        // A selected frame needs at most 59 earlier frames. Sequential replay
        // never seeks, and the caller may reuse or replace its output buffer.
        if !self.pending.is_empty() {
            let here = reader.stream_position()?;
            for i in 0..self.pending.len() {
                let (offset, len) = self.pending[i];
                reader.seek(SeekFrom::Start(offset))?;
                self.apply(reader, &mut buffer[..len])?;
            }
            self.pending.clear();
            reader.seek(SeekFrom::Start(here))?;
        }
        if n != 0 {
            self.apply(reader, &mut buffer[..n])?;
        }
        dst.copy_from_slice(&self.previous);
        Ok(())
    }
}
