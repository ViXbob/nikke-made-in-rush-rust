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
fn accepts_saved_and_resampled_window_heights_only() {
    for height in [739, 740, 741, 742] {
        let mut header = b"RUSH0002".to_vec();
        for dimension in [2669u32, 2059, 960, height] {
            header.extend(dimension.to_le_bytes());
        }
        let recording = Replay::new(Cursor::new(header));
        assert_eq!(recording.is_ok(), matches!(height, 740 | 741));
    }
}

#[test]
fn lossless_round_trip_and_skip() {
    let (bytes, packet) = example();
    assert_eq!(&bytes[..8], b"RUSH0003");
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
fn v3_stores_green_relative_planes_in_one_zstd_block() -> Result<()> {
    let mut encoder = delta::Encoder::new(8)?;
    let key = encoder.encode(&[255, 2, 7, 0, 6, 8, 9, 255])?;
    assert_eq!(key[0], b'K');
    assert_eq!(
        zstd::bulk::decompress(&key[1..], 8)?,
        [2, 8, 253, 254, 5, 1, 0, 255]
    );
    let change = encoder.encode(&[1, 4, 6, 255, 5, 7, 7, 0])?;
    assert_eq!(change[0], b'D');
    assert_eq!(
        zstd::bulk::decompress(&change[1..], 8)?,
        [2, 255, 0, 0, 253, 255, 255, 1]
    );
    Ok(())
}

#[test]
fn v3_plane_transform_matches_scalar_bytes_across_block_boundaries() -> Result<()> {
    for count in [1, 15, 16, 17, 31, 32, 33, 127, 128, 129, 713] {
        let mut writer = delta::Encoder::new(count * 4)?;
        let mut reader = delta::Decoder::new(count * 4)?;
        let mut previous = vec![0u8; count * 4];
        for i in 0..=62 {
            if i % 60 == 0 {
                previous.fill(0);
            }
            let rgba: Vec<_> = (0..count * 4)
                .map(|k| (k * 137 + k / 3 * 91 + i * (k * 19 + 47)) as u8)
                .collect();
            let mut expected = vec![0; count * 4];
            for p in 0..count {
                let change = |channel: usize| {
                    let j = 4 * p + channel;
                    rgba[j].wrapping_sub(previous[j])
                };
                expected[p] = change(1);
                expected[count + p] = change(0).wrapping_sub(change(1));
                expected[2 * count + p] = change(2).wrapping_sub(change(1));
                expected[3 * count + p] = change(3);
            }
            let packet = writer.encode(&rgba)?;
            assert_eq!(packet[0], if i % 60 == 0 { b'K' } else { b'D' });
            assert_eq!(
                zstd::bulk::decompress(&packet[1..], expected.len())?,
                expected
            );
            let mut decoded = vec![0; rgba.len()];
            let mut block = vec![0; packet.len()];
            reader.read_frame(
                &mut Cursor::new(packet),
                packet.len(),
                &mut block,
                Some(&mut decoded),
            )?;
            assert_eq!(decoded, rgba, "{count} pixels at frame {i}");
            previous = rgba;
        }
    }
    Ok(())
}

#[test]
fn v3_wraps_all_channels_retains_repeats_and_resumes_after_skips() -> Result<()> {
    let (_, mut packet) = example();
    packet.sample.changes.clear();
    let mut bytes = Vec::new();
    let mut writer = Recorder::new(&mut bytes, packet.format)?;
    let mut values = Vec::new();
    for i in 0..=122u8 {
        // Exercise unchanged pixels across both forced keyframes, channel
        // wraparound and alpha changes at both ends of the image.
        if i % 3 != 0 {
            let rgba = [255 - i, i.wrapping_mul(97), i, i.wrapping_mul(71)];
            packet.rgba[..4].copy_from_slice(&rgba);
            *packet.rgba.last_mut().unwrap() = !i;
        }
        values.push((packet.rgba[..4].to_vec(), *packet.rgba.last().unwrap()));
        packet.sample.timestamp_us = u64::from(i) * 16_667;
        writer.append(&packet)?;
    }
    writer.finish()?;
    let mut reader = Replay::new(Cursor::new(&bytes))?;
    let mut pixels = vec![0; packet.rgba.len()];
    for (i, (first, end)) in values.iter().enumerate() {
        let start = reader.reader.position() as usize;
        let tag = bytes[start + 39];
        if i % 60 == 0 {
            assert_eq!(tag, b'K');
        } else if i % 3 == 0 {
            assert_eq!(tag, b'R');
            assert_eq!(bytes[start..start + 4], 1u32.to_le_bytes());
        } else {
            assert_eq!(tag, b'D');
        }
        let select = matches!(i, 0 | 1 | 3 | 4 | 59 | 61 | 62 | 63 | 122);
        pixels.fill(77);
        let sample = reader.next(select.then_some(&mut pixels))?.unwrap();
        assert_eq!(sample.timestamp_us, i as u64 * 16_667);
        if select {
            assert_eq!(&pixels[..4], first);
            assert_eq!(pixels.last(), Some(end));
            assert_eq!(
                pixels[4..pixels.len() - 1],
                packet.rgba[4..pixels.len() - 1]
            );
        }
    }
    assert!(reader.next(None)?.is_none());
    Ok(())
}

#[test]
fn v3_rejects_bad_tags_and_damaged_dependencies_only_when_needed() -> Result<()> {
    let (_, mut packet) = example();
    packet.sample.changes.clear();
    let mut bytes = Vec::new();
    let mut writer = Recorder::new(&mut bytes, packet.format)?;
    for _ in 0..=60 {
        writer.append(&packet)?;
    }
    writer.finish()?;
    let mut rgba = vec![0; packet.rgba.len()];
    let first = 24 + 39;
    let len = u32::from_le_bytes(bytes[24..28].try_into()?) as usize;
    let second = first + len + 39;
    for (offset, tag) in [
        (first, b'R'),
        (first, b'D'),
        (second, b'K'),
        (second, b'D'),
        (second, 0),
    ] {
        let mut invalid = bytes.clone();
        invalid[offset] = tag;
        let mut reader = Replay::new(Cursor::new(invalid))?;
        if offset == second {
            reader.next(None)?;
        }
        assert!(reader.next(None).is_err());
    }
    bytes[first + len - 1] ^= 1; // Corrupt the keyframe's Zstandard checksum.
    let mut reader = Replay::new(Cursor::new(&bytes))?;
    reader.next(None)?;
    assert!(reader.next(Some(&mut rgba)).is_err());
    let mut reader = Replay::new(Cursor::new(&bytes))?;
    for _ in 0..60 {
        reader.next(None)?;
    }
    assert!(reader.next(Some(&mut rgba))?.is_some());
    assert_eq!(rgba, packet.rgba);
    Ok(())
}

#[test]
fn reads_v2_lz4_with_manual_space_events() -> Result<()> {
    let mut bytes = b"RUSH0002".to_vec();
    for dimension in [160u32, 128, 160, 128] {
        bytes.extend(dimension.to_le_bytes());
    }
    let pixels = vec![128; 160 * 128 * 4];
    let block = lz4_flex::block::compress(&pixels);
    bytes.extend((block.len() as u32).to_le_bytes());
    bytes.extend(14u64.to_le_bytes());
    bytes.extend(20u64.to_le_bytes());
    bytes.push(2);
    bytes.extend([0; 16]);
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(17u64.to_le_bytes());
    bytes.push(1);
    bytes.extend(block);
    bytes.extend(0u32.to_le_bytes());
    let mut reader = Replay::new(Cursor::new(bytes))?;
    assert!(!reader.legacy);
    let mut decoded = vec![0; pixels.len()];
    let sample = reader.next(Some(&mut decoded))?.unwrap();
    assert_eq!(sample.space, Some(true));
    assert_eq!(
        sample.changes,
        [Change {
            at_us: 17,
            down: true
        }]
    );
    assert_eq!(decoded, pixels);
    assert!(reader.next(None)?.is_none());
    Ok(())
}

#[test]
fn migrated_polling_clip_keeps_v3_layout_and_legacy_key_meaning() -> Result<()> {
    let (_, mut packet) = example();
    packet.sample.space = Some(false);
    packet.sample.changes.clear();
    let mut bytes = Vec::new();
    let mut writer = Recorder::new(&mut bytes, packet.format)?;
    writer.append(&packet)?;
    writer.append(&packet)?;
    writer.finish()?;
    assert!(!Replay::new(Cursor::new(&bytes))?.legacy);
    bytes.extend(b"POLL0001");
    let mut replay = Replay::new(Cursor::new(&bytes))?;
    assert!(replay.legacy);
    let mut pixels = vec![0; packet.rgba.len()];
    assert_eq!(replay.next(None)?.as_ref(), Some(&packet.sample));
    assert_eq!(replay.next(Some(&mut pixels))?, Some(packet.sample));
    assert_eq!(pixels, packet.rgba);
    assert!(replay.next(None)?.is_none());
    Ok(())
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
