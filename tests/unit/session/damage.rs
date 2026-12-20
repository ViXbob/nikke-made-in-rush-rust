use super::*;
use crate::recording::{Format, Replay, Sample};
use crate::vision::Size;
use std::fs;

fn gauge(hp: i32) -> Scene {
    let mut s = Scene::fixture(&[]);
    s.hp = hp;
    s
}

#[test]
fn repeated_rush_exit_pixels_do_not_make_a_fake_healing_clip() -> Result<()> {
    let dir = PathBuf::from(format!(
        "recordings/test-rush-recovery-{}",
        std::process::id()
    ));
    fs::create_dir(&dir)?;
    let mut clips = Clips::new(
        &dir,
        ClipOptions {
            damage_clips: true,
            healing_clips: true,
            ..Default::default()
        },
    )?;
    // A repeated initial 7 is not evidence of a stable gauge.
    for (i, hp) in [-1, -1, 7, 7, 30, 54, 66, 66, 66, 56]
        .into_iter()
        .enumerate()
    {
        let mut s = gauge(hp);
        s.metres = i as i32;
        if i == 0 {
            s.rush = 0;
        }
        if i == 3 {
            s.metres = 2;
        }
        clips.observe(i, &s, Some(packet(i)))?;
    }
    clips.finish()?;
    let index = dir.join("clips.csv");
    assert_eq!(
        fs::read_to_string(&index)?
            .lines()
            .skip(1)
            .collect::<Vec<_>>(),
        ["damage-000009.rush,0,9,9,9,66,56"]
    );
    fs::remove_file(index)?;
    fs::remove_file(dir.join("damage-000009.rush"))?;
    fs::remove_dir(dir)?;
    Ok(())
}

fn packet(i: usize) -> Arc<Packet> {
    let size = Size {
        width: 128,
        height: 128,
    };
    Arc::new(Packet {
        format: Format { size, source: size },
        sample: Sample {
            timestamp_us: i as u64 * 20_000,
            observed_us: i as u64 * 20_000 + 321,
            ..Sample::default()
        },
        rgba: vec![i as u8; size.bytes()],
    })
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
        clips.observe(i, &gauge(hp), (i != 169).then(|| packet(i)))?;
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
            assert_eq!(
                replay.next(Some(&mut pixels))?.as_ref(),
                Some(&expected.sample)
            );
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
fn ending_clip_is_bounded_and_does_not_extend_the_hp_preroll() -> Result<()> {
    let dir = PathBuf::from(format!("recordings/test-ending-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let mut clips = Clips::new(
        &dir,
        ClipOptions {
            damage_clips: true,
            ending_clip: true,
            ..Default::default()
        },
    )?;
    for i in 0..=130 {
        clips.observe(i, &gauge(if i < 90 { 70 } else { 60 }), Some(packet(i)))?;
    }
    // The result card has no gameplay packet.
    clips.observe(131, &gauge(-1), None)?;
    clips.finish()?;
    let index = dir.join("clips.csv");
    assert_eq!(
        fs::read_to_string(&index)?.lines().nth(1),
        Some("damage-000090.rush,60,130,90,30,70,60")
    );
    let path = dir.join("ending-000030.rush");
    let mut replay = Replay::open(&path)?;
    for i in 30..=130 {
        assert_eq!(replay.next(None)?.as_ref(), Some(&packet(i).sample));
    }
    assert_eq!(replay.next(None)?, None);
    drop(replay);
    fs::remove_file(path)?;
    fs::remove_file(dir.join("damage-000090.rush"))?;
    fs::remove_file(index)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn ending_clip_restarts_after_a_break_in_gameplay() -> Result<()> {
    let dir = PathBuf::from(format!(
        "recordings/test-ending-break-{}",
        std::process::id()
    ));
    fs::create_dir(&dir)?;
    let mut clips = Clips::new(
        &dir,
        ClipOptions {
            ending_clip: true,
            ..Default::default()
        },
    )?;
    clips.observe(0, &gauge(80), Some(packet(0)))?;
    clips.observe(1, &gauge(-1), None)?;
    clips.observe(2, &gauge(71), Some(packet(2)))?;
    clips.finish()?;
    let path = dir.join("ending-000002.rush");
    let mut replay = Replay::open(&path)?;
    assert_eq!(replay.next(None)?.as_ref(), Some(&packet(2).sample));
    assert_eq!(replay.next(None)?, None);
    drop(replay);
    fs::remove_file(path)?;
    fs::remove_file(dir.join("clips.csv"))?;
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
        clips.observe(i, &gauge(hp), Some(packet(i)))?;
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
