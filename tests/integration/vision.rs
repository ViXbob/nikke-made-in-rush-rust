//! Synthetic frames exercise the CUDA detector without a game window.
use super::{SIZE, point, span};
use anyhow::Result;
use rush::vision::{Detector, Edge, Input, Size, kind::*, menu};

#[test]
fn counter_crossbars_distinguish_narrow_three_and_asymmetric_zero() -> Result<()> {
    // Binary silhouettes from live-36. The 3 has the same width as 1,
    // and the 0 has a right stem that reaches one of its center columns.
    // The 8 has just one row connecting both center columns.
    let rows = [
        ".##..###...####...####.",
        "###..####.######.######",
        "###..####.##.###.###.##",
        ".##....##.##.###.##..##",
        ".##....##.##.###.##..##",
        ".##....##.##.###.###.##",
        ".##..####.##.###.######",
        ".##..####.##.###.##..##",
        ".##....##.##.###.##..##",
        ".##....##.##.###.##..##",
        ".##....##.##.###.##..##",
        "####.####.######.######",
        "####.####.#####..######",
    ];
    check_counter(&rows, 1308)
}

#[test]
fn counter_stems_distinguish_wide_one_and_closed_upper_bowl() -> Result<()> {
    // The first and third shapes caused the gold reversals in live-36
    // run 1 at 6891 and 8070. Controls have the same five and seven
    // column widths but keep a real 3 and an open-topped 6.
    let rows = [
        ".##....###....###....####..",
        ".###..#####.######..######.",
        ".###..#####.###.##..#####..",
        ".###.....##.###.##..###....",
        ".###.....##.###.##..###....",
        ".###.....##.###.##..######.",
        ".###...####..#####..#######",
        ".###...####.###.##..###.###",
        ".###.....##.###.###.###.###",
        ".###.....##.###.###.###.###",
        ".###.....##.###.###.###.###",
        "#####.#####.######..#######",
        "#####.#####..#####...#####.",
    ];
    check_counter(&rows, 1386)
}

fn check_counter(rows: &[&str; 13], expected: i32) -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![255; SIZE.bytes()];
    pixels[4 * (53 * 960 + 425) + 2] = 0;
    pixels[4 * (41 * 960 + 481) + 1] = 0;
    for left in [445, 528] {
        for (y, row) in rows.iter().enumerate() {
            for (x, ink) in row.bytes().enumerate() {
                if ink == b'#' {
                    pixels[4 * ((48 + y) * 960 + left + x)..][..3].fill(0);
                }
            }
        }
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    assert_eq!((scene.gold, scene.silver), (expected, expected));
    assert_eq!(scene.total_score, -1);
    assert_eq!(scene.training_restart, 0);
    Ok(())
}

#[test]
fn narrow_one_touching_a_four_keeps_its_own_stem() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![255; SIZE.bytes()];
    pixels[4 * (53 * 960 + 425) + 2] = 0;
    pixels[4 * (41 * 960 + 481) + 1] = 0;
    // Counter silhouettes. The foot of 1 and the diagonal of 4 occupy
    // adjacent columns, while the separate silver counter reads 7.
    let mut draw = |left: usize, rows: &[&str]| {
        for (j, row) in rows.iter().enumerate() {
            for (k, p) in row.bytes().enumerate() {
                if p == b'#' {
                    pixels[4 * ((j + 48) * 960 + left + k)..][..3].fill(0);
                }
            }
        }
    };
    draw(
        445,
        &[
            ".##.....##.",
            "###....####",
            "###....####",
            ".##...#####",
            ".##...#####",
            ".##..##.###",
            ".##..##.###",
            ".##..##.###",
            ".##.###.###",
            ".##.#######",
            ".##..######",
            "####....###",
            "####....###",
        ],
    );
    draw(
        530,
        &[
            "######", "######", "....##", "..###.", "..###.", "..###.", ".####.", ".###..",
            "####..", "####..",
        ],
    );
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    assert_eq!((scene.gold, scene.silver), (14, 7));
    Ok(())
}

#[test]
fn event_buttons_require_their_own_panel_and_label() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    let white = [255; 4];
    let gold = [255, 208, 81, 255];
    let point = |image: &mut [u8], x: usize, y: usize, color: [u8; 4]| {
        let i = 4 * (960 * y + x);
        image[i..i + 4].copy_from_slice(&color);
    };
    for x in [414, 432, 442, 480, 520, 530, 552, 561, 571] {
        point(&mut pixels, x, 548, gold);
    }
    for x in [404, 414, 442, 463, 480, 497, 508, 530, 561] {
        point(&mut pixels, x, 574, gold);
    }
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    for (x, y) in [(658, 106), (685, 110), (734, 110), (786, 106)] {
        point(&mut pixels, x, y, white);
    }
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, menu::TITLE);
    pixels[540 * 960 * 4..580 * 960 * 4].fill(0);
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);

    pixels.fill(0);
    for (x, y) in [
        (330, 73),
        (336, 73),
        (350, 75),
        (367, 75),
        (380, 75),
        (388, 75),
        (419, 115),
        (424, 149),
        (434, 182),
        (470, 118),
        (477, 147),
        (487, 172),
    ] {
        point(&mut pixels, x, y, white);
    }
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    for x in [420, 440, 447, 455, 475, 501, 513, 534, 540, 547, 553] {
        point(&mut pixels, x, 670, white);
    }
    for x in [396, 562] {
        point(&mut pixels, x, 684, gold);
    }
    for x in [420, 485, 540] {
        point(&mut pixels, x, 684, white);
    }
    assert_eq!(
        gpu.detect(Input::Replay(&pixels), None)?.menu,
        menu::SETTINGS
    );
    let row = 960 * 4;
    pixels.copy_within(65 * row..85 * row, 66 * row);
    assert_eq!(
        gpu.detect(Input::Replay(&pixels), None)?.menu,
        menu::SETTINGS
    );
    // A mix of glyphs from two rows must not match either complete title.
    point(&mut pixels, 350, 76, [0; 4]);
    point(&mut pixels, 350, 75, white);
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    point(&mut pixels, 350, 76, white);
    point(&mut pixels, 420, 670, [0; 4]);
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    point(&mut pixels, 420, 670, white);
    pixels[65 * 960 * 4..86 * 960 * 4].fill(0);
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    Ok(())
}

#[test]
fn pause_resume_requires_the_cross_heading_and_both_lower_buttons() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    let offset = |x: usize, y: usize| 4 * (y * 960 + x);
    for (x, y) in [
        (638, 267),
        (652, 267),
        (644, 273),
        (636, 279),
        (648, 280),
        (480, 323),
    ] {
        pixels[offset(x, y)..][..4].fill(255);
    }
    for y in (432..=442).step_by(5) {
        for dx in [0, 94] {
            pixels[offset(354 + dx, y)..][..4].fill(50);
            pixels[offset(509 + dx, y)..][..4].copy_from_slice(&[255, 121, 11, 255]);
        }
    }
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, 0);
    for y in 268..278 {
        pixels[offset(474, y)..offset(494, y)].fill(255);
    }
    assert_eq!(gpu.detect(Input::Replay(&pixels), None)?.menu, menu::PAUSE);
    for (x, y) in [(644, 273), (652, 267), (354, 437), (603, 442)] {
        let mut partial = pixels.clone();
        partial[offset(x, y)..][..4].fill(0);
        assert_eq!(gpu.detect(Input::Replay(&partial), None)?.menu, 0);
    }
    Ok(())
}

#[test]
fn handles_native_and_untrusted_sizes() {
    assert_eq!(Size::normalized(2669, 2059).unwrap().height, 740);
    assert_eq!(Size::normalized(1920, 1478).unwrap().height, 740);
    assert_eq!(Size::normalized(1920, 1484).unwrap().height, 742);
    assert_eq!(Size::normalized(960, 739).unwrap().height, 739);
    assert_eq!(
        Size::normalized(2764, 2130).unwrap(),
        Size {
            width: 960,
            height: 740
        }
    );
    assert!(Size::normalized(0, 0).is_err());
    assert!(Size::normalized(u32::MAX, 2048).is_err());
    assert!(Size::normalized(128, 16384).is_err());
}

#[test]
fn gpu_detects_lit_and_dimmed_platforms_and_rejects_partial_stripes() -> Result<()> {
    let size = Size {
        width: 320,
        height: 260,
    };
    let mut detector = Detector::new(size, None)?;
    let mut pixels = vec![0; size.bytes()];
    assert_eq!(
        detector.detect(Input::Replay(&pixels), None)?.edge,
        Edge::default()
    );
    assert!(
        detector
            .detect(Input::Replay(&pixels[..128]), None)
            .is_err()
    );
    for scale in [1, 2] {
        pixels.fill(0);
        for y in 205..=210 {
            let color = if y == 205 || y == 210 {
                [100 * scale, 78 * scale, 32 * scale, 255]
            } else {
                [68 * scale, 24 * scale, 13 * scale, 255]
            };
            for x in 30..190 {
                if (84..88).contains(&x) {
                    continue;
                }
                let i = (y * 320 + x) * 4;
                pixels[i..i + 4].copy_from_slice(&color);
            }
            if y == 205 {
                assert_eq!(
                    detector.detect(Input::Replay(&pixels), None)?.edge,
                    Edge::default()
                );
            }
        }
        let expected = Edge {
            left: 30,
            right: 190,
            y: 205,
            support: 156,
        };
        assert_eq!(
            detector.detect(Input::Replay(&pixels), None)?.edge,
            expected
        );
    }
    Ok(())
}

#[test]
fn result_card_decodes_gold_digits_and_rejects_incomplete_panels() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    for (text, expected) in [
        ("232445", 232445),
        ("106789", 106789),
        ("241810", 241810),
        ("589045", 589045),
    ] {
        let mut rgba = vec![0; SIZE.bytes()];
        let mut set = |x: i32, y: i32, color: [u8; 4]| {
            let i = (y * 960 + x) as usize * 4;
            rgba[i..i + 4].copy_from_slice(&color);
        };
        let gold = [249, 189, 34, 255];
        for (x, y) in [(361, 392), (370, 548), (490, 545)] {
            set(x, y, [255; 4]);
        }
        if text == "241810" {
            set(372, 112, [85, 68, 24, 255]);
            set(372, 113, gold);
        } else {
            set(372, 112, gold);
        }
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
        if text == "589045" {
            // A colored stripe alone is not a banner. Add separated
            // dark outlines around the lettering before accepting it.
            for x in 425..535 {
                for y in 541..554 {
                    let i = 4 * (y * 960 + x);
                    rgba[i..i + 4].copy_from_slice(if (442..518).contains(&x) {
                        &gold
                    } else {
                        &[255; 4]
                    });
                }
            }
            assert_eq!(gpu.detect(Input::Replay(&rgba), None)?.total_score, -1);
            for x in 442..518 {
                for y in 541..554 {
                    if !(544..=551).contains(&y) || x % 8 < 2 {
                        let i = 4 * (y * 960 + x);
                        rgba[i..i + 4].fill(0);
                    }
                }
            }
        }
        let s = gpu.detect(Input::Replay(&rgba), None)?;
        assert_eq!(s.total_score, expected);
        assert_eq!(
            s.training_restart, 0,
            "score alone cannot authorize a restart"
        );
        assert!(s.objects().is_empty());
        if text == "589045" {
            let mut covered = rgba.clone();
            for row in 517..=537 {
                covered[4 * (row * 960 + 385)..4 * (row * 960 + 576)].fill(0);
            }
            let missing = gpu.detect(Input::Replay(&covered), None)?;
            assert_eq!((missing.total_score, missing.training_restart), (-1, 0));
        }
        rgba[(392 * 960 + 361) * 4..][..4].fill(0);
        assert_eq!(gpu.detect(Input::Replay(&rgba), None)?.total_score, -1);
    }
    Ok(())
}

#[test]
fn slanted_one_requires_a_flag_and_an_intact_off_center_stem() -> Result<()> {
    // The two ones in live-38's 110550 score have different covered
    // center columns after de-skewing. The second has only 11 lit rows.
    let glyph = [
        ".##..................",
        "####.................",
        "####.................",
        ".####......##..###.##",
        ".####################",
        "...##################",
        "...##############.###",
    ];
    let mut gpu = Detector::new(SIZE, None)?;
    for defect in ["none", "flag", "stem", "side"] {
        let mut rgba = vec![0; SIZE.bytes()];
        let gold = [249, 189, 34, 255];
        let mut set = |x: usize, y: usize, color: [u8; 4]| {
            rgba[(960 * y + x) * 4..][..4].copy_from_slice(&color);
        };
        for (x, y) in [(361, 392), (370, 548), (490, 545)] {
            set(x, y, [255; 4]);
        }
        set(372, 113, gold);
        for (col, shape) in glyph.iter().enumerate() {
            for (row, pixel) in shape.bytes().enumerate() {
                let lit = match (defect, col, row) {
                    ("flag", 0, _) => matches!(row, 0 | 4),
                    ("stem", 4, 10) => false,
                    ("side", 1, 13) => true,
                    _ => pixel == b'#',
                };
                if lit {
                    let shear = ((10. - row as f32) / 5.).round() as i32;
                    set((433 + col as i32 + shear) as usize, 517 + row, gold);
                }
            }
        }
        let result = gpu.detect(Input::Replay(&rgba), None)?;
        assert_eq!(
            result.total_score,
            if defect == "none" { 1 } else { -1 },
            "{defect}"
        );
        assert_eq!(result.training_restart, 0);
    }
    Ok(())
}

#[test]
fn orange_hp_is_left_aligned_and_distinct_from_rush() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        pixels[4 * (y * 960 + x)..][..4].fill(255);
    }
    pixels[4 * (53 * 960 + 425)..][..4].copy_from_slice(&[205, 168, 52, 255]);
    for (width, color, hp) in [
        (146, [0, 132, 254, 255], 50),
        (146, [254, 121, 0, 255], 50),
        (124, [254, 121, 0, 255], 42),
        (12, [254, 121, 0, 255], 4),
        (41, [255, 0, 0, 255], 14),
        (37, [255, 0, 0, 255], 13),
        (0, [255, 0, 0, 255], 0),
        (279, [105, 168, 254, 255], -1),
    ] {
        for y in 106..=110 {
            let bar = &mut pixels[4 * (960 * y + 334)..][..292 * 4];
            bar.fill(0);
            bar.as_chunks_mut::<4>().0[..width].fill(color);
            bar[287 * 4..][..4].copy_from_slice(&[254, 121, 0, 255]);
        }
        let s = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!((s.hp, s.rush), (hp, if hp < 0 { 100 } else { -1 }));
    }
    Ok(())
}

#[test]
fn adjacent_rabbits_need_three_outlines_and_a_platform() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![60; SIZE.bytes()];
    let set = |p: &mut [u8], x: usize, y: usize, color: [u8; 4]| {
        p[4 * (y * 960 + x)..][..4].copy_from_slice(&color);
    };
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        set(&mut pixels, x, y, [255; 4]);
    }
    set(&mut pixels, 425, 53, [205, 168, 52, 255]);
    for y in 590..594 {
        for x in 466..584 {
            set(&mut pixels, x, y, [0; 4]);
        }
    }
    for cx in [487, 525, 563] {
        for x in cx - 4..cx + 4 {
            for y in 515..536 {
                set(&mut pixels, x, y, [200, 0, 0, 255]);
            }
        }
    }
    assert!(
        gpu.detect(Input::Replay(&pixels), None)?
            .find(OBSTACLE)
            .is_none()
    );
    for x in 209..751 {
        set(&mut pixels, x, 594, [150, 20, 20, 255]);
        set(&mut pixels, x, 597, [210, 160, 20, 255]);
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    let xs: Vec<_> = scene
        .objects()
        .iter()
        .filter(|m| m.kind == OBSTACLE)
        .map(|m| m.center().0)
        .collect();
    assert_eq!(xs, [487, 525, 563]);
    for x in 521..529 {
        for y in 515..536 {
            set(&mut pixels, x, y, [60; 4]);
        }
    }
    assert!(
        gpu.detect(Input::Replay(&pixels), None)?
            .find(OBSTACLE)
            .is_none()
    );
    Ok(())
}

#[test]
fn healing_marks_need_two_crosses_and_do_not_supply_a_face_or_feet() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        pixels[4 * (y * 960 + x)..][..4].fill(255);
    }
    pixels[4 * (53 * 960 + 425)..][..4].copy_from_slice(&[205, 168, 52, 255]);
    for y in 106..=110 {
        pixels[4 * (y * 960 + 334)..][..146 * 4]
            .as_chunks_mut::<4>()
            .0
            .fill([0, 132, 254, 255]);
    }
    // Use a neutral background so no incidental black pixels count as ink.
    for row in &mut pixels.as_chunks_mut::<{ 960 * 4 }>().0[320..490] {
        row[214 * 4..357 * 4].fill(90);
    }
    for (i, (x, y)) in [(263, 368), (309, 349), (286, 393)].into_iter().enumerate() {
        for d in -7..=7 {
            for (u, v) in [(x + d, y), (x, y + d)] {
                pixels[4 * (960 * v + u) as usize..][..4].copy_from_slice(&[185, 254, 191, 255]);
            }
        }
        let scene = gpu.detect(Input::Replay(&pixels), None)?;
        assert!(scene.find(PLAYER).is_none() && scene.find(FEET).is_none());
        assert_eq!(
            scene.find(HEALING).map(|h| h.center()),
            (i > 0).then_some((286, 371))
        );
    }
    // All crosses shift together on the rotating descent over a laser.
    for dx in [-2i32, 12, 25] {
        let mut shifted = pixels.clone();
        for row in &mut shifted.as_chunks_mut::<{ 960 * 4 }>().0[320..400] {
            row.copy_within(240 * 4..330 * 4, (240 + dx) as usize * 4);
        }
        let s = gpu.detect(Input::Replay(&shifted), None)?;
        assert_eq!(
            s.find(HEALING).map(|m| m.center()),
            (dx <= 15).then_some((286 + dx, 371))
        );
    }
    // A compact patch of tinted skin alone is still insufficient.
    for row in &mut pixels.as_chunks_mut::<{ 960 * 4 }>().0[409..420] {
        row[292 * 4..303 * 4]
            .as_chunks_mut::<4>()
            .0
            .fill([220, 240, 200, 255]);
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    assert_eq!(scene.hp, 50);
    assert!(scene.find(PLAYER).is_none() && scene.find(FEET).is_none());
    for row in &mut pixels.as_chunks_mut::<{ 960 * 4 }>().0[411..469] {
        row[269 * 4..284 * 4]
            .as_chunks_mut::<4>()
            .0
            .fill([50, 76, 54, 255]);
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    point(&scene, PLAYER, 297, 414, 0);
    point(&scene, FEET, 276, 468, 0);
    Ok(())
}

#[test]
fn laser_needs_a_saturated_core_even_during_chocolate_healing() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![0; SIZE.bytes()];
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        pixels[4 * (y * 960 + x)..][..4].fill(255);
    }
    pixels[4 * (53 * 960 + 425)..][..4].copy_from_slice(&[205, 168, 52, 255]);
    // The two patches occupy the same place under Ade and have the
    // same width. A few green sparkles alone cannot establish a beam.
    for core_width in [3, 10] {
        for y in 559..573 {
            for x in 268..300 {
                let color = if (279..279 + core_width).contains(&x) {
                    [52, 168, 21, 255]
                } else {
                    [181, 254, 191, 255]
                };
                pixels[4 * (960 * y + x)..][..4].copy_from_slice(&color);
            }
        }
        let scene = gpu.detect(Input::Replay(&pixels), None)?;
        let beam = scene.find(LASER).map(|m| (m.left, m.right));
        assert_eq!(beam, (core_width == 10).then_some((265, 303)));
    }
    Ok(())
}

#[test]
fn obstacle_and_chocolate_require_both_parts_of_each_sprite() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut pixels = vec![60; SIZE.bytes()];
    let mut paint = |x: usize, y: usize, color: [u8; 4]| {
        pixels[(960 * y + x) * 4..][..4].copy_from_slice(&color);
    };
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        paint(x, y, [255; 4]);
    }
    paint(425, 53, [205, 168, 52, 255]);
    for x in 209..751 {
        paint(x, 594, [148, 34, 30, 255]);
        paint(x, 597, [239, 184, 67, 255]);
    }
    for x in 390..430 {
        for y in 590..594 {
            paint(x, y, [0; 4]);
        }
    }
    for x in 530..571 {
        for y in 400..439 {
            if x == 530 || x == 570 || y == 400 || y == 438 {
                paint(x, y, [2, 228, 102, 255]);
            }
        }
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    assert!(scene.find(OBSTACLE).is_none() && scene.find(CHOCOLATE).is_none());
    for (x, y, w, h) in [(406, 560, 12, 16), (537, 422, 6, 6)] {
        for u in x..x + w {
            for v in y..y + h {
                pixels[4 * (960 * v + u)..][..4].copy_from_slice(&[228, 9, 4, 255]);
            }
        }
    }
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    point(&scene, OBSTACLE, 410, 574, 1);
    point(&scene, CHOCOLATE, 550, 419, 1);
    Ok(())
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

#[test]
fn health_needs_connected_fill_and_hook_rejects_upper_band_clutter() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut p = vec![0; SIZE.bytes()];
    for (x, y) in [(484, 53), (565, 53), (464, 45)] {
        p[4 * (y * 960 + x)..][..4].fill(255);
    }
    p[4 * (53 * 960 + 425)..][..4].copy_from_slice(&[205, 168, 52, 255]);
    let mut line = |y: usize, start: usize, end: usize, color: [u8; 4]| {
        p.as_chunks_mut::<4>().0[960 * y + start..960 * y + end].fill(color);
    };
    for y in 106..=110 {
        line(y, 370, 415, [255, 0, 0, 255]);
    }
    line(108, 334, 370, [255, 0, 0, 255]);
    for y in 196..222 {
        line(y, 478, 506, [60, 63, 107, 255]);
    }
    let empty = gpu.detect(Input::Replay(&p), None)?;
    assert!(empty.find(HOOK).is_none());
    assert_ne!(empty.hp, 14);
    for y in 106..=110 {
        p.as_chunks_mut::<4>().0[960 * y + 334..960 * y + 626].fill([150, 150, 150, 255]);
    }
    assert_eq!(gpu.detect(Input::Replay(&p), None)?.hp, -1);
    Ok(())
}
