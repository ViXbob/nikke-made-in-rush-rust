use super::*;
use crate::control::{Action, Controller};
use crate::recording::Replay;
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
    let (tx, writer) = Writer::start(&dir)?;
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
    remove_attempt(&dir)?;
    fs::remove_file(summary)?;
    fs::remove_dir(root)?;
    Ok(())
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
        let (tx, writer) = Writer::start(&dir)?;
        let mut controller = Controller::default();
        let mut counts = Vec::new();
        while let Some(sample) = replay.next(Some(&mut pixels))? {
            let scene = detector.detect(Input::Replay(&pixels), None)?;
            assert_eq!(
                scene.menu,
                0,
                "unexpected menu in {name} at frame {}",
                counts.len()
            );
            counts.push((sample.timestamp_us, scene.objects().len()));
            observation(
                &mut controller,
                scene,
                sample.timestamp_us,
                sample.observed_us,
                sample.space.is_some(),
            )
            .submit(&tx)?;
        }
        drop(tx);
        writer.finish()?;
        assert_eq!(counts.len(), expected);
        let frames = fs::read_to_string(dir.join("frames.csv"))?;
        let objects = fs::read_to_string(dir.join("objects.csv"))?;
        let mut rows = objects.lines().skip(1);
        assert_eq!(frames.lines().count(), expected + 1);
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
