//! One measured HOOK type covers the projectile's whole flight.
use super::{SIZE, point};
use anyhow::{Context, Result};
use rush::recording::Replay;
use rush::vision::{Detector, Input, kind::HOOK};
use std::path::Path;

fn plate() -> Vec<u8> {
    let mut image = vec![255; SIZE.bytes()];
    image[4 * (53 * 960 + 425) + 2] = 0;
    image[4 * (41 * 960 + 481) + 1] = 0;
    image
}

fn projectile(image: &mut [u8], x: i32, y: i32, rim: bool) {
    for dy in -18..=18 {
        for dx in -18..=18 {
            let radius = dx * dx + dy * dy;
            let color = if radius <= 13 * 13 {
                [60, 64, 104, 255]
            } else if rim && radius <= 18 * 18 {
                [0, 0, 0, 255]
            } else {
                continue;
            };
            let index = ((y + dy) * 960 + x + dx) as usize * 4;
            image[index..index + 4].copy_from_slice(&color);
        }
    }
}

#[test]
fn full_height_hook_search_uses_the_whole_component() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    for (x, y) in [
        (510, 224),
        (411, 288),
        (363, 343),
        (363, 350),
        (363, 376),
        (512, 445),
        (590, 574),
    ] {
        let mut image = plate();
        projectile(&mut image, x, y, true);
        let scene = gpu.detect(Input::Replay(&image), None)?;
        point(&scene, HOOK, x, y, 0);
        assert_eq!(scene.objects().iter().filter(|m| m.kind == HOOK).count(), 1);
    }
    // Distinct plausible candidates are exported independently for the
    // causal tracker. No device thread can overwrite another candidate.
    let mut image = plate();
    projectile(&mut image, 350, 351, true);
    projectile(&mut image, 390, 351, true);
    let scene = gpu.detect(Input::Replay(&image), None)?;
    let candidates = scene
        .objects()
        .iter()
        .filter(|m| m.kind == HOOK)
        .map(|m| m.center())
        .collect::<Vec<_>>();
    assert_eq!(candidates, [(350, 351), (390, 351)]);
    Ok(())
}

#[test]
fn reject_hook_colored_clutter_and_pickups() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    for case in [
        "unrimmed", "detached", "clutter", "ring", "shield", "silver", "menu",
    ] {
        let mut image = plate();
        projectile(&mut image, 350, 351, case != "unrimmed");
        match case {
            "detached" => image[4 * (348 * 960)..4 * (349 * 960)].fill(255),
            "clutter" => {
                for row in 340..=365 {
                    for col in 336..=364 {
                        let i = (row * 960 + col) * 4;
                        image[i..i + 4].copy_from_slice(&[60, 64, 104, 255]);
                    }
                }
            }
            "ring" => {
                for y in 341..=361 {
                    for x in 340..=360 {
                        if (x - 350_i32).pow(2) + (y - 351_i32).pow(2) < 11 * 11 {
                            let i = ((960 * y + x) * 4) as usize;
                            image[i..i + 4].fill(255);
                        }
                    }
                }
            }
            "shield" | "silver" => {
                let tint = if case == "shield" {
                    [73, 19, 110, 255]
                } else {
                    [94, 100, 118, 255]
                };
                for pixel in image.as_chunks_mut::<4>().0 {
                    if *pixel == [60, 64, 104, 255] {
                        *pixel = tint;
                    }
                }
            }
            "menu" => image[4 * (53 * 960 + 425) + 2] = 255,
            _ => {}
        }
        let scene = gpu.detect(Input::Replay(&image), None)?;
        assert!(scene.find(HOOK).is_none(), "{case}");
    }
    Ok(())
}

#[test]
#[ignore = "requires live-26 run 5 full recording and CUDA"]
fn rush_streak_can_occlude_the_upper_half_of_an_outbound_hook() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut archive = Replay::open(Path::new("recordings/live-26/run-05/frames.rush"))?;
    assert_eq!(archive.format.size, SIZE);
    for _ in 0..5729 {
        archive.next(None)?.context("short live-26 archive")?;
    }
    let mut pixels = vec![0; SIZE.bytes()];
    archive
        .next(Some(&mut pixels))?
        .context("missing Rush projectile")?;
    let scene = gpu.detect(Input::Replay(&pixels), None)?;
    assert!(scene.rush > 0);
    point(&scene, HOOK, 401, 258, 0);
    Ok(())
}

#[test]
#[ignore = "requires live-38 run 2 full recording and CUDA"]
fn transfer_and_grapple_begin_fully_below_the_lamp() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut archive = Replay::open(Path::new("recordings/live-38/run-02/frames.rush"))?;
    assert_eq!(archive.format.size, SIZE);
    let mut pixels = vec![0; SIZE.bytes()];
    for i in 0..=11841 {
        let y = match i {
            10825 => 389,
            11841 => 403,
            _ => {
                archive.next(None)?.context("short live-38 archive")?;
                continue;
            }
        };
        archive
            .next(Some(&mut pixels))?
            .context("missing projectile frame")?;
        let scene = gpu.detect(Input::Replay(&pixels), None)?;
        point(&scene, HOOK, 363, y, 0);
        assert_eq!(scene.objects().iter().filter(|m| m.kind == HOOK).count(), 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires live-38 run 6 full recording and CUDA"]
fn launch_and_repeat_keep_the_measured_center_before_settling() -> Result<()> {
    let mut gpu = Detector::new(SIZE, None)?;
    let mut archive = Replay::open(Path::new("recordings/live-38/run-06/frames.rush"))?;
    assert_eq!(archive.format.size, SIZE);
    for _ in 0..2977 {
        archive.next(None)?.context("short live-38 archive")?;
    }
    let mut pixels = vec![0; SIZE.bytes()];
    let mut first = Vec::new();
    for frame in 2977..=2981 {
        archive
            .next(Some(&mut pixels))?
            .context("missing launch frame")?;
        let scene = gpu.detect(Input::Replay(&pixels), None)?;
        assert_eq!(scene.overflow, 0);
        match frame {
            2978 | 2979 => point(&scene, HOOK, 363, 350, 0),
            2980 => point(&scene, HOOK, 401, 303, 0),
            2981 => point(&scene, HOOK, 402, 288, 0),
            _ => assert!(scene.find(HOOK).is_none()),
        }
        if frame == 2978 {
            first = pixels.clone();
        } else if frame == 2979 {
            assert!(first == pixels, "expected a repeated launch image");
        }
    }
    Ok(())
}
