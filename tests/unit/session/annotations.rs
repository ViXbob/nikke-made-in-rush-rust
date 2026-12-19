use super::*;
use crate::control::{Action, Controller};
use crate::recording::{Replay, Sample};
use crate::vision::{Detector, Input, Mark};
use std::collections::HashMap;

fn observation(
    controller: &mut Controller,
    scene: Scene,
    capture_us: u64,
    observed_us: u64,
    focused: bool,
) -> Frame {
    Frame {
        capture_us,
        observed_us,
        processed_us: observed_us + 500,
        focused,
        starting: false,
        clicked: None,
        armed: false,
        last_key: None,
        decision: controller.step(&scene, capture_us, observed_us, focused),
        scene,
        packet: None,
    }
}

fn remove_attempt(dir: &Path) -> Result<()> {
    fs::remove_file(dir.join("frames.csv"))?;
    fs::remove_file(dir.join("objects.csv"))?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn records_every_pose_coin_and_missing_frame_without_inventing_input() -> Result<()> {
    let mut session = Session::create(None)?;
    assert!(Session::create(Some(session.dir.clone())).is_err());
    let dir = session.attempt(1);
    assert_ne!(dir, session.attempt(2));
    let (tx, writer) = Writer::start(&dir, ClipOptions::default(), false)?;
    let mut controller = Controller::default();
    let mark = |kind, left, top| Mark {
        kind,
        left,
        top,
        right: left + 10,
        bottom: top + 10,
        quality: 94,
    };
    for i in 0..2 {
        let t = 1_000_000 + i as u64 * 16_667;
        let mut scene = Scene::fixture(&[
            mark(kind::PLAYER, 282, 535),
            mark(kind::FEET, 282, 585),
            mark(kind::GOLD, 350 - 10 * i, 400),
            mark(kind::GOLD, 390 - 10 * i, 400),
            mark(kind::SILVER, 470 - 10 * i, 400),
        ]);
        scene.gold = 23;
        let mut f = observation(&mut controller, scene, t, t + 300, true);
        f.decision.action = Action::Jump;
        if i == 1 {
            f.armed = true;
            f.last_key = Some(Change {
                at_us: t + 750,
                down: true,
            });
        }
        f.submit(&tx)?;
    }
    let mut missing = Scene::fixture(&[]);
    missing.fragments = -1;
    missing.hp = -1;
    missing.overflow = 1;
    observation(&mut controller, missing, 1_033_334, 1_033_400, false).submit(&tx)?;
    drop(tx);
    writer.finish()?;
    let frames = fs::read_to_string(dir.join("frames.csv"))?;
    let mut lines = frames.lines();
    let header = lines.next().unwrap();
    let rows: Vec<HashMap<_, _>> = lines
        .map(|line| {
            assert_eq!(line.split(',').count(), header.split(',').count());
            header.split(',').zip(line.split(',')).collect()
        })
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0]["face_x"], rows[0]["feet_y"]), ("287", "590"));
    assert_eq!(
        (
            rows[0]["visible_gold"],
            rows[0]["visible_silver"],
            rows[0]["gold"]
        ),
        ("2", "1", "23")
    );
    assert_eq!(
        (
            rows[0]["proposed_down"],
            rows[0]["key_down"],
            rows[0]["last_key_us"]
        ),
        ("true", "false", "")
    );
    assert_eq!(
        (rows[1]["key_down"], rows[1]["last_key_us"]),
        ("true", "1017417")
    );
    assert_eq!(
        (
            rows[2]["face_x"],
            rows[2]["hp_pct"],
            rows[2]["objects"],
            rows[2]["overflow"]
        ),
        ("", "", "0", "1")
    );
    let objects = fs::read_to_string(dir.join("objects.csv"))?;
    assert_eq!(objects.lines().count(), 11);
    assert!(
        objects
            .lines()
            .any(|line| line == "0,1000000,3,gold,350,400,360,410,94,,")
    );
    assert!(
        objects
            .lines()
            .any(|line| line == "1,1016667,3,gold,340,400,350,410,94,-599,0")
    );
    let stop = Stop {
        reason: "capture stalled",
        last_key: Some(Change {
            at_us: 1_140_000,
            down: false,
        }),
    };
    session.finish(1, &stop, None)?;
    let root = session.dir.clone();
    drop(session);
    let summary = root.join("runs.csv");
    assert!(fs::read_to_string(&summary)?.ends_with("1,capture stalled,false,1140000,\n"));
    assert!(!dir.join("frames.rush").exists());
    remove_attempt(&dir)?;
    fs::remove_file(summary)?;
    fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn lossless_archive_matches_every_row_across_gameplay_boundaries() -> Result<()> {
    use crate::recording::Format;
    let dir = PathBuf::from(format!("recordings/test-full-{}", std::process::id()));
    let clips = ClipOptions {
        ending_clip: true,
        ..Default::default()
    };
    let (tx, writer) = Writer::start(&dir, clips, true)?;
    let mut controller = Controller::default();
    let format = Format {
        source: REFERENCE,
        size: REFERENCE,
    };
    for i in 0..5 {
        let mut scene = Scene::fixture(&[]);
        if i == 3 {
            scene.fragments = -1;
        }
        if i == 4 {
            scene.total_score = 12345;
        }
        let t = 1_000_000 + i * 16_667;
        let mut f = observation(&mut controller, scene, t, t + 600, i != 2);
        f.starting = i == 0;
        f.packet = Some(Packet {
            format,
            sample: Sample {
                timestamp_us: t,
                observed_us: t + 600,
                ..Sample::default()
            },
            rgba: vec![i as u8; REFERENCE.bytes()],
        });
        f.submit(&tx)?;
    }
    drop(tx);
    writer.finish()?;
    let file = dir.join("frames.rush");
    let mut replay = Replay::open(&file)?;
    assert_eq!(replay.format, format);
    let mut pixels = vec![255; REFERENCE.bytes()];
    let csv = fs::read_to_string(dir.join("frames.csv"))?;
    assert_eq!(csv.lines().count(), 6);
    for (i, row) in csv.lines().skip(1).enumerate() {
        let s = replay.next(Some(&mut pixels))?.unwrap();
        assert!(row.starts_with(&format!("{i},{},{},", s.timestamp_us, s.observed_us)));
        assert!(s.space.is_none() && s.changes.is_empty());
        assert!(pixels.iter().all(|&p| p == i as u8));
    }
    assert!(replay.next(None)?.is_none());
    drop(replay);
    fs::remove_file(file)?;
    // Only frame 1 is eligible for the clip. Both workers shared that packet.
    let ending = dir.join("ending-000001.rush");
    let mut clip = Replay::open(&ending)?;
    let sample = clip.next(Some(&mut pixels))?.unwrap();
    assert_eq!(sample.timestamp_us, 1_016_667);
    assert!(pixels.iter().all(|&p| p == 1));
    assert!(clip.next(None)?.is_none());
    drop(clip);
    fs::remove_file(ending)?;
    fs::remove_file(dir.join("clips.csv"))?;
    remove_attempt(&dir)
}

#[test]
fn archive_failure_reaches_the_live_writer_without_overwriting() -> Result<()> {
    let dir = PathBuf::from(format!(
        "recordings/test-full-failure-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir)?;
    let path = dir.join("frames.rush");
    crate::recording::create_output(&path)?.write_all(b"keep")?;
    let (tx, writer) = Writer::start(&dir, ClipOptions::default(), true)?;
    let mut f = observation(&mut Controller::default(), Scene::fixture(&[]), 1, 2, true);
    f.packet = Some(Packet {
        format: crate::recording::Format {
            source: REFERENCE,
            size: REFERENCE,
        },
        sample: Sample::default(),
        rgba: vec![0; REFERENCE.bytes()],
    });
    f.submit(&tx)?;
    drop(tx);
    assert!(
        writer
            .finish()
            .unwrap_err()
            .to_string()
            .contains("will not overwrite")
    );
    assert_eq!(fs::read(&path)?, b"keep");
    fs::remove_file(path)?;
    remove_attempt(&dir)
}

#[test]
fn full_or_closed_queue_is_an_error() {
    let (tx, rx) = mpsc::sync_channel(1);
    let frame = || observation(&mut Controller::default(), Scene::fixture(&[]), 1, 2, true);
    frame().submit(&tx).unwrap();
    assert!(frame().submit(&tx).is_err());
    drop(rx);
    assert!(frame().submit(&tx).is_err());
}

#[test]
#[ignore = "requires both manual runs and CUDA"]
fn live_annotations_on_recordings() -> Result<()> {
    let mut detector = Detector::new(REFERENCE, None)?;
    let mut pixels = vec![0; REFERENCE.bytes()];
    for (name, expected) in [("real-01", 5912), ("real-02", 8439)] {
        let mut replay = Replay::open(Path::new(&format!("recordings/{name}.rush")))?;
        let dir = PathBuf::from(format!("recordings/test-{name}-{}", std::process::id()));
        let (tx, writer) = Writer::start(
            &dir,
            ClipOptions {
                damage_clips: true,
                healing_clips: true,
                ending_clip: true,
            },
            false,
        )?;
        let mut controller = Controller::default();
        let mut counts = Vec::new();
        let mut hit = None;
        let mut last_play = None;
        while let Some(sample) = replay.next(Some(&mut pixels))? {
            let scene = detector.detect(Input::Replay(&pixels), None)?;
            match (name, counts.len()) {
                ("real-01", 82 | 1104) => {
                    assert_eq!(scene.find(kind::OBSTACLE).unwrap().top, 553);
                }
                ("real-02", 2736) => {
                    let rabbit = scene.find(kind::OBSTACLE).unwrap();
                    assert_eq!(rabbit.top, 510);
                    assert!(rabbit.center().0.abs_diff(525) <= 3);
                }
                ("real-01", 1398 | 3394) | ("real-02", 3111) => {
                    assert!(scene.find(kind::CHOCOLATE).is_some());
                }
                ("real-01", 1441..=1456) | ("real-02", 3143..=3160) => {
                    assert!(
                        scene.find(kind::LASER).is_none(),
                        "healing flash at {name} frame {}",
                        counts.len()
                    );
                }
                ("real-02", 4436) => {
                    // Ade splits a real beam into several visible fragments.
                    assert!(
                        scene
                            .objects()
                            .iter()
                            .any(|m| m.kind == kind::LASER && (m.left, m.right) == (240, 272))
                    );
                }
                ("real-02", 4428) => {
                    assert!(
                        scene.find(kind::LASER).is_some() && scene.find(kind::OBSTACLE).is_none()
                    );
                    hit = Some(pixels.clone());
                }
                ("real-02", 5372) => assert_eq!((scene.hp, scene.rush), (50, -1)),
                ("real-02", 6000) => assert_eq!((scene.hp, scene.rush), (42, -1)),
                ("real-02", 6490) => assert_eq!((scene.hp, scene.rush), (37, -1)),
                ("real-02", 6730) => assert_eq!((scene.hp, scene.rush), (-1, 67)),
                _ => {}
            }
            assert_eq!(
                scene.menu,
                0,
                "unexpected menu in {name} at frame {}",
                counts.len()
            );
            counts.push((sample.timestamp_us, scene.objects().len()));
            let mut frame = observation(
                &mut controller,
                scene,
                sample.timestamp_us,
                sample.observed_us,
                sample.space.is_some(),
            );
            if frame.focused && frame.scene.fragments >= 0 {
                last_play = Some(counts.len() - 1);
                frame.packet = Some(Packet {
                    format: replay.format,
                    sample: Sample {
                        timestamp_us: sample.timestamp_us,
                        observed_us: sample.observed_us,
                        edge: frame.scene.edge,
                        ..Sample::default()
                    },
                    rgba: pixels.clone(),
                });
            }
            // Offline replay can produce frames much faster than 60 Hz.
            assert!(tx.send(frame).is_ok());
        }
        drop(tx);
        writer.finish()?;
        assert_eq!(counts.len(), expected);
        let last = last_play.unwrap();
        let path = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("ending-")
            })
            .unwrap();
        let first: usize =
            path.file_stem().unwrap().to_str().unwrap()["ending-".len()..].parse()?;
        assert!(last > first && counts[last].0 - counts[first].0 <= 2_000_000);
        let mut ending = Replay::open(&path)?;
        for &(timestamp, _) in &counts[first..=last] {
            assert_eq!(ending.next(None)?.unwrap().timestamp_us, timestamp);
        }
        assert_eq!(ending.next(None)?, None);
        drop(ending);
        fs::remove_file(path)?;
        let frames = fs::read_to_string(dir.join("frames.csv"))?;
        let objects = fs::read_to_string(dir.join("objects.csv"))?;
        let mut rows = objects.lines().skip(1);
        assert_eq!(frames.lines().count(), expected + 1);
        let index = dir.join("clips.csv");
        let clips = fs::read_to_string(&index)?;
        let mut rows_by_event = clips
            .lines()
            .skip(1)
            .map(|s| s.split(',').collect::<Vec<_>>());
        let expected_heals = if name == "real-01" {
            ["1425", "3408"]
        } else {
            ["3129", "7509"]
        };
        let mut heals = Vec::new();
        for row in rows_by_event
            .clone()
            .filter(|r| r[0].starts_with("healing-"))
        {
            assert!(row[6].parse::<i32>()? - row[5].parse::<i32>()? >= 5);
            heals.push(row[3]);
            fs::remove_file(dir.join(row[0]))?;
        }
        assert_eq!(heals, expected_heals);
        // Both recordings end with a fall and an empty, visible HP bar.
        // Zero fragments used to make the HUD reader report Rush here.
        let (fall, before) = if name == "real-01" {
            ("5355", "70")
        } else {
            ("7893", "36")
        };
        let terminal = rows_by_event.clone().find(|r| r[3] == fall).unwrap();
        assert!(terminal[0].starts_with("damage-"));
        assert_eq!(&terminal[5..], &[before, "0"]);
        let mut recording = Replay::open(&dir.join(terminal[0]))?;
        for _ in 0..terminal[4].parse::<usize>()? {
            recording.next(None)?.unwrap();
        }
        let sample = recording.next(Some(&mut pixels))?.unwrap();
        assert_eq!(sample.timestamp_us, counts[fall.parse::<usize>()?].0);
        let scene = detector.detect(Input::Replay(&pixels), None)?;
        assert_eq!((scene.hp, scene.rush), (0, -1));
        assert!(scene.find(kind::GAP).is_some());
        drop(recording);
        fs::remove_file(dir.join(terminal[0]))?;
        assert_eq!(
            clips.lines().count(),
            2 + heals.len() + usize::from(hit.is_some())
        );
        if let Some(hit) = hit {
            let row = rows_by_event.find(|r| r[0].starts_with("damage-")).unwrap();
            assert_eq!(row[3], "4428");
            assert_eq!(&row[5..], &["71", "60"]);
            let path = dir.join(row[0]);
            let mut clip = Replay::open(&path)?;
            let start = row[1].parse::<usize>()?;
            let end = row[2].parse::<usize>()?;
            assert!(start < 4400 && end > 4510);
            for (i, &(ts, _)) in counts.iter().enumerate().take(end + 1).skip(start) {
                let stored = clip.next(Some(&mut pixels))?.unwrap();
                assert_eq!(stored.timestamp_us, ts);
                assert!(stored.space.is_none() && stored.changes.is_empty());
                if i == 4428 {
                    assert_eq!(pixels, hit);
                    assert_eq!(detector.detect(Input::Replay(&pixels), None)?.hp, 60);
                }
            }
            assert_eq!(clip.next(None)?, None);
            drop(clip);
            fs::remove_file(path)?;
        }
        fs::remove_file(index)?;
        for (i, (line, (timestamp, count))) in frames.lines().skip(1).zip(counts).enumerate() {
            let prefix = format!("{i},{timestamp},");
            assert!(line.starts_with(&prefix) && line.ends_with(&format!(",{count},0")));
            for _ in 0..count {
                assert!(rows.next().unwrap().starts_with(&prefix));
            }
        }
        assert!(rows.next().is_none());
        remove_attempt(&dir)?;
    }
    Ok(())
}
