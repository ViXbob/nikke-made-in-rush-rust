//! Exercise actual pinned inputs, complete graphs, short tails and the
//! sequential decoder across a keyframe. No live window or recording needed.
use super::*;
use crate::recording::{Format, Packet, Recorder};
use crate::vision::{Detector, Edge, Input};
use std::{fs, path::PathBuf};

fn pixels(size: Size, index: usize) -> Vec<u8> {
    let mut rgba = vec![0; size.bytes()];
    // Include repeat records without repeating their metadata.
    let pattern = index / 2;
    if !pattern.is_multiple_of(4) {
        // Identical supports at two heights must select the earlier row.
        for row in [98, 102] {
            for x in 14..(64 + pattern) {
                let p = ((row + 4) * size.width as usize + x) * 4;
                rgba[p..p + 4].copy_from_slice(&[220, 150, 20, 255]);
                let red = p - 8 * size.width as usize;
                rgba[red..red + 4].copy_from_slice(&[90, 18, 9, 255]);
            }
        }
    }
    rgba
}

fn packet(format: Format, i: usize) -> Packet {
    Packet {
        format,
        sample: Sample {
            timestamp_us: 1000 + 16667 * i as u64,
            observed_us: 2010 + 16667 * i as u64,
            space: i.is_multiple_of(3).then_some(false),
            ..Sample::default()
        },
        rgba: pixels(format.size, i),
    }
}

#[test]
fn pipelined_frames_match_serial_with_repeats_keyframes_and_partial_batches() -> Result<()> {
    let size = Size {
        width: 160,
        height: 128,
    };
    let format = Format { size, source: size };
    let mut scalar = Detector::new(size, None)?;
    let path = PathBuf::from(format!("recordings/test-batches-{}", std::process::id()));
    fs::create_dir_all("recordings")?;
    for count in [0, 1, 7, 8, 9, 16, 67] {
        let mut recorder = Recorder::new(fs::File::create_new(&path)?, format)?;
        for i in 0..count {
            recorder.append(&packet(format, i))?;
        }
        recorder.finish()?;
        let mut archive = Replay::open(&path)?;
        let mut batches = BatchReplay::new(size, 8)?;
        for i in 0..count {
            let (sample, scene, image) = batches.next(&mut archive)?.expect("missing batch output");
            let expected = packet(format, i);
            assert_eq!(image, expected.rgba);
            assert_eq!(sample, expected.sample);
            let edge = if (i / 2).is_multiple_of(4) {
                Edge::default()
            } else {
                Edge {
                    left: 14,
                    right: 64 + (i / 2) as i32,
                    y: 98,
                    support: 50 + (i / 2) as i32,
                }
            };
            assert_eq!(scene.edge, edge);
            assert_eq!(
                scene,
                scalar.detect(Input::Replay(image), None)?,
                "count {count} at {i}"
            );
        }
        assert!(batches.next(&mut archive)?.is_none());
        assert!(batches.next(&mut archive)?.is_none());
        drop(archive);
        fs::remove_file(&path)?;
    }
    Ok(())
}

#[test]
fn only_one_batch_owns_the_device_workspace() -> Result<()> {
    let size = Size {
        width: 160,
        height: 128,
    };
    assert!(BatchDetector::new(size, 0).is_err());
    assert!(BatchDetector::new(size, 33).is_err());
    let mut gpu = BatchDetector::new(size, 2)?;
    assert!(gpu.collect().is_err());
    assert!(gpu.submit(false, 0).is_err());
    assert!(gpu.submit(false, 3).is_err());
    gpu.input(false).fill(0);
    gpu.submit(false, 2)?;
    gpu.input(true).fill(1);
    assert!(gpu.submit(true, 1).is_err());
    assert_eq!(gpu.collect()?.len(), 2);
    gpu.submit(true, 1)?;
    // Early exit must drain the queued upload before freeing either slot.
    drop(gpu);
    Ok(())
}
