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
