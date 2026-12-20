//! Direct checks for the transition from a swing to a released flight.
use crate::control::*;
use crate::physics::Frame;
use crate::vision::Mark;
use visibility::{change, online};

fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 4,
        bottom: y + 4,
        quality: 98,
    }
}

/// A supported prior latch with fresh body evidence, an observed pickup
/// and no active input. Keep all decision clocks in seconds here.
fn setup() -> (Controller, Scene, Decision) {
    let scene = Scene::fixture(&[
        Mark {
            left: 209,
            right: 751,
            ..mark(FLOOR, 480, 591)
        },
        Mark {
            left: 209,
            right: 751,
            ..mark(LASER, 480, 565)
        },
        mark(HEALING, 286, 267),
    ]);
    let mut c = online();
    let mut d = c.step(&scene, 1_550_000, 1_550_000, true);
    let contact = Frame {
        t: 1.,
        active: true,
        hook: Some((390, 289)),
        ..Default::default()
    };
    let mut contact = contact;
    contact.motion.speed = Some(724.);
    c.flight.airborne = true;
    c.flight.held = Some((Action::Grapple, 0.9));
    c.flight.latch(contact, false);
    c.flight.swing.as_mut().unwrap().hook_at_edge = true;
    c.flight.released = Some(1.54);
    c.flight.held = None;
    c.flight.last_body = Some(Frame {
        t: 1.53,
        face: Some((290, 249)),
        feet: Some((270, 267)),
        hook: None,
        ..contact
    });
    d.evidence.recent_heal = true;
    d.evidence.progress = Some(1);
    d.evidence.learned.as_mut().unwrap().speed = 724.;
    d.frame.t = 1.55;
    d.frame.motion.speed = Some(724.);
    d.frame.healing_y = Some(289);
    (c, scene, d)
}

#[test]
fn bounded_marker_acquisition_and_contradictions() {
    for case in [
        "coherent",
        "no pickup",
        "late",
        "stale feet",
        "unknown hp",
        "wipe",
        "wrong height",
        "foreign",
        "predicted",
        "unowned",
        "expired",
    ] {
        let (mut c, mut scene, mut d) = setup();
        match case {
            "no pickup" => d.evidence.recent_heal = false,
            "late" => d.frame.t += 0.25,
            "stale feet" => c.flight.last_body.as_mut().unwrap().t -= 0.2,
            "unknown hp" => scene.hp = -1,
            "wipe" => scene.rush = 0,
            "wrong height" => {
                scene = change(&scene, |m| {
                    if m.kind == HEALING {
                        m.top += 200;
                        m.bottom += 200;
                    }
                    true
                });
                d.frame.healing_y = Some(489);
            }
            "foreign" => scene.add_prediction(mark(HEALING, 290, 300)),
            "predicted" => {
                scene = change(&scene, |m| {
                    if m.kind == HEALING {
                        m.quality = 0;
                    }
                    true
                })
            }
            "unowned" => c.flight.swing.as_mut().unwrap().owned = false,
            "expired" => d.frame.t = 2.1,
            _ => {}
        }
        c.flight.observe_visibility(&scene, &d);
        let result = c
            .flight
            .coast_hidden(&scene, &[d.frame; 3], d, Default::default());
        if case == "coherent" {
            let wait = result.unwrap();
            assert_eq!(wait.action, Action::Wait);
            assert_eq!(wait.recovery.reason, "released-grace");
        } else {
            assert!(!c.flight.tracking_marker() || result.is_none(), "{case}");
            assert!(result.is_none_or(|v| v.action == Action::Wait));
        }
        assert!(c.flight.held.is_none());
    }
}

#[test]
fn repeats_do_not_reseed_the_marker_or_the_cooldown() {
    let (mut c, scene, mut d) = setup();
    c.flight.observe_visibility(&scene, &d);
    d.evidence.recent_heal = false;
    for u in [0.010, 0.015] {
        d.frame.t = 1.55 + u;
        c.flight.observe_visibility(&scene, &d);
        let result = c
            .flight
            .coast_hidden(&scene, &[d.frame; 3], d, Default::default())
            .unwrap();
        assert_eq!(result.recovery.reason, "released-grace");
        assert!((result.recovery.support_age.unwrap() - u).abs() < 1e-8);
        assert_eq!(result.action, Action::Wait);
        assert_eq!(c.flight.released, Some(1.54));
    }
    d.frame.t = 1.65;
    c.flight.observe_visibility(&scene, &d);
    assert!(
        c.flight
            .coast_hidden(&scene, &[d.frame; 3], d, Default::default())
            .is_none()
    );
}

#[test]
fn an_unsupported_shot_releases_once_without_replenishing_the_attempt() {
    let (mut c, scene, mut d) = setup();
    c.flight.press(d, Action::Transfer, "transfer");
    d.frame.t += 0.02;
    let release = c.flight.lose_sight(d);
    assert_eq!(release.action, Action::Release);
    assert!(c.flight.attempted && c.flight.held.is_none() && c.flight.pending.is_none());
    let at = c.flight.released.unwrap();
    d.frame.t += 0.1;
    let wait = c.flight.lose_sight(d);
    assert_eq!(wait.action, Action::Wait);
    assert!(c.flight.attempted);
    assert!(!c.flight.ready(at + 0.059));
    assert!(c.flight.ready(at + 0.061));
    let stop = c.step(&scene, 1_690_000, 1_690_000, false);
    assert!(matches!(stop.reason, "stale" | "focus"));
    assert!(c.flight.shot.is_none() && c.flight.released.is_none());
}
