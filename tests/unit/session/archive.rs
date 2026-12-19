use super::*;
use crate::recording::Replay;
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

const ORIGINAL: &str = "recordings/live-23/run-04/frames.rush";
const FRAMES: usize = 10_603;
const GROUP: usize = 60;

#[test]
#[ignore = "requires live-23/run-04 and about 160 MB of temporary space"]
fn live_23_run_04_lossless_replay() -> Result<()> {
    // Five complete groups during gameplay, including repeats and transfers.
    // The source crosses 4 GiB between frames 9457 and 9458.
    round_trip(9420..9720)
}

#[cfg(feature = "deep-archive")]
#[test]
#[ignore = "rewrites all of live-23/run-04 and requires about 5 GB of temporary space"]
fn live_23_run_04_full_archive() -> Result<()> {
    round_trip(0..FRAMES)
}

// Only the file and directory created for this invocation belong to the test.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("frames.rush"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn open_at(first: usize) -> Result<Replay<BufReader<File>>> {
    let mut source = Replay::open(Path::new(ORIGINAL))?;
    for i in 0..first {
        source
            .next(None)?
            .with_context(|| format!("missing source frame {i}"))?;
    }
    Ok(source)
}

fn round_trip(frames: Range<usize>) -> Result<()> {
    let start = Instant::now();
    let count = frames.len();
    let full = frames == (0..FRAMES);
    let mut source = open_at(frames.start)?;
    let format = source.format;
    let bytes = format.size.bytes();
    let dir = PathBuf::from(format!("recordings/test-v3-{}-{count}", std::process::id()));
    fs::create_dir(&dir)?;
    let scratch = Scratch(dir);
    let output = scratch.0.join("frames.rush");
    let (tx, worker) = Archive::start::<Arc<Packet>>(output.clone())?;
    // Join the worker even on an input error so the file is closed before cleanup.
    let queued = (|| -> Result<()> {
        for i in frames.clone() {
            let mut rgba = vec![0; bytes];
            let sample = source
                .next(Some(&mut rgba))?
                .with_context(|| format!("missing source image {i}"))?;
            tx.send(Arc::new(Packet {
                format,
                sample,
                rgba,
            }))
            .map_err(|_| anyhow::anyhow!("archive worker closed at frame {i}"))?;
        }
        Ok(())
    })();
    drop(tx);
    worker.finish()?;
    queued?;
    if full {
        assert!(source.next(None)?.is_none());
    }
    let after = output.metadata()?.len();
    println!(
        "Transcoded {frames:?} in {:.2?} to {after} bytes",
        start.elapsed()
    );
    if full {
        // Preserve the measured v2 baseline after migration to RUSH0003.
        const ORIGINAL_LZ4_BYTES: u64 = 13_377_826_021;
        assert!(after > 1u64 << 32 && after < ORIGINAL_LZ4_BYTES);
    }
    check_encoding(&output, count)?;
    // Decode the two output streams in parallel with the source. Only a
    // bounded number of comparison packets need to be resident at once.
    std::thread::scope(|scope| -> Result<()> {
        let read_back = |sparse: bool| -> Result<_> {
            let mut replay = Replay::open(&output)?;
            assert_eq!(replay.format, format);
            // A sparse read near the end of a group decodes its predecessors.
            // Let that reader run ahead using mostly metadata-only entries.
            let (send, receive) = std::sync::mpsc::sync_channel(if sparse { GROUP * 2 } else { 4 });
            let reader = scope.spawn(move || -> Result<()> {
                for i in 0..count {
                    let select = !sparse || select_frame(i, count);
                    let mut pixels = select.then(|| vec![0; bytes]);
                    let sample = replay
                        .next(pixels.as_deref_mut())?
                        .context("short output")?;
                    if send.send((sample, pixels)).is_err() {
                        return Ok(());
                    }
                }
                assert!(replay.next(None)?.is_none());
                Ok(())
            });
            Ok((receive, reader))
        };
        let (sequential, first) = read_back(false)?;
        let (sparse, second) = read_back(true)?;
        let mut source = open_at(frames.start)?;
        let mut expected = vec![0; bytes];
        for (i, original) in frames.enumerate() {
            let sample = source.next(Some(&mut expected))?.context("short source")?;
            let (actual, pixels) = sequential.recv()?;
            assert_eq!(actual, sample, "sample {original}");
            assert!(
                pixels.as_ref() == Some(&expected),
                "RGBA mismatch at source frame {original}"
            );
            let (actual, pixels) = sparse.recv()?;
            assert_eq!(
                actual, sample,
                "skipped metadata at source frame {original}"
            );
            if select_frame(i, count) {
                assert!(
                    pixels.as_ref() == Some(&expected),
                    "selected frame {original}"
                );
            }
        }
        if full {
            assert!(source.next(None)?.is_none());
        }
        first.join().unwrap()?;
        second.join().unwrap()?;
        Ok(())
    })?;
    drop(scratch);
    assert!(!output.parent().unwrap().try_exists()?);
    println!(
        "Verified {count} samples and {} RGBA bytes in {:.2?}",
        count * bytes,
        start.elapsed()
    );
    Ok(())
}

// Exercise repeats, keyframe boundaries, late offsets and the last sample.
fn select_frame(i: usize, count: usize) -> bool {
    matches!(
        i,
        0 | 5 | 59..=61 | 119..=121 | 179..=181 | 239..=241 | 3298 | 6736 | 9457 | 9458 | 10579
    ) || i + 1 == count
}

// Check the actual wire tags as well as the pixels. A writer emitting only
// keyframes could otherwise round-trip without exercising delta dependencies.
fn check_encoding(path: &Path, count: usize) -> Result<()> {
    let mut file = File::open(path)?;
    let mut header = [0; 24];
    file.read_exact(&mut header)?;
    assert_eq!(&header[..8], b"RUSH0003");
    let (mut keys, mut deltas, mut repeats) = (0, 0, 0);
    for i in 0..count {
        if i == 10579 {
            assert!(file.stream_position()? > 1u64 << 32);
        }
        // The live archive has no manual key events. Its 39-byte record
        // header is immediately followed by the K, D or R tag.
        let mut record = [0; 40];
        file.read_exact(&mut record)?;
        let length = u32::from_le_bytes(record[..4].try_into().unwrap());
        assert_eq!(&record[37..39], &[0, 0]);
        match record[39] {
            b'K' if i.is_multiple_of(GROUP) && length > 1 => keys += 1,
            b'D' if !i.is_multiple_of(GROUP) && length > 1 => deltas += 1,
            b'R' if !i.is_multiple_of(GROUP) && length == 1 => repeats += 1,
            _ => panic!("invalid frame encoding at {i}"),
        }
        file.seek(SeekFrom::Current(i64::from(length) - 1))?;
    }
    assert_eq!(keys, count.div_ceil(GROUP));
    assert!(deltas > 0 && repeats > 0);
    let mut end = [0; 4];
    file.read_exact(&mut end)?;
    assert_eq!(end, [0; 4]);
    assert_eq!(file.stream_position()?, file.metadata()?.len());
    println!("{keys} keyframes, {deltas} deltas, {repeats} repeats");
    Ok(())
}
