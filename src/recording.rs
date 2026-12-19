//! Versioned local recordings. All versions share the same frame clocks and edges.
mod delta;

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use lz4_flex::block::{decompress_into, get_maximum_output_size};

pub use crate::space::Change;
use crate::vision::{Edge, Size};

const LEGACY: &[u8; 8] = b"RUSH0001";
const LZ4: &[u8; 8] = b"RUSH0002";
const MAGIC: &[u8; 8] = b"RUSH0003";
// Migrated RUSH0001 recordings append POLL0001 after the zero terminator.
// Their frame layout is v3, but polling could never confirm a Space release.
const POLLING_TRAILER: &[u8; 12] = b"\0\0\0\0POLL0001";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub source: Size,
    pub size: Size,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub timestamp_us: u64,
    pub observed_us: u64,
    pub space: Option<bool>,
    pub changes: Vec<Change>,
    pub edge: Edge,
}

pub struct Packet {
    pub format: Format,
    pub sample: Sample,
    pub rgba: Vec<u8>,
}

pub fn create_output(path: &Path) -> Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    File::create_new(path)
        .with_context(|| format!("create {} (will not overwrite)", path.display()))
}

pub fn save_png(path: &Path, size: Size, pixels: &[u8]) -> Result<()> {
    let mut encoder = png::Encoder::new(
        BufWriter::new(create_output(path)?),
        size.width,
        size.height,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}

pub struct Recorder<W> {
    out: W,
    format: Format,
    encoder: delta::Encoder,
}

impl<W: Write> Recorder<W> {
    pub fn new(mut out: W, format: Format) -> Result<Self> {
        let encoder = delta::Encoder::new(format.size.validate()?.bytes())?;
        out.write_all(MAGIC)?;
        for s in [format.source, format.size] {
            out.write_all(&s.width.to_le_bytes())?;
            out.write_all(&s.height.to_le_bytes())?;
        }
        Ok(Self {
            out,
            format,
            encoder,
        })
    }

    pub fn append(&mut self, packet: &Packet) -> Result<()> {
        ensure!(
            packet.format == self.format && packet.rgba.len() == self.format.size.bytes(),
            "recording dimensions changed"
        );
        let sample = &packet.sample;
        let edge = sample.edge;
        let count = u16::try_from(sample.changes.len()).context("too many Space events")?;
        let payload = self.encoder.encode(&packet.rgba)?;
        self.out.write_all(&(payload.len() as u32).to_le_bytes())?;
        self.out.write_all(&sample.timestamp_us.to_le_bytes())?;
        self.out.write_all(&sample.observed_us.to_le_bytes())?;
        self.out.write_all(&[match sample.space {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        }])?;
        for value in [edge.left, edge.right, edge.y, edge.support] {
            self.out.write_all(&value.to_le_bytes())?;
        }
        self.out.write_all(&count.to_le_bytes())?;
        for change in &sample.changes {
            self.out.write_all(&change.at_us.to_le_bytes())?;
            self.out.write_all(&[u8::from(change.down)])?;
        }
        self.out.write_all(payload)?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.out.write_all(&0u32.to_le_bytes())?;
        self.out.flush()?;
        Ok(())
    }
}

fn read<const N: usize>(reader: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    reader
        .read_exact(&mut bytes)
        .context("incomplete recording")?;
    Ok(bytes)
}

pub struct Replay<R> {
    reader: R,
    pub format: Format,
    compressed: Vec<u8>,
    delta: Option<delta::Decoder>,
    last: Option<u64>,
    /// Space came from the original polling recorder, including after migration.
    pub legacy: bool,
}

impl Replay<BufReader<File>> {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(BufReader::new(File::open(path)?))
    }
}

impl<R: Read + Seek> Replay<R> {
    fn new(mut reader: R) -> Result<Self> {
        let magic = read::<8>(&mut reader)?;
        let legacy = &magic == LEGACY;
        ensure!(
            legacy || &magic == LZ4 || &magic == MAGIC,
            "unknown recording format"
        );
        let mut read_size = || -> Result<Size> {
            Ok(Size {
                width: u32::from_le_bytes(read(&mut reader)?),
                height: u32::from_le_bytes(read(&mut reader)?),
            })
        };
        let source = read_size()?;
        let size = read_size()?.validate()?;
        // Older recordings retain their original aspect-rounded height.
        ensure!(
            Size::normalized(source.width, source.height)? == size
                || Size::proportional(source.width, source.height)? == size,
            "invalid recording geometry"
        );
        let (delta, capacity, legacy) = if &magic == MAGIC {
            let first_frame = reader.stream_position()?;
            reader.seek(SeekFrom::End(-(POLLING_TRAILER.len() as i64)))?;
            let polled = &read(&mut reader)? == POLLING_TRAILER;
            reader.seek(SeekFrom::Start(first_frame))?;
            (
                Some(delta::Decoder::new(size.bytes())?),
                delta::bound(size.bytes()),
                polled,
            )
        } else {
            (None, get_maximum_output_size(size.bytes()), legacy)
        };
        Ok(Self {
            reader,
            format: Format { source, size },
            compressed: vec![0; capacity],
            delta,
            last: None,
            legacy,
        })
    }

    pub fn next(&mut self, rgba: Option<&mut [u8]>) -> Result<Option<Sample>> {
        let r = &mut self.reader;
        let length = u32::from_le_bytes(read(r)?) as usize;
        if length == 0 {
            return Ok(None);
        }
        ensure!(length <= self.compressed.len(), "invalid frame block size");
        let timestamp_us = u64::from_le_bytes(read(r)?);
        ensure!(
            self.last.is_none_or(|ts| timestamp_us >= ts),
            "non-monotonic frame time"
        );
        self.last = Some(timestamp_us);
        let observed_us = u64::from_le_bytes(read(r)?);
        let space = match read::<1>(r)? {
            [0] => None,
            [1] => Some(false),
            [2] => Some(true),
            _ => anyhow::bail!("invalid key state"),
        };
        let mut coord = || -> Result<i32> { Ok(i32::from_le_bytes(read(r)?)) };
        let edge = Edge {
            left: coord()?,
            right: coord()?,
            y: coord()?,
            support: coord()?,
        };
        let mut changes = Vec::new();
        if self.delta.is_some() || !self.legacy {
            let count = u16::from_le_bytes(read(r)?);
            for _ in 0..count {
                let at_us = u64::from_le_bytes(read(r)?);
                let down = match read::<1>(r)? {
                    [0] => false,
                    [1] => true,
                    _ => anyhow::bail!("invalid Space event"),
                };
                changes.push(Change { at_us, down });
            }
        }
        ensure!(
            rgba.as_ref()
                .is_none_or(|p| p.len() == self.format.size.bytes()),
            "wrong frame buffer size"
        );
        if let Some(delta) = &mut self.delta {
            delta.read_frame(r, length, &mut self.compressed, rgba)?;
        } else if let Some(pixels) = rgba {
            r.read_exact(&mut self.compressed[..length])?;
            let decoded = decompress_into(&self.compressed[..length], pixels)?;
            ensure!(decoded == pixels.len(), "incomplete RGBA payload");
        } else {
            r.seek_relative(length as i64)?;
        }
        Ok(Some(Sample {
            timestamp_us,
            observed_us,
            space,
            changes,
            edge,
        }))
    }
}

#[cfg(test)]
#[path = "../tests/unit/recording.rs"]
mod tests;
