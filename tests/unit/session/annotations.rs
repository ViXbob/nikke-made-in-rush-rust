use super::*;
use crate::control::{Action, Controller};
use crate::recording::{Replay, Sample};
use crate::vision::{Detector, Input, Mark, cache};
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
        learning: None,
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
fn flight_trace_joins_the_action_to_measured_input_and_both_clocks() -> Result<()> {
    let mut controller = Controller::new(crate::control::Policy::predictive(true));
    let mut frame = observation(&mut controller, Scene::fixture(&[]), 1234, 1678, true);
    frame.last_key = Some(Change {
        at_us: 1845,
        down: false,
    });
    let mut row = Vec::new();
    frame.write_flight(&mut row, 17)?;
    let line = std::str::from_utf8(&row)?.trim_end();
    let values: Vec<_> = line.split(',').collect();
    assert_eq!(values.len(), FLIGHT.split(',').count());
    let fields: HashMap<_, _> = FLIGHT.split(',').zip(values).collect();
    assert_eq!(
        (fields["frame"], fields["capture_us"], fields["observed_us"]),
        ("17", "1234", "1678")
    );
    assert_eq!(
        (fields["key_down"], fields["last_key_us"]),
        ("false", "1845")
    );
    assert_eq!(fields["reason"], frame.decision.reason);
    assert_eq!(fields["selected"], "false");
    assert_eq!(
        (
            fields["feet_age_ms"],
            fields["cross_age_ms"],
            fields["hook_age_ms"]
        ),
        ("", "", "")
    );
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
    assert_eq!(
        fs::read_to_string(root.join("detector.id"))?,
        crate::model::detector().to_string()
    );
    assert!(fs::read_to_string(&summary)?.ends_with("1,capture stalled,false,1140000,\n"));
    assert!(!dir.join("frames.rush").exists());
    remove_attempt(&dir)?;
    fs::remove_file(summary)?;
    fs::remove_file(root.join("detector.id"))?;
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

// Each RUSH0003 keyframe begins an independent 60-frame group. Decode
// groups concurrently but deliver every real packet in recording order.
// One bounded queue per reader keeps a slow writer from buffering a run.
fn replay_packets(
    path: &Path,
    count: usize,
    mut consume: impl FnMut(usize, Packet) -> Result<()>,
) -> Result<()> {
    const GROUP: usize = 60;
    const READERS: usize = 6;
    std::thread::scope(|scope| {
        let mut queues = Vec::new();
        for lane in 0..READERS {
            let (send, receive) = std::sync::mpsc::sync_channel(GROUP);
            queues.push(receive);
            scope.spawn(move || {
                let read = || -> Result<()> {
                    let mut source = Replay::open(path)?;
                    assert_eq!(source.format.size, REFERENCE);
                    for i in 0..count {
                        if i / GROUP % READERS != lane {
                            source.next(None)?.context("missing skipped frame")?;
                            continue;
                        }
                        let mut rgba = vec![0; REFERENCE.bytes()];
                        let sample = source.next(Some(&mut rgba))?.context("missing image")?;
                        let packet = Packet {
                            format: source.format,
                            sample,
                            rgba,
                        };
                        if send.send(Ok(packet)).is_err() {
                            break;
                        }
                    }
                    Ok(())
                };
                if let Err(err) = read() {
                    let _ = send.send(Err(err));
                }
            });
        }
        for i in 0..count {
            let packet = queues[i / GROUP % READERS].recv()??;
            consume(i, packet)?;
        }
        Ok(())
    })
}

#[test]
#[ignore = "requires live-32 run 5 and CUDA"]
fn live_annotations_on_recordings() -> Result<()> {
    let started = std::time::Instant::now();
    // Replay the first two clip events through the actual annotation writer.
    // Feed only the original focus and startup flags, never the saved decisions.
    const COUNT: usize = 2450;
    let source = Path::new("recordings/live-32/run-05");
    let csv = fs::read_to_string(source.join("frames.csv"))?;
    let archive = source.join("frames.rush");
    let cache = cache::Cache::for_replay(
        &archive,
        Path::new("recordings/.cache/live-scenes/live-32-run-05.zst"),
    )?;
    let data = if std::env::var("RUSH_REPLAY_MODE").as_deref() == Ok("fresh") {
        None
    } else {
        cache.load()
    };
    let mut cached = data.as_deref();
    // When the scenes are cached, let CUDA initialize while the writer
    // processes the input. Both output impact frames still go through CUDA.
    let init = std::thread::spawn(|| Detector::new(REFERENCE, None));
    let mut detector = std::cell::LazyCell::new(|| {
        init.join()
            .expect("detector initialization panicked")
            .expect("initialize the replay detector")
    });
    println!(
        "Processing {COUNT} frames (cached scenes: {})",
        cached.is_some()
    );
    let dir = PathBuf::from(format!(
        "recordings/test-live-annotations-{}",
        std::process::id()
    ));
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
    let mut impacts = HashMap::new();
    let mut lines = csv.lines().skip(1);
    replay_packets(&archive, COUNT, |i, packet| {
        let line = lines.next().context("missing annotation row")?;
        let fields: Vec<_> = line.split(',').take(6).collect();
        let sample = &packet.sample;
        assert_eq!(
            (i, sample.timestamp_us, sample.observed_us),
            (fields[0].parse()?, fields[1].parse()?, fields[2].parse()?)
        );
        let scene = if let Some(bytes) = &mut cached {
            cache::for_sample(bytes, sample)?
        } else {
            detector.detect(Input::Replay(&packet.rgba), None)?
        };
        counts.push((
            sample.timestamp_us,
            sample.observed_us,
            scene.objects().len(),
        ));
        if matches!(i, 601 | 2230) {
            impacts.insert(i, packet.rgba.clone());
        }
        let mut frame = observation(
            &mut controller,
            scene,
            sample.timestamp_us,
            sample.observed_us,
            fields[4].parse()?,
        );
        frame.starting = fields[5].parse()?;
        if frame.focused && !frame.starting && frame.scene.fragments >= 0 {
            frame.packet = Some(packet);
        }
        tx.send(frame).expect("writer closed before end of replay");
        Ok(())
    })?;
    drop(tx);
    println!("Queued {COUNT} frames at {:.2?}", started.elapsed());
    writer.finish()?;
    println!("Wrote clips at {:.2?}", started.elapsed());
    cache.check_source(&archive)?;
    assert_eq!(counts.len(), COUNT);
    let frames = fs::read_to_string(dir.join("frames.csv"))?;
    let objects = fs::read_to_string(dir.join("objects.csv"))?;
    let mut rows = objects.lines().skip(1);
    assert_eq!(frames.lines().count(), COUNT + 1);
    for (i, (line, &(timestamp, observed, count))) in
        frames.lines().skip(1).zip(&counts).enumerate()
    {
        assert!(
            line.starts_with(&format!("{i},{timestamp},{observed},"))
                && line.ends_with(&format!(",{count},0"))
        );
        for _ in 0..count {
            assert!(
                rows.next()
                    .unwrap()
                    .starts_with(&format!("{i},{timestamp},"))
            );
        }
    }
    assert!(rows.next().is_none());
    let index = dir.join("clips.csv");
    let clips = fs::read_to_string(&index)?;
    let mut events = clips.lines().skip(1);
    // Each clip has its own decoder. Check every output sample and return
    // the impact pixels to the same detector for the independent HP check.
    std::thread::scope(|scope| -> Result<()> {
        let mut checks = Vec::new();
        for (name, start, end, hit, before, after) in [
            ("damage-000601.rush", 566, 691, 601, 97, 87),
            ("healing-002230.rush", 2194, 2320, 2230, 71, 82),
        ] {
            assert_eq!(
                events.next().unwrap(),
                format!(
                    "{name},{start},{end},{hit},{},{before},{after}",
                    hit - start
                )
            );
            let file = dir.join(name);
            let times = &counts[start..=end];
            let check = scope.spawn(move || -> Result<Vec<u8>> {
                let mut clip = Replay::open(&file)?;
                let mut pixels = vec![0; REFERENCE.bytes()];
                let mut impact = None;
                for (offset, &(capture, observed, _)) in times.iter().enumerate() {
                    let sample = clip.next(Some(&mut pixels))?.context("short clip")?;
                    assert_eq!(
                        (sample.timestamp_us, sample.observed_us),
                        (capture, observed)
                    );
                    assert!(sample.space.is_none() && sample.changes.is_empty());
                    if start + offset == hit {
                        impact = Some(pixels.clone());
                    }
                }
                assert!(clip.next(None)?.is_none());
                drop(clip);
                fs::remove_file(file)?;
                impact.context("missing impact frame")
            });
            checks.push((hit, after, check));
        }
        for (hit, after, check) in checks {
            let pixels = check.join().unwrap()?;
            assert!(pixels == impacts[&hit], "impact pixels differ at {hit}");
            assert_eq!(detector.detect(Input::Replay(&pixels), None)?.hp, after);
        }
        Ok(())
    })?;
    assert!(events.next().is_none());
    fs::remove_file(index)?;
    let ending = fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ending-")
        })
        .unwrap();
    let first =
        ending.file_stem().unwrap().to_str().unwrap()["ending-".len()..].parse::<usize>()?;
    assert!(first < COUNT - 1 && counts[COUNT - 1].0 - counts[first].0 <= 2_000_000);
    let mut clip = Replay::open(&ending)?;
    for &(t, _, _) in &counts[first..] {
        assert_eq!(clip.next(None)?.unwrap().timestamp_us, t);
    }
    assert!(clip.next(None)?.is_none());
    drop(clip);
    fs::remove_file(ending)?;
    remove_attempt(&dir)
}

#[test]
fn saved_shadow_session_reproduces_exactly_and_rejects_a_changed_snapshot() -> Result<()> {
    use crate::control::{Policy, learning::Player};
    use crate::model::{
        Mode, ModelSnapshot,
        batch::{AttemptReport, BatchLearner},
    };
    let root = PathBuf::from(format!("recordings/test56-session-{}", std::process::id()));
    let mut session = Session::create(Some(root.clone()))?;
    let dir = session.attempt(1);
    let model = Arc::new(ModelSnapshot::builtin()?);
    let mut batch = BatchLearner::new(model.clone());
    let mut player = Player::new(Policy::default(), Some((model.clone(), Mode::Shadow)));
    let mut gpu = Detector::new(REFERENCE, None)?;
    let mut controller = Controller::default();
    let (tx, writer) = Writer::start(&dir, ClipOptions::default(), true)?;
    let format = crate::recording::Format {
        source: REFERENCE,
        size: REFERENCE,
    };
    for i in 0..5 {
        let rgba = vec![i as u8; REFERENCE.bytes()];
        let t = 1_000_000 + i * 16_667;
        let scene = gpu.detect(Input::Replay(&rgba), None)?;
        let (d, learned) = player.step(&scene, t, t + 600, true);
        let sample = Sample {
            timestamp_us: t,
            observed_us: t + 600,
            edge: scene.edge,
            ..Default::default()
        };
        let mut f = observation(&mut controller, scene, t, t + 600, true);
        f.armed = false;
        f.decision = d;
        f.learning = learned;
        f.packet = Some(Packet {
            format,
            sample,
            rgba,
        });
        f.submit(&tx)?;
    }
    drop(tx);
    let audit = writer.finish()?;
    assert_eq!(audit.summary.frames, 5);
    let stop = Stop {
        reason: "time limit",
        last_key: None,
    };
    session.finish(1, &stop, None)?;
    drop(session);
    let report = AttemptReport {
        attempt: 1,
        score: None,
        complete: true,
        stop: stop.reason.into(),
        key_up: true,
        frames_blake3: audit.digest(),
        summary: audit.summary,
    };
    let log = batch.record(report, Mode::Shadow, false, audit.tape, || false)?;
    assert_eq!(log.change.disposition, "ineligible");
    let pin = dir.join("snapshot.json");
    fs::write(&pin, serde_json::to_vec(model.as_ref())?)?;
    fs::write(dir.join("attempt.json"), serde_json::to_vec(&log)?)?;
    crate::calibration::reproduce_live(&root)?;
    let mut changed = (*model).clone();
    changed.physics.heal += 1.;
    fs::write(&pin, serde_json::to_vec(&changed)?)?;
    assert!(crate::calibration::reproduce_live(&root).is_err());
    let cache = blake3::hash(
        dir.join("frames.rush")
            .canonicalize()?
            .to_string_lossy()
            .as_bytes(),
    )
    .to_hex();
    fs::remove_file(format!("recordings/.cache/saved-scenes/{cache}.zst"))?;
    for file in [
        "learning.csv",
        "diagnostics.csv",
        "flight.csv",
        "snapshot.json",
        "attempt.json",
        "frames.rush",
    ] {
        fs::remove_file(dir.join(file))?;
    }
    remove_attempt(&dir)?;
    fs::remove_file(root.join("runs.csv"))?;
    fs::remove_file(root.join("detector.id"))?;
    fs::remove_dir(root)?;
    Ok(())
}
