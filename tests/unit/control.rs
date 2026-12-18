use super::*;
use crate::vision::Mark;

fn mark(kind: i32, left: i32, right: i32, y: i32) -> Mark {
    Mark {
        kind,
        left,
        right,
        top: y - 2,
        bottom: y + 2,
        quality: 95,
    }
}

fn person(kind: i32, y: i32) -> Mark {
    mark(kind, 280, 294, y)
}

fn approach(x: i32) -> Scene {
    Scene::fixture(&[
        person(PLAYER, 540),
        person(FEET, 590),
        mark(FLOOR, 209, x, 591),
        mark(GAP, x, 751, 591),
    ])
}

fn tick(c: &mut Controller, i: i32, s: &Scene) -> Decision {
    let t = i as u64 * 16_667;
    c.step(s, t, t, true)
}

fn jumping() -> Controller {
    let mut c = Controller::default();
    for i in 0..=20 {
        let d = tick(&mut c, i, &approach(610 - 10 * i));
        if i < 20 {
            assert_eq!(d.action, Action::Wait);
        } else {
            assert_eq!(d.action, Action::Jump);
        }
    }
    c
}

#[test]
fn every_collectible_can_fill_the_crest_or_a_shoulder() {
    let evaluate = |slots: [i32; 5], extra: Option<Mark>| {
        let mut marks = vec![mark(FLOOR, 209, 751, 591)];
        for (i, k) in slots.into_iter().enumerate() {
            let dx = (i as i32 - 2) * 38;
            marks.push(mark(k, 490 + dx, 522 + dx, 419 + dx.abs()));
        }
        marks.extend(extra);
        let s = Scene::fixture(&marks);
        takeoff(&s, 679., Some(project(&s, 679., 0.503, 0.05)), None, false)
    };
    for k in [GOLD, SILVER, FRAGMENT, MAGNET, SHIELD, CHOCOLATE] {
        for i in 1..=3 {
            let mut slots = [GOLD; 5];
            slots[i] = k;
            assert_eq!(
                evaluate(slots, None),
                Some("gold-arc"),
                "kind {k}, slot {i}"
            );
        }
    }
    assert_eq!(
        evaluate([GOLD, MAGNET, SHIELD, CHOCOLATE, FRAGMENT], None),
        Some("gold-arc")
    );
    assert_eq!(evaluate([GOLD, BUBBLE, GOLD, GOLD, GOLD], None), None);
    assert_eq!(evaluate([GOLD, MAGNET, GOLD, GOLD, HOOK], None), None);
    assert_eq!(
        evaluate([SILVER; 5], Some(mark(SILVER, 452, 484, 419))),
        None
    );
    assert_eq!(
        evaluate([GOLD; 5], Some(mark(OBSTACLE, 620, 660, 553))),
        None
    );
}

#[test]
fn jumps_a_standalone_obstacle_only_with_a_clear_landing() {
    let s = Scene::fixture(&[mark(FLOOR, 209, 751, 591), mark(OBSTACLE, 405, 450, 574)]);
    let landing = project(&s, 510., 0.503, 0.05);
    assert_eq!(
        takeoff(&s, 510., Some(landing), None, false),
        Some("obstacle")
    );
    assert_eq!(takeoff(&s, 510., None, None, false), None);
    let blocked = project(&s, 510., 0.37, 0.05);
    assert!(!blocked.clear);
    assert_eq!(takeoff(&s, 510., Some(blocked), None, false), None);
    let mut controller = Controller::default();
    for i in 0..=20 {
        let x = 640 - 10 * i;
        let scene = Scene::fixture(&[
            person(PLAYER, 540),
            person(FEET, 590),
            mark(FLOOR, 209, 751, 591),
            mark(OBSTACLE, x - 22, x + 23, 553),
        ]);
        let d = tick(&mut controller, i, &scene);
        if d.action.press() {
            assert_eq!((d.action, d.reason), (Action::Jump, "obstacle"));
            return;
        }
    }
    panic!("no jump from standalone obstacle motion");
}

#[test]
fn damage_occlusion_preserves_world_motion_but_requires_three_fresh_poses() {
    let mut c = Controller::default();
    for i in 0..=32 {
        let x = 730 - 10 * i;
        let visible = !(12..30).contains(&i);
        let s = if visible {
            approach(x)
        } else {
            Scene::fixture(&[mark(FLOOR, 209, x, 591), mark(GAP, x, 751, 591)])
        };
        let d = tick(&mut c, i, &s);
        if !visible {
            assert_eq!(d.reason, "lost-player");
        }
        if i >= 12 {
            assert_eq!(d.frame.motion.speed.unwrap().round(), 600.);
        }
        assert_eq!(d.action, if i == 32 { Action::Jump } else { Action::Wait });
    }
}

#[test]
fn requires_a_whole_landing_window_on_one_supported_span() {
    let gap = Scene::fixture(&[
        mark(FLOOR, 209, 375, 591),
        mark(GAP, 375, 575, 591),
        mark(FLOOR, 575, 751, 591),
    ]);
    let short = project(&gap, 600., 0.5, 0.05);
    assert_eq!(short.x, 587);
    assert!(!short.clear);
    assert_eq!(takeoff(&gap, 600., Some(short), None, false), None);
    let clear = project(&gap, 660., 0.5, 0.05);
    assert!(clear.clear);
    assert_eq!(takeoff(&gap, 660., Some(clear), None, false), Some("gap"));
    assert!(!project(&gap, 900., 0.5, 0.05).clear);
    let laser = Scene::fixture(&[mark(FLOOR, 209, 751, 591), mark(LASER, 420, 535, 553)]);
    assert!(!project(&laser, 600., 0.5, 0.05).clear);
    assert_eq!(
        takeoff(&laser, 600., None, Some(620), false),
        Some("laser-route")
    );
}

#[test]
fn waits_for_the_short_far_edge_at_high_speed() {
    // The far side of a short gap was still clipped in run 2, frame 7593.
    let scene = Scene::fixture(&[mark(FLOOR, 209, 472, 591), mark(GAP, 473, 747, 591)]);
    assert_eq!(
        takeoff(
            &scene,
            861.,
            Some(project(&scene, 861., 0.503, 0.05)),
            None,
            false
        ),
        None
    );
}

#[test]
fn a_tap_releases_before_the_rope_and_a_missed_hook_times_out() {
    let mut c = jumping();
    let mut changes = Vec::new();
    for i in 21..=55 {
        let x = 620 - 10 * (i - 21);
        let scene = Scene::fixture(&[
            person(PLAYER, 425),
            person(FEET, 460),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        if d.action.press() || d.action == Action::Release {
            changes.push((d.action, d.reason));
        }
    }
    assert_eq!(
        changes,
        [
            (Action::Release, "tap-complete"),
            (Action::Grapple, "chandelier"),
            (Action::Release, "hook-timeout")
        ]
    );
}

#[test]
fn an_arc_over_a_long_gap_leaves_time_to_bring_the_lamp_closer() {
    // Run 2, frames 5758 and 5765. Hold the pose on the floor to test
    // the later jump even though the recorded player already jumped.
    let ledge = |lip| {
        Scene::fixture(&[
            mark(FLOOR, 209, lip, 591),
            mark(GAP, lip, 750, 591),
            mark(GOLD, lip + 55, lip + 63, 457),
            mark(GOLD, lip + 94, lip + 102, 419),
            mark(GOLD, lip + 132, lip + 140, 457),
        ])
    };
    assert_eq!(takeoff(&ledge(444), 756., None, None, false), None);
    assert_eq!(
        takeoff(&ledge(357), 744., None, None, false),
        Some("gap-route")
    );
    assert_eq!(
        takeoff(&ledge(444), 756., None, Some(680), false),
        Some("gap-route")
    );
}

#[test]
fn waits_for_a_lower_shot_at_the_edge_of_grapple_range() {
    let mut c = jumping();
    for i in 21..=39 {
        let face = match i {
            38 => 422,
            39 => 428,
            _ => 417,
        };
        let x = 609 + (37 - i) * 11;
        let scene = Scene::fixture(&[
            person(PLAYER, face),
            person(FEET, face + 32),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        assert_eq!(d.action == Action::Grapple, i == 39, "tick {i}");
    }
}

#[test]
fn distant_first_shot_waits_one_more_tick_on_descent() {
    let mut c = jumping();
    for i in 21..=43 {
        let face = match i {
            42 => 452,
            43 => 461,
            _ => 425,
        };
        let mut marks = vec![
            person(PLAYER, face),
            person(FEET, face + 32),
            mark(GAP, 209, 751, 591),
        ];
        if i >= 37 {
            let x = 684 + (42 - i) * 10;
            marks.push(mark(ANCHOR, x - 4, x + 4, 288));
        } else {
            let x = 580 - (i - 21) * 10;
            marks.push(mark(GOLD, x - 4, x + 4, 420));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if i == 43 {
            assert_eq!(d.action, Action::Grapple);
        } else {
            assert!(!d.action.press(), "early shot at tick {i}");
        }
    }
}

#[test]
fn transfer_waits_for_the_distant_lamp_and_rejects_late_shots() {
    // Run 1, frames 3392 and 3394. The old rule fired two ticks earlier.
    assert!(!transfer_ready(606, 317, 744.));
    assert!(transfer_ready(581, 358, 743.));
    // Run 2, frame 6692. A close lamp in Rush needs a higher shot.
    assert!(transfer_ready(409, 296, 986.));
    // Run 1, frame 2318. The hook crossed the row behind the lamp.
    assert!(!transfer_ready(451, 371, 971.));
    assert!(!transfer_ready(399, 300, 971.));
    assert!(!transfer_ready(625, 390, 745.));
}

#[test]
fn only_a_continuously_visible_latch_can_sustain_a_hold_during_occlusion() {
    for stop in ["lost-hook", "focus", "timeout", "no-hold"] {
        let mut c = Controller::default();
        c.flight.held = (stop != "no-hold").then_some((Action::Transfer, 0.0));
        for i in 1..=27 {
            let x = 435 - i * 7;
            let mut marks = vec![mark(GAP, 209, 751, 591)];
            if i <= 4 || stop != "lost-hook" {
                marks.push(mark(HOOK, x - 4, x + 4, 288));
            }
            if i <= 3 {
                marks.extend([person(PLAYER, 490), person(FEET, 540)]);
            }
            let t = i as u64 * 16_667;
            let d = c.step(&Scene::fixture(&marks), t, t, i <= 4 || stop != "focus");
            if i <= 3 {
                continue;
            }
            if stop == "no-hold" {
                assert_eq!(d.action, Action::Wait);
                break;
            }
            if i == 4 || (stop == "timeout" && i < 24) {
                assert_eq!((d.action, d.reason), (Action::Hold, "tracking-hook"));
            } else {
                assert_eq!(d.action, Action::Release);
                assert_eq!(d.state, State::Suspended);
                break;
            }
        }
    }
}

#[test]
fn recovers_a_low_swing_after_occlusion_without_pressing_again() {
    // Run 2, frames 5805–5807. The feet are at floor height over a gap.
    let mut c = Controller::default();
    for (i, x) in [347, 335, 322].into_iter().enumerate() {
        let s = Scene::fixture(&[
            person(PLAYER, 577 - 6 * i as i32),
            person(FEET, 594),
            mark(GAP, 210, 750, 591),
            mark(HOOK, x - 5, x + 5, 288),
        ]);
        let d = tick(&mut c, i as i32, &s);
        assert_eq!(d.action, Action::Wait);
        assert_eq!(c.flight.swing.is_some(), i == 2);
    }
    assert!(c.flight.held.is_none());
}

#[test]
fn low_latch_needs_three_observations_before_a_swing_and_transfer() {
    let mut c = jumping();
    let mut actions = Vec::new();
    for i in 21..=94 {
        let x = 620 - 10 * (i - 21);
        let (head, feet) = match i {
            35..=38 => (525, 580), // near floor height but the floor is missing
            39..=76 => (270, 310),
            77.. => (340, 375),
            _ => (425, 460),
        };
        let mut marks = vec![
            person(PLAYER, head),
            person(FEET, feet),
            mark(GAP, 209, 751, 591),
        ];
        if i < 35 {
            marks.push(mark(ANCHOR, x - 4, x + 4, 288));
        }
        if (35..=38).contains(&i) {
            marks.push(mark(HOOK, 435 - (i - 35) * 10, 445 - (i - 35) * 10, 288));
        }
        if i >= 70 {
            marks.push(mark(ANCHOR, 665 - (i - 70) * 10, 675 - (i - 70) * 10, 288));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if i == 36 {
            assert_eq!(d.reason, "await-hook");
        }
        if i == 37 {
            assert_eq!(d.reason, "attached");
        }
        if d.action.press() || d.action == Action::Release {
            actions.push((d.action, d.reason));
        }
    }
    assert_eq!(
        actions,
        [
            (Action::Release, "tap-complete"),
            (Action::Grapple, "chandelier"),
            (Action::Release, "swing-release"),
            (Action::Transfer, "next-chandelier"),
            // No second latch in this sequence. The transfer must time out.
            (Action::Release, "hook-timeout"),
        ]
    );
}

#[test]
fn stale_missing_or_unfocused_frames_cancel_a_hold() {
    let t = 21 * 16_667;
    for reason in [
        "focus",
        "lost-player",
        "unknown-screen",
        "stale",
        "result",
        "lost-terrain",
        "overflow",
    ] {
        let mut c = jumping();
        let mut s = approach(400);
        let mut observed = t;
        match reason {
            "lost-player" => s = Scene::fixture(&[mark(FLOOR, 209, 751, 591)]),
            "lost-terrain" => s = Scene::fixture(&[person(PLAYER, 540), person(FEET, 590)]),
            "unknown-screen" => s.fragments = -1,
            "stale" => observed += STALE_US + 1,
            "result" => s.total_score = 123,
            "overflow" => s.overflow = 1,
            _ => (),
        }
        let d = c.step(&s, t, observed, reason != "focus");
        assert_eq!(d.action, Action::Release, "{reason}");
        assert_eq!(
            d.state,
            if reason == "result" {
                State::GameOver
            } else {
                State::Suspended
            }
        );
        assert_eq!(c.step(&s, t, observed, false).action, Action::Wait);
    }
}

#[test]
fn a_repeated_pose_cannot_keep_a_key_down_and_zero_hp_is_not_a_result() {
    let mut c = jumping();
    let mut scene = approach(410);
    scene.hp = 0;
    scene.rush = 0;
    let d = tick(&mut c, 21, &scene);
    assert!(!d.rush);
    assert_eq!(d.action, Action::Hold);
    tick(&mut c, 22, &scene);
    tick(&mut c, 23, &scene);
    let stopped = tick(&mut c, 24, &scene);
    assert_eq!(stopped.reason, "stationary");
    assert_eq!(stopped.action, Action::Release);
}

#[test]
fn a_fast_anchor_can_leave_the_window_in_one_callback() {
    let mut c = jumping();
    // Keep the closing chandelier visible during the tap and release.
    for i in 21..=31 {
        let x = 405 + (31 - i) * 14;
        let scene = Scene::fixture(&[
            person(PLAYER, 425),
            person(FEET, 456),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ]);
        let d = tick(&mut c, i, &scene);
        if i == 31 {
            assert_eq!(d.action, Action::Grapple);
        }
    }
}

#[test]
fn two_hook_samples_extend_the_timeout_only_until_confirmation() {
    let mut c = jumping();
    let mut pressed = None;
    for i in 21..=50 {
        let x = 620 - 10 * (i - 21);
        let mut marks = vec![
            person(PLAYER, 425),
            person(FEET, 460),
            mark(GAP, 209, 751, 591),
            mark(ANCHOR, x - 4, x + 4, 288),
        ];
        let count = i - pressed.unwrap_or(i);
        if count >= 12 {
            marks.push(mark(HOOK, 550 - count * 10, 560 - count * 10, 288));
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        if d.action == Action::Grapple {
            pressed = Some(i);
        }
        if count == 13 {
            assert_eq!(d.reason, "await-hook");
        }
        if count == 14 {
            assert_eq!(d.reason, "attached");
            return;
        }
    }
    panic!("expected a confirmed grapple");
}
