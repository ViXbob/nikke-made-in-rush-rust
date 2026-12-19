//! Shared controller fixtures, detection loss and input safety.
use super::route::{project, takeoff, transfer_ready};
use super::*;
use crate::vision::Mark;

#[path = "grapples.rs"]
mod grapples;
#[path = "healing.rs"]
mod healing;
#[path = "phase55/continuity.rs"]
mod phase55_continuity;
#[path = "phase55/gap.rs"]
mod phase55_gap;
#[path = "phase55/recovery.rs"]
mod phase55_recovery;
#[path = "phase55/timing.rs"]
mod phase55_timing;
#[path = "phase56.rs"]
mod phase56;
#[path = "routes.rs"]
mod routes;
#[path = "rush.rs"]
mod rush;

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
fn a_blink_needs_a_measured_rise_and_an_approaching_lamp_over_the_gap() {
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let samples = [(0., 456, 436), (0.006, 447, 421), (0.036, 438, 407)].map(|(t, y, x)| {
        let mut f = Frame {
            t,
            face: Some((295, y)),
            anchor: Some(x),
            ..Frame::default()
        };
        f.motion.speed = Some(838.);
        f
    });
    assert_eq!(route::blink_ascent(&gap, &samples), Some(438));
    assert_eq!(route::blink_ascent(&approach(500), &samples), None);
    for change in [
        "hidden",
        "falling",
        "late",
        "stationary",
        "healing",
        "speed",
    ] {
        let mut frames = samples;
        match change {
            "hidden" => frames[2].face = None,
            "falling" => frames[2].face = Some((295, 453)),
            "late" => frames[2].t = 0.081,
            "stationary" => frames.iter_mut().for_each(|p| p.anchor = Some(407)),
            "healing" => frames[2].healing_y = Some(450),
            _ => frames[2].motion.speed = None,
        }
        assert_eq!(route::blink_ascent(&gap, &frames), None, "{change}");
    }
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
