//! Image-level checks use independent frame labels from retained live runs.
use super::{SIZE, point, span};
use anyhow::{Context, Result};
use rush::recording::Replay;
use rush::vision::{Detector, Input, Scene, kind::*};
use std::path::Path;

fn inspect(
    gpu: &mut Detector,
    session: usize,
    run: usize,
    frames: &[usize],
    mut check: impl FnMut(usize, &Scene),
) -> Result<()> {
    let path = format!("recordings/live-{session}/run-{run:02}/frames.rush");
    let mut archive = Replay::open(Path::new(&path))?;
    assert_eq!(archive.format.size, SIZE);
    let mut pixels = vec![0; SIZE.bytes()];
    let mut next = 0;
    for &i in frames {
        assert!(next <= i);
        while next < i {
            archive.next(None)?.context("missing preceding frame")?;
            next += 1;
        }
        let frame = archive
            .next(Some(&mut pixels))?
            .context("missing labeled frame")?;
        assert!(frame.space.is_none() && frame.changes.is_empty());
        let scene = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!(scene.overflow, 0, "{path} frame {i}");
        check(i, &scene);
        next += 1;
    }
    Ok(())
}

#[test]
#[ignore = "requires live-32 archives and CUDA"]
fn labeled_gameplay_frames() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    inspect(&mut gpu, 32, 2, &[3124, 3190], |i, s| {
        assert_eq!(s.hp, -1);
        if i == 3124 {
            assert_eq!(s.rush, 21);
            point(s, HOOK, 330, 289, 1);
            point(s, ANCHOR, 381, 287, 1);
        } else {
            assert_eq!(s.rush, 1);
            assert!(s.find(HOOK).is_none());
            span(s, FLOOR, 209, 751);
        }
    })?;
    inspect(&mut gpu, 32, 4, &[6342, 6376, 6394], |i, s| match i {
        6342 => {
            span(s, GAP, 210, 750);
            point(s, HOOK, 223, 289, 1);
            point(s, HEALING, 286, 460, 1);
            assert!(s.find(PLAYER).is_none() && s.find(FEET).is_none());
            assert!(s.find(LASER).is_none());
        }
        6376 => {
            point(s, PLAYER, 287, 382, 1);
            point(s, FEET, 319, 412, 1);
            point(s, ANCHOR, 595, 287, 1);
        }
        6394 => {
            assert_eq!((s.hp, s.rush), (0, -1));
            span(s, GAP, 210, 605);
            span(s, FLOOR, 607, 751);
        }
        _ => unreachable!(),
    })?;
    inspect(
        &mut gpu,
        32,
        5,
        &[2, 575, 601, 2220, 2230, 2271, 8380, 8395, 8815, 10367],
        |i, s| {
            match i {
                // Startup contains the preceding run's result.
                2 => assert_eq!((s.total_score, s.training_restart), (263_530, 1)),
                575 | 601 => {
                    let x = if i == 575 { 470 } else { 249 };
                    point(s, OBSTACLE, x, 553, 1);
                    assert_eq!(s.find(OBSTACLE).unwrap().top, 510);
                    assert_eq!(s.hp, if i == 575 { 98 } else { 87 });
                }
                2220 => {
                    point(s, CHOCOLATE, 457, 382, 1);
                    assert!(s.find(BUBBLE).is_some());
                }
                2230 => assert!(s.find(LASER).is_none()),
                2271 => {
                    span(s, LASER, 453, 751);
                    point(s, HEALING, 286, 525, 1);
                }
                8380 | 8395 => {
                    let mut rabbits: Vec<_> = s
                        .objects()
                        .iter()
                        .filter(|m| m.kind == OBSTACLE && m.top == 510)
                        .map(|m| m.center().0)
                        .collect();
                    rabbits.sort_unstable();
                    assert_eq!(
                        rabbits,
                        if i == 8380 {
                            [502, 540, 578]
                        } else {
                            [286, 324, 362]
                        }
                    );
                    assert_eq!(s.hp, 17);
                }
                8815 => {
                    span(s, FLOOR, 209, 283);
                    span(s, GAP, 285, 750);
                }
                10367 => {
                    assert_eq!((s.hp, s.rush), (9, -1));
                    point(s, ANCHOR, 631, 287, 1);
                    assert!(s.objects().iter().any(|m| m.kind == GOLD));
                }
                _ => unreachable!(),
            }
        },
    )
}

#[test]
#[ignore = "requires live-36 gameplay archives and CUDA"]
fn actual_coin_plates_preserve_loops_and_narrow_threes() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    // Independently read labels on the archived pixels. Old frames.csv
    // is intentionally different on the ambiguous zero and three.
    for (run, labels) in [
        (1, &[(11234, 1054)][..]),
        (
            2,
            &[(5138, 487), (11048, 1320), (11074, 1331), (11173, 1335)][..],
        ),
        (
            3,
            &[
                (3339, 293),
                (11491, 1529),
                (11492, 1530),
                (11565, 1530),
                (11620, 1530),
            ][..],
        ),
    ] {
        let frames = labels.iter().map(|&(frame, _)| frame).collect::<Vec<_>>();
        inspect(&mut gpu, 36, run, &frames, |frame, scene| {
            let silver = labels.iter().find(|(i, _)| *i == frame).unwrap().1;
            assert_eq!(scene.silver, silver, "live-36/{run} frame {frame}");
            if frame == *frames.last().unwrap() {
                assert_eq!(
                    100 * scene.metres + 50 * scene.gold + 5 * scene.silver,
                    [529620, 503175, 538950][run - 1]
                );
            }
        })?;
    }
    for (run, labels) in [
        (
            1,
            &[
                (6890, 1491),
                (6891, 1491),
                (8070, 1983),
                (8077, 1983),
                (9050, 2231),
                (9051, 2231),
            ][..],
        ),
        (
            2,
            &[(7583, 1491), (7584, 1491), (7585, 1491), (9458, 1901)][..],
        ),
    ] {
        let frames = labels.iter().map(|&(i, _)| i).collect::<Vec<_>>();
        inspect(&mut gpu, 36, run, &frames, |i, s| {
            let gold = labels.iter().find(|(j, _)| *j == i).unwrap().1;
            assert_eq!(s.gold, gold, "live-36/{run} frame {i}");
        })?;
    }
    Ok(())
}

fn normalized_snapshot(file: &str) -> Result<Vec<u8>> {
    use std::{fs::File, io::BufReader};
    let mut reader = png::Decoder::new(BufReader::new(File::open(file)?)).read_info()?;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .context("oversized result screenshot")?
    ];
    let info = reader.next_frame(&mut bytes)?;
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight)
    );
    let (w, h) = (info.width as usize, info.height as usize);
    assert!(w >= 960 && h >= 740);
    // Snapshot PNGs are full-size RGBA. Average the same source footprint
    // as normalize() in kernels/terrain.cu before passing them to CUDA.
    let mut normalized = vec![0; SIZE.bytes()];
    for (i, out) in normalized.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % 960, i / 960);
        let mut sum = [0u32; 4];
        let mut n = 0;
        for v in y * h / 740..(y + 1) * h / 740 {
            for u in x * w / 960..(x + 1) * w / 960 {
                let k = (v * w + u) * 4;
                for (s, p) in sum.iter_mut().zip(&bytes[k..k + 4]) {
                    *s += u32::from(*p);
                }
                n += 1;
            }
        }
        *out = sum.map(|v| (v / n) as u8);
    }
    Ok(normalized)
}

#[test]
#[ignore = "requires the live-38 run 6 training card and CUDA"]
fn live_38_adjacent_ones_and_training_controls() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let plate = normalized_snapshot("recordings/live-38/analysis/run-06/post-run.png")?;
    let card = gpu.detect(Input::Replay(&plate), None)?;
    assert_eq!(
        (card.total_score, card.training_restart, card.menu),
        (110_550, 1, 0)
    );
    // The score is independently known from the visible counters.
    // Only a complete training title and unobstructed restart can authorize input.
    for (x, y, w, h) in [(445, 101, 32, 11), (528, 650, 50, 15), (431, 525, 11, 2)] {
        let mut covered = plate.clone();
        for row in y..y + h {
            covered[4 * (row * 960 + x)..4 * (row * 960 + x + w)].fill(0);
        }
        let scene = gpu.detect(Input::Replay(&covered), None)?;
        assert_eq!(scene.total_score, if y == 525 { -1 } else { 110_550 });
        assert_eq!(scene.training_restart, 0);
        assert_eq!(scene.menu, 0);
    }
    Ok(())
}

#[test]
#[ignore = "requires live-28 result screenshots and CUDA"]
fn live_28_training_results_accept_the_record_banner() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    for (file, score) in [
        ("run-02/result-before-start.png", 483_215),
        ("run-03/result-before-start.png", 145_615),
        ("result.png", 589_045),
    ] {
        let mut rgba = normalized_snapshot(&format!("recordings/live-28/analysis/{file}"))?;
        let result = gpu.detect(Input::Replay(&rgba), None)?;
        assert_eq!(
            (result.total_score, result.training_restart),
            (score, 1),
            "{file}"
        );
        assert_eq!(result.menu, 0);
        assert!(result.objects().is_empty());
        // A complete score with a covered restart label must never allow a click.
        for y in 650..=664 {
            rgba[4 * (y * 960 + 528)..4 * (y * 960 + 578)].fill(0);
        }
        let covered = gpu.detect(Input::Replay(&rgba), None)?;
        assert_eq!((covered.total_score, covered.training_restart), (score, 0));
        if file == "result.png" {
            assert!(rgba[(545 * 960 + 490) * 4 + 2] < 205);
            for y in 542..=554 {
                rgba[4 * (y * 960 + 440)..4 * (y * 960 + 470)].fill(0);
            }
            let partial = gpu.detect(Input::Replay(&rgba), None)?;
            assert_eq!((partial.total_score, partial.training_restart), (-1, 0));
        }
    }
    Ok(())
}
