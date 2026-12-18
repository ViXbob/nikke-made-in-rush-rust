//! Versioned local recordings. Each frame is independently compressed, so
//! frame selection can skip payloads without decoding the rest of the run.
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use lz4_flex::block::{compress_into, decompress_into, get_maximum_output_size};

use crate::space::Change;
use crate::vision::{Edge, Size};

const LEGACY: &[u8; 8] = b"RUSH0001";
const MAGIC: &[u8; 8] = b"RUSH0002";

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
    compressed: Vec<u8>,
}

impl<W: Write> Recorder<W> {
    pub fn new(mut out: W, format: Format) -> Result<Self> {
        out.write_all(MAGIC)?;
        for s in [format.source, format.size] {
            out.write_all(&s.width.to_le_bytes())?;
            out.write_all(&s.height.to_le_bytes())?;
        }
        let compressed = vec![0; get_maximum_output_size(format.size.bytes())];
        Ok(Self {
            out,
            format,
            compressed,
        })
    }

    pub fn append(&mut self, packet: &Packet) -> Result<()> {
        ensure!(
            packet.format == self.format && packet.rgba.len() == self.format.size.bytes(),
            "recording dimensions changed"
        );
        let size = compress_into(&packet.rgba, &mut self.compressed)?;
        let sample = &packet.sample;
        let edge = sample.edge;
        self.out.write_all(&(size as u32).to_le_bytes())?;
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
        let count = u16::try_from(sample.changes.len()).context("too many Space events")?;
        self.out.write_all(&count.to_le_bytes())?;
        for change in &sample.changes {
            self.out.write_all(&change.at_us.to_le_bytes())?;
            self.out.write_all(&[u8::from(change.down)])?;
        }
        self.out.write_all(&self.compressed[..size])?;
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
    last: Option<u64>,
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
        ensure!(legacy || &magic == MAGIC, "unknown recording format");
        let mut read_size = || -> Result<Size> {
            Ok(Size {
                width: u32::from_le_bytes(read(&mut reader)?),
                height: u32::from_le_bytes(read(&mut reader)?),
            })
        };
        let source = read_size()?;
        let size = read_size()?.validate()?;
        ensure!(
            Size::normalized(source.width, source.height)? == size,
            "invalid recording geometry"
        );
        let compressed = vec![0; get_maximum_output_size(size.bytes())];
        Ok(Self {
            reader,
            format: Format { source, size },
            compressed,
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
        if !self.legacy {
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
        if let Some(pixels) = rgba {
            ensure!(
                pixels.len() == self.format.size.bytes(),
                "wrong frame buffer size"
            );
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
mod tests {
    use super::*;
    use std::io::Cursor;

    fn example() -> (Vec<u8>, Packet) {
        let size = Size {
            width: 160,
            height: 128,
        };
        let mut packet = Packet {
            format: Format { source: size, size },
            sample: Sample {
                timestamp_us: 14,
                observed_us: 20,
                space: None,
                changes: vec![],
                edge: Edge::default(),
            },
            rgba: (0..size.bytes()).map(|i| i as u8).collect(),
        };
        let mut bytes = vec![];
        let mut writer = Recorder::new(&mut bytes, packet.format).unwrap();
        writer.append(&packet).unwrap();
        packet.sample.timestamp_us += 16667;
        packet.sample.observed_us += 16667;
        packet.sample.space = Some(true);
        packet.sample.changes = vec![
            Change {
                at_us: 1000,
                down: true,
            },
            Change {
                at_us: 6500,
                down: false,
            },
            Change {
                at_us: 15000,
                down: true,
            },
        ];
        packet.sample.edge = Edge {
            left: 7,
            right: 128,
            y: 95,
            support: 117,
        };
        writer.append(&packet).unwrap();
        writer.finish().unwrap();
        (bytes, packet)
    }

    #[test]
    fn lossless_round_trip_and_skip() {
        let (bytes, packet) = example();
        let mut reader = Replay::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(reader.format, packet.format);
        assert_eq!(reader.next(None).unwrap().unwrap().space, None);
        let mut rgba = vec![0; packet.rgba.len()];
        assert_eq!(
            reader.next(Some(&mut rgba)).unwrap().unwrap(),
            packet.sample
        );
        assert_eq!(rgba, packet.rgba);
        assert!(reader.next(None).unwrap().is_none());
    }

    #[test]
    fn reads_v1_without_inventing_events() {
        // Construct a v1 record independently of the current writer.
        let mut bytes = b"RUSH0001".to_vec();
        for dimension in [160u32, 128, 160, 128] {
            bytes.extend(dimension.to_le_bytes());
        }
        let pixels = vec![42; 160 * 128 * 4];
        let block = lz4_flex::block::compress(&pixels);
        bytes.extend((block.len() as u32).to_le_bytes());
        bytes.extend(14u64.to_le_bytes());
        bytes.extend(20u64.to_le_bytes());
        bytes.push(1); // focused, no Space state detected by polling
        bytes.extend([0; 16]); // four edge coordinates
        bytes.extend(block);
        bytes.extend(0u32.to_le_bytes());
        let mut reader = Replay::new(Cursor::new(bytes)).unwrap();
        assert!(reader.legacy);
        let mut decoded = vec![0; pixels.len()];
        let frame = reader.next(Some(&mut decoded)).unwrap().unwrap();
        assert_eq!(decoded, pixels);
        assert_eq!(frame.space, Some(false));
        assert!(frame.changes.is_empty());
        assert!(reader.next(None).unwrap().is_none());
    }

    #[test]
    fn rejects_invalid_or_incomplete_space_events() {
        let (mut bytes, _) = example();
        let mut reader = Replay::new(Cursor::new(&bytes)).unwrap();
        reader.next(None).unwrap().unwrap();
        let second = reader.reader.position() as usize;
        // Block length, frame clocks, state, edge, count, first event clock.
        let flag = second + 4 + 16 + 1 + 16 + 2 + 8;
        bytes[flag] = 7;
        for slice in [&bytes[..flag], &bytes[..]] {
            let mut reader = Replay::new(Cursor::new(slice)).unwrap();
            reader.next(None).unwrap().unwrap();
            assert!(reader.next(None).is_err());
        }
    }

    #[test]
    fn rejects_truncation_and_invalid_lengths() {
        let (mut bytes, _) = example();
        assert!(Replay::new(Cursor::new(&bytes[..20])).is_err());
        let mut truncated = Replay::new(Cursor::new(&bytes[..30])).unwrap();
        assert!(truncated.next(None).is_err());
        bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(
            Replay::new(Cursor::new(&bytes))
                .unwrap()
                .next(None)
                .is_err()
        );
        bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Replay::new(Cursor::new(&bytes)).is_err());
    }
}
