//! Optional regressions against local .rush recordings.
use std::path::Path;

use anyhow::{Context, Result};

use super::{SIZE, point, span};
use rush::recording::Replay;
use rush::vision::{Detector, Input, Scene, kind::*};

#[test]
#[ignore = "uses the two local full-length manual runs"]
fn full_run_results() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    for (clip, frame, expected) in [
        ("recordings/real-01.rush", 5580, 232_445),
        ("recordings/real-02.rush", 8100, 370_275),
    ] {
        let mut file = Replay::open(Path::new(clip))?;
        assert_eq!(file.format.size, SIZE);
        // Skip compressed blocks between the opening frame and the result.
        file.next(Some(&mut pixels))?
            .context("missing first frame")?;
        assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.total_score, -1);
        for _ in 1..frame {
            file.next(None)?.context("truncated recording")?;
        }
        let start = file
            .next(Some(&mut pixels))?
            .context("missing result card")?
            .timestamp_us;
        let s = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!(s.total_score, expected, "{clip} frame {frame}");
        assert_eq!(s.training_restart, 1, "{clip} frame {frame}");
        // Cover the restart button without disturbing the score.
        pixels[640 * 960 * 4..675 * 960 * 4].fill(0);
        let covered = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!(
            (covered.total_score, covered.training_restart),
            (expected, 0)
        );
        assert_eq!((s.metres, s.gold, s.silver), (-1, -1, -1));
        assert!(s.objects().is_empty());
        // Check that the complete card survives the two-second read-only
        // settling interval and the next five pre-click observations.
        let mut settled = 0;
        while settled < 5 {
            let sample = file.next(Some(&mut pixels))?.context("short result card")?;
            let card = gpu.detect(Input::Replay(&pixels), None)?;
            assert_eq!(
                (card.total_score, card.training_restart),
                (expected, 1),
                "{clip}"
            );
            if sample.timestamp_us - start >= 2_000_000 {
                settled += 1;
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the local 12-second manual-run.rush calibration clip"]
fn labeled_gameplay_frames() -> Result<()> {
    let mut replay = Replay::open(Path::new("recordings/manual-run.rush"))?;
    let size = replay.format.size;
    assert_eq!((size.width, size.height), (960, 740));
    let mut gpu = Detector::new(size, None)?;
    let mut pixels = vec![0; size.bytes()];
    // Manually inspected full floors, exposed ends, gaps, and Rush flashes.
    // Old detector results are not ground truth for the revised kernel.
    let labels = [
        (76, Some((209, 751))),
        (210, Some((209, 751))),
        (270, None),
        (330, Some((209, 751))),
        (360, Some((209, 640))),
        (395, Some((674, 751))),
        (450, Some((209, 751))),
        (510, None),
        (550, None),
        (561, Some((209, 751))),
        (583, None),
        (597, None),
        (600, None),
        (606, None),
        (702, Some((209, 751))),
    ];
    let mut index = 0;
    for (target, expected) in labels {
        while index < target {
            replay.next(None)?.context("missing frame")?;
            index += 1;
        }
        replay
            .next(Some(&mut pixels))?
            .context("missing labeled frame")?;
        let edge = gpu.detect(Input::Replay(&pixels), None)?.edge;
        if let Some((left, right)) = expected {
            assert!(
                edge.left.abs_diff(left) <= 3
                    && edge.right.abs_diff(right) <= 3
                    && edge.y.abs_diff(582) <= 2,
                "frame {target}: {edge:?}"
            );
        } else {
            assert_eq!(edge.support, 0, "frame {target}: {edge:?}");
        }
        index += 1;
    }
    Ok(())
}

fn inspect(clip: &str, mut check: impl FnMut(usize, &Scene)) -> Result<usize> {
    let mut file = Replay::open(Path::new(clip))?;
    assert_eq!(file.format.size, SIZE);
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    let mut i = 0;
    let mut last = None;
    while file.next(Some(&mut pixels))?.is_some() {
        let s = gpu
            .detect(Input::Replay(&pixels), None)
            .with_context(|| format!("frame {i}"))?;
        assert_eq!(s.overflow, 0, "frame {i}");
        assert!(
            s.objects().iter().all(|m| m.left >= 209
                && m.right <= 751
                && m.left < m.right
                && m.top >= 0
                && m.bottom <= 740
                && m.top < m.bottom
                && (1..=100).contains(&m.quality)),
            "out-of-bounds detection at {i}"
        );
        // These clips each cover a continuous segment of one run.
        if let Some((prev, gold, silver)) = last {
            assert!(
                (prev..=prev + 1).contains(&s.metres) && s.gold >= gold && s.silver >= silver,
                "inconsistent HUD at frame {i}"
            );
        }
        last = Some((s.metres, s.gold, s.silver));
        check(i, &s);
        i += 1;
    }
    Ok(i)
}

#[test]
#[ignore = "uses the local 12-second manual gameplay recording"]
fn manual_rush_regressions() -> Result<()> {
    let frames = inspect("recordings/manual-run.rush", |i, s| {
        if (572..=610).contains(&i) {
            assert!(
                s.find(GAP).is_none() && s.find(FLOOR).is_none(),
                "Rush wipe at {i}"
            );
        }
        if (679..=693).contains(&i) {
            assert!(s.find(ANCHOR).is_none(), "coin grid at {i}");
        }
        assert!(
            s.objects().iter().filter(|m| m.kind == ANCHOR).count() <= 1,
            "duplicate chandelier at {i}"
        );
        match i {
            0 => {
                span(s, FLOOR, 209, 751);
                span(s, LASER, 371, 751);
                point(s, PLAYER, 293, 491, 5);
                point(s, FEET, 279, 526, 6);
                point(s, ANCHOR, 586, 287, 4);
                assert_eq!(
                    (s.metres, s.gold, s.silver, s.fragments),
                    (932, 718, 363, 2)
                );
            }
            20 => {
                point(s, HOOK, 349, 288, 5);
                point(s, ANCHOR, 363, 287, 4);
            }
            40 => {
                point(s, FRAGMENT, 623, 380, 4);
                point(s, FEET, 285, 404, 6);
            }
            178 => assert!(s.find(ANCHOR).is_none()),
            220 => assert!((584..=595).contains(&s.find(FEET).unwrap().center().1)),
            240 => {
                span(s, FLOOR, 209, 437);
                span(s, GAP, 438, 751);
            }
            266 => {
                span(s, GAP, 209, 751);
                point(s, SHIELD, 510, 496, 5);
            }
            330 => {
                span(s, FLOOR, 209, 751);
                assert!(s.find(BUBBLE).is_some());
            }
            366 => assert_eq!(s.metres, 1043),
            390 => {
                span(s, FLOOR, 209, 266);
                span(s, GAP, 267, 736);
                span(s, FLOOR, 737, 751);
            }
            395 => {
                point(s, ANCHOR, 439, 287, 4);
                point(s, HOOK, 397, 288, 5);
                point(s, FEET, 258, 481, 6);
                span(s, GAP, 209, 674);
                span(s, FLOOR, 674, 751);
                assert_eq!(
                    (s.metres, s.gold, s.silver, s.fragments),
                    (1052, 832, 407, 3)
                );
                assert!((64..=68).contains(&s.hp));
            }
            464 => point(s, MAGNET, 678, 533, 5),
            510 => {
                span(s, GAP, 209, 751);
                point(s, ANCHOR, 395, 287, 4);
            }
            530 => {
                point(s, FRAGMENT, 590, 458, 4);
                assert!(s.find(SILVER).is_some());
            }
            583 | 601 => {
                assert!(s.find(PLAYER).is_none());
                assert_eq!((s.rush, s.hp), (100, -1));
            }
            640 => {
                assert!(s.rush > 90);
                span(s, FLOOR, 209, 751);
            }
            675 => point(s, ANCHOR, 276, 287, 4),
            700 => assert!(s.find(PLAYER).is_some()),
            _ => {}
        }
    })?;
    assert_eq!(frames, 720);
    Ok(())
}

#[test]
#[ignore = "uses the local four-second Space validation recording"]
fn tutorial_regressions() -> Result<()> {
    let frames = inspect("recordings/space-validation.rush", |i, s| {
        span(s, FLOOR, 209, 751);
        assert!(
            s.find(GAP).is_none() && s.find(PLAYER).is_some() && s.find(FEET).is_some(),
            "continuous floor and visible player at {i}"
        );
        match i {
            0 => {
                assert_eq!((s.metres, s.gold, s.silver, s.fragments), (162, 45, 37, 1));
                point(s, ANCHOR, 571, 287, 4);
                span(s, LASER, 358, 515);
                point(s, PLAYER, 296, 540, 4);
                point(s, FEET, 308, 590, 6);
            }
            40 | 60 | 180 => assert!(s.find(LASER).is_none()),
            100 => {
                span(s, LASER, 378, 751);
                point(s, ANCHOR, 591, 287, 4);
            }
            120 => point(s, HOOK, 333, 288, 5),
            160 => point(s, FRAGMENT, 367, 380, 5),
            220 => {
                assert_eq!((s.metres, s.gold, s.silver, s.fragments), (218, 79, 55, 2));
            }
            _ => {}
        }
    })?;
    assert_eq!(frames, 240);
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
