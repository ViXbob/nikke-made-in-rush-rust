use super::*;
use crate::recording::{Format, Replay, Sample};
use crate::vision::Size;
use std::fs;

fn packet(i: usize) -> Packet {
    let size = Size {
        width: 128,
        height: 128,
    };
    Packet {
        format: Format { size, source: size },
        sample: Sample {
            timestamp_us: i as u64 * 20_000,
            observed_us: i as u64 * 20_000 + 321,
            ..Sample::default()
        },
        rgba: vec![i as u8; size.bytes()],
    }
}

#[test]
fn clips_keep_timestamps_merge_hits_and_flush_a_short_tail() -> Result<()> {
    let dir = PathBuf::from(format!("recordings/test-clips-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let mut clips = Clips::new(
        &dir,
        ClipOptions {
            damage_clips: true,
            ..Default::default()
        },
    )?;
    for i in 0..=182 {
        let hp = match i {
            0..=3 => 86,
            4..=12 => -1, // Rush
            13 => 64,
            14 => 54, // gauge still sweeping
            15..=19 => 74,
            20..=39 => 73,
            40..=79 => 63,
            80..=169 => 53,
            170..=175 => 43, // focus loss reset the reference
            _ => 33,
        };
        clips.observe(i, hp, (i != 169).then(|| packet(i)))?;
    }
    clips.finish()?;
    let index = dir.join("clips.csv");
    let rows = fs::read_to_string(&index)?;
    assert_eq!(
        rows.lines().skip(1).collect::<Vec<_>>(),
        [
            "damage-000040.rush,10,155,40,30,73,63",
            "damage-000040.rush,10,155,80,70,63,53",
            "damage-000176.rush,170,182,176,6,43,33",
        ]
    );
    for (hit, start, end) in [(40, 10, 155), (176, 170, 182)] {
        let path = dir.join(format!("damage-{hit:06}.rush"));
        let mut replay = Replay::open(&path)?;
        let mut pixels = vec![0; replay.format.size.bytes()];
        for i in start..=end {
            let expected = packet(i);
            assert_eq!(replay.next(Some(&mut pixels))?, Some(expected.sample));
            assert_eq!(pixels, expected.rgba);
        }
        assert_eq!(replay.next(None)?, None);
        drop(replay);
        fs::remove_file(path)?;
    }
    fs::remove_file(index)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn healing_clips_ignore_unknown_hp_gauge_sweeps_and_damage() -> Result<()> {
    let dir = PathBuf::from(format!("recordings/test-healing-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let mut clips = Clips::new(
        &dir,
        ClipOptions {
            healing_clips: true,
            ..Default::default()
        },
    )?;
    for (i, hp) in [-1, -1, 20, 40, 98, 98, 88, 88, 98, 97]
        .into_iter()
        .enumerate()
    {
        clips.observe(i, hp, Some(packet(i)))?;
    }
    clips.finish()?;
    let index = dir.join("clips.csv");
    assert_eq!(
        fs::read_to_string(&index)?
            .lines()
            .skip(1)
            .collect::<Vec<_>>(),
        ["healing-000008.rush,0,9,8,8,88,98"]
    );
    fs::remove_file(dir.join("healing-000008.rush"))?;
    fs::remove_file(index)?;
    fs::remove_dir(dir)?;
    Ok(())
}
