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
