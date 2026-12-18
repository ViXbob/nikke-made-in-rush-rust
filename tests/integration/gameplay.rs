use std::path::Path;

use anyhow::{Context, Result};

use crate::recording::Replay;
use crate::vision::{Detector, Input, Scene, Size, kind::*};

const SIZE: Size = Size {
    width: 960,
    height: 740,
};

fn point(s: &Scene, kind: i32, x: i32, y: i32, tolerance: i32) {
    let m = s
        .find(kind)
        .unwrap_or_else(|| panic!("missing {}", name(kind)));
    let (u, v) = m.center();
    assert!(
        (u - x).abs() <= tolerance && (v - y).abs() <= tolerance,
        "expected {} at ({x},{y}), got {m:?}",
        name(kind)
    );
}

#[test]
fn result_card_decodes_gold_digits_and_rejects_incomplete_panels() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    for (text, expected) in [("232445", 232445), ("106789", 106789)] {
        let mut rgba = vec![0; SIZE.bytes()];
        let mut set = |x: i32, y: i32, color: [u8; 4]| {
            let i = (y * 960 + x) as usize * 4;
            rgba[i..i + 4].copy_from_slice(&color);
        };
        let gold = [249, 189, 34, 255];
        for (x, y) in [(361, 392), (370, 548), (490, 545)] {
            set(x, y, [255; 4]);
        }
        set(372, 112, gold);
        // Draw slanted bars with the three horizontal strokes followed by
        // the two left and two right strokes. Keep this fixture independent
        // of the CUDA reader's bit numbering.
        let strokes = [
            "tbulrv", "rv", "tmblr", "tmbrv", "murv", "tmbuv", "tmbulv", "trv", "tmbulrv", "tmburv",
        ];
        for (i, ch) in text.bytes().enumerate() {
            let shape = strokes[(ch - b'0') as usize];
            for y in 0i32..21 {
                for x in -10i32..=10 {
                    let lit = (shape.contains('t') && y < 3)
                        || (shape.contains('b') && y >= 17)
                        || (shape.contains('m') && (8..=11).contains(&y))
                        || (x <= -7 && shape.contains(if y <= 9 { 'u' } else { 'l' }))
                        || (x >= 7 && shape.contains(if y <= 9 { 'r' } else { 'v' }));
                    if lit {
                        set(420 + i as i32 * 24 + x + (10 - y) / 5, 517 + y, gold);
                    }
                }
            }
        }
        let s = gpu.detect(Input::Replay(&rgba), None)?;
        assert_eq!(s.total_score, expected);
        assert!(s.objects().is_empty());
        rgba[(392 * 960 + 361) * 4..][..4].fill(0);
        assert_eq!(gpu.detect(Input::Replay(&rgba), None)?.total_score, -1);
    }
    Ok(())
}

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
        file.next(Some(&mut pixels))?
            .context("missing result card")?;
        let s = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!(s.total_score, expected, "{clip} frame {frame}");
        assert_eq!((s.metres, s.gold, s.silver), (-1, -1, -1));
        assert!(s.objects().is_empty());
    }
    Ok(())
}

fn span(s: &Scene, kind: i32, l: i32, r: i32) {
    assert!(
        s.objects()
            .iter()
            .any(|m| m.kind == kind && m.left.abs_diff(l) <= 4 && m.right.abs_diff(r) <= 4),
        "missing {} at {l}..{r}",
        name(kind)
    );
}

#[test]
fn synthetic_cuda_components_and_terrain() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut rgba = vec![255; SIZE.bytes()];
    let blank = gpu.detect(Input::Replay(&rgba), None)?;
    assert!(blank.objects().is_empty());
    assert_eq!(blank.hp, -1);

    // Two dark-rimmed coins, a bright patch of scenery without a
    // rim, and a hazard above a platform bordering an exposed gap.
    rgba.fill(0);
    let mut set = |x: i32, y: i32, c: [u8; 4]| {
        let i = (y * 960 + x) as usize * 4;
        rgba[i..i + 4].copy_from_slice(&c);
    };
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        set(x, y, [255; 4]);
    }
    set(425, 53, [205, 168, 52, 255]);
    for x in 209..751 {
        if !(420..610).contains(&x) {
            set(x, 594, [148, 34, 30, 255]);
            set(x, 597, [239, 184, 67, 255]);
        } else {
            set(x, 597, [19, 11, 5, 255]);
        }
        if (300..380).contains(&x) {
            for y in 561..572 {
                set(x, y, [44, 215, 35, 255]);
            }
        }
    }
    for (cx, c) in [
        (441, [210, 155, 42, 255]),
        (479, [125, 142, 146, 255]),
        (620, [210, 155, 42, 255]),
    ] {
        for dy in -20..=20 {
            for dx in -20..=20 {
                let rr = dx * dx + dy * dy;
                if rr <= 225 {
                    set(cx + dx, 414 + dy, c);
                } else if cx == 620 {
                    set(cx + dx, 414 + dy, [95, 52, 42, 255]);
                }
            }
        }
    }
    let scene = gpu.detect(Input::Replay(&rgba), None)?;
    assert_eq!(scene, gpu.detect(Input::Replay(&rgba), None)?);
    point(&scene, GOLD, 441, 414, 1);
    point(&scene, SILVER, 479, 414, 1);
    assert_eq!(scene.objects().iter().filter(|m| m.kind == GOLD).count(), 1);
    span(&scene, LASER, 300, 380);
    span(&scene, FLOOR, 209, 420);
    span(&scene, GAP, 420, 610);
    span(&scene, FLOOR, 610, 751);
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
