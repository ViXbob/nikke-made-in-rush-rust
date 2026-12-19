use super::*;
use crate::recording::Replay;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

#[test]
#[ignore = "requires live-23/run-04 and about 5 GB of temporary disk space"]
fn live_23_run_04_lossless_replay() -> Result<()> {
    // The fixture can itself be migrated. Keep the measured v2 size as the baseline.
    const ORIGINAL_LZ4_BYTES: u64 = 13_377_826_021;
    let original = Path::new("recordings/live-23/run-04/frames.rush");
    let mut source = Replay::open(original)?;
    let format = source.format;
    let bytes = format.size.bytes();
    let dir = PathBuf::from(format!("recordings/test-v3-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let output = dir.join("frames.rush");
    let (tx, worker) = Archive::start::<Arc<Packet>>(output.clone())?;
    let start = Instant::now();
    let mut count = 0;
    loop {
        let mut rgba = vec![0; bytes];
        let Some(sample) = source.next(Some(&mut rgba))? else {
            break;
        };
        // Offline replay can outrun capture. Wait for the bounded queue here.
        if tx
            .send(Arc::new(Packet {
                format,
                sample,
                rgba,
            }))
            .is_err()
        {
            break;
        }
        count += 1;
        if count % 2000 == 0 {
            println!("Queued {count} frames in {:.2?}", start.elapsed());
        }
    }
    drop(tx);
    worker.finish()?;
    assert_eq!(count, 10_603);
    let before = original.metadata()?.len();
    let after = output.metadata()?.len();
    println!(
        "Transcoded {count} frames in {:.2?}, {before} -> {after} bytes",
        start.elapsed()
    );
    assert!(after < ORIGINAL_LZ4_BYTES);
    let mut magic = [0; 8];
    fs::File::open(&output)?.read_exact(&mut magic)?;
    assert_eq!(&magic, b"RUSH0003");

    let mut source = Replay::open(original)?;
    let mut replay = Replay::open(&output)?;
    let mut selected = Replay::open(&output)?;
    assert_eq!(replay.format, source.format);
    let mut expected = vec![0; bytes];
    let mut actual = vec![0; bytes];
    for i in 0..count {
        let sample = source.next(Some(&mut expected))?.unwrap();
        assert_eq!(
            replay.next(Some(&mut actual))?.as_ref(),
            Some(&sample),
            "sample {i}"
        );
        assert!(actual == expected, "RGBA mismatch at frame {i}");
        let select = matches!(i, 0 | 59 | 60 | 61 | 3298 | 6736 | 10579 | 10602);
        if select {
            actual.fill(0);
        }
        let sparse = selected.next(select.then_some(&mut actual))?;
        assert_eq!(sparse, Some(sample), "skipped metadata {i}");
        if select {
            assert!(actual == expected, "selected frame {i}");
        }
        if (i + 1) % 2000 == 0 {
            println!("Verified {} frames", i + 1);
        }
    }
    assert!(source.next(None)?.is_none());
    assert!(replay.next(None)?.is_none());
    assert!(selected.next(None)?.is_none());
    println!("Matched {count} samples and {} RGBA bytes", count * bytes);
    drop((replay, selected));
    fs::remove_file(output)?;
    fs::remove_dir(dir)?;
    Ok(())
}
