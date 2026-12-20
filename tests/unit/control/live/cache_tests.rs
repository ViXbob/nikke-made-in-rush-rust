use super::*;
use std::time::{Duration, SystemTime};

#[test]
fn round_trip_keeps_clocks_hud_edges_and_ordered_observations() {
    let mut full = Scene::fixture(&[
        Mark {
            kind: 1,
            left: 123,
            top: 42,
            right: 142,
            bottom: 50,
            quality: 83,
        },
        Mark {
            kind: 6,
            left: 510,
            top: 279,
            right: 525,
            bottom: 301,
            quality: 99,
        },
    ]);
    full.edge = Edge {
        left: 211,
        right: 658,
        y: 591,
        support: 28,
    };
    full.hp = -1;
    full.rush = 86;
    full.fragments = 4;
    full.metres = 452;
    full.gold = 222;
    full.silver = 333;
    full.legacy_gold = 228;
    full.legacy_silver = 331;
    full.total_score = 595_445;
    full.training_restart = 1;
    full.menu = 2;
    full.overflow = 3;
    let empty = Scene::fixture(&[]);
    let max = Scene::fixture(&[Mark::default(); 128]);
    let mut data = Vec::new();
    encode(&mut data, 99, 100, &empty);
    encode(&mut data, u64::MAX, 103, &full);
    encode(&mut data, 123, 122, &max);
    let mut input = &data[..];
    assert_eq!(decode(&mut input), Some((99, 100, empty)));
    assert_eq!(decode(&mut input), Some((u64::MAX, 103, full)));
    assert_eq!(decode(&mut input), Some((123, 122, max)));
    assert!(input.is_empty());
    assert!(decode(&mut &data[..83]).is_none());
    data[16..20].copy_from_slice(&129u32.to_le_bytes());
    assert!(decode(&mut &data[..]).is_none());
}

#[test]
fn decision_replay_requires_both_original_clocks_and_a_complete_scene() -> Result<()> {
    let scene = Scene::fixture(&[]);
    let sample = Sample {
        timestamp_us: 20,
        observed_us: 25,
        ..Sample::default()
    };
    let mut bytes = Vec::new();
    encode(&mut bytes, 20, 25, &scene);
    assert_eq!(for_sample(&mut bytes.as_slice(), &sample)?, scene);
    for (t, o) in [(20, 26), (21, 25)] {
        let mismatch = Sample {
            timestamp_us: t,
            observed_us: o,
            ..Sample::default()
        };
        assert!(for_sample(&mut bytes.as_slice(), &mismatch).is_err());
    }
    assert!(for_sample(&mut &bytes[..bytes.len() - 1], &sample).is_err());
    Ok(())
}

#[test]
fn stale_corrupt_or_incomplete_cache_cannot_replace_an_archive() -> Result<()> {
    let dir = PathBuf::from(format!("target/test-scenes-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("frames.rush");
    let path = dir.join("test.zst");
    fs::write(&source, b"first")?;
    let mut cache = Cache::new(&source, 32, 1, 1, 0)?;
    cache.path.clone_from(&path);
    assert!(cache.load().is_none());
    let mut data = Vec::new();
    encode(&mut data, 10, 12, &Scene::fixture(&[]));
    cache.store(&data)?;
    assert_eq!(cache.load().as_deref(), Some(&data[..]));
    // CLI replays share the same cache without requiring a regression manifest.
    let offline = Cache::for_replay(&source, &path)?;
    assert_eq!(offline.load().as_deref(), Some(&data[..]));
    assert!(cache.store(&data[..8]).is_err());
    assert_eq!(cache.load().unwrap(), data);
    let mut bad = fs::read(&path)?;
    bad[12] ^= 1;
    fs::write(&path, &bad)?;
    assert!(cache.load().is_none());
    assert!(offline.load().is_none());
    fs::write(&path, &bad[..7])?;
    assert!(cache.load().is_none());
    cache.store(&data)?;
    assert_eq!(cache.load().unwrap(), data);
    let old_key = cache.key;
    // A different pipeline must reject even a well-formed cache.
    cache.key ^= 1;
    assert!(cache.load().is_none());
    cache.key = old_key;
    fs::File::options()
        .write(true)
        .open(&source)?
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(86_400))?;
    assert!(cache.check_source(&source).is_err());
    cache.key = identity(&source)?;
    assert!(cache.load().is_none());
    fs::remove_file(&source)?;
    assert!(Cache::new(&source, 32, 1, 1, 0).is_err());
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}
