use super::*;
use crate::{
    control::{Policy, learning::Online},
    model::{Mode, ModelSnapshot},
    vision::Mark,
};
use std::sync::Arc;

fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 2,
        bottom: y + 2,
        quality: 95,
    }
}

// Live-38 run 6. The first observation of the outgoing projectile
// repeats before the next distinct position.
fn launch() -> (Flight, Scene, [Frame; 3]) {
    let mut a = Frame {
        t: 1.,
        active: true,
        face: Some((293, 412)),
        feet: Some((270, 432)),
        healing_y: Some(447),
        anchor: Some(511),
        ..Default::default()
    };
    a.motion.speed = Some(688.);
    let b = Frame {
        t: 1.020264,
        face: None,
        feet: None,
        healing_y: Some(445),
        anchor: Some(499),
        ..a
    };
    let f = Frame { t: 1.032782, ..b };
    let mut flight = Flight {
        held: Some((Action::Grapple, a.t)),
        airborne: true,
        attempted: true,
        shot: Some((a.t, Some(3))),
        ..Default::default()
    };
    let mut learner = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Online);
    let e = &mut flight.evidence;
    e.learned = Some(learner.observe(f, e, false));
    e.policy = Policy::predictive(true);
    e.progress = Some(0);
    e.target = Some(3);
    e.recent_heal = true;
    let scene = Scene::fixture(&[
        mark(ANCHOR, 499, 287),
        mark(HEALING, 286, 423),
        Mark {
            left: 266,
            right: 733,
            ..mark(GAP, 500, 591)
        },
    ]);
    (flight, scene, [a, b, f])
}

#[test]
fn a_pending_grapple_can_survive_one_repeat_before_a_measured_hook() {
    for measured in [true, false] {
        let (mut flight, mut scene, mut frames) = launch();
        // Exercise both sources independently. With no projectile the
        // repeated marker alone is insufficient without the HP pickup.
        flight.evidence.recent_heal = !measured;
        if measured {
            let hook = mark(HOOK, 363, 350);
            let mut marks = scene.objects().to_vec();
            marks.push(hook);
            scene = Scene::fixture(&marks);
            flight.evidence.projectile = true;
            frames[1].hook = Some(hook.center());
            frames[2].hook = Some(hook.center());
        }
        let [launch, first, repeat] = frames;
        let prior = Frame {
            t: 0.985,
            anchor: Some(522),
            healing_y: Some(451),
            ..launch
        };
        let wait = Some(Pending::Hold("pending-grapple"));
        flight.evidence.progress = Some(1);
        assert_eq!(flight.pending_shot(&scene, &[prior, launch, first]), wait);
        flight.evidence.progress = Some(0);
        assert_eq!(flight.pending_shot(&scene, &frames), wait);
        assert!(flight.swing.is_none());
        assert_eq!(flight.shot, Some((launch.t, Some(3))));
        // Even within the latency deadline another copy cannot borrow
        // support from the first repeated image.
        assert!(
            flight
                .pending_shot(&scene, &[first, repeat, Frame { t: 1.047, ..repeat }])
                .is_none()
        );

        // The repeating launch never enters the settling sequence.
        // Require three distinct settled measurements.
        for (t, x, y, lamp, cross, latched) in [
            (1.05187, 401, 303, 488, 442, false),
            (1.06741, 402, 288, 465, 441, false),
            (1.08231, 391, 288, 455, 447, false),
            (1.09903, 379, 288, 443, 454, true),
        ] {
            frames.rotate_left(1);
            frames[2] = Frame {
                t,
                hook: Some((x, y)),
                anchor: Some(lamp),
                healing_y: Some(cross),
                ..repeat
            };
            let current = Scene::fixture(&[
                mark(ANCHOR, lamp, 287),
                mark(HOOK, x, y),
                mark(HEALING, 286, cross - 22),
            ]);
            flight.evidence.progress = Some(1);
            flight.evidence.projectile = y == 303;
            flight.evidence.latch = physics::attached(&frames);
            assert_eq!(flight.evidence.latch, latched);
            assert_eq!(
                flight.pending_shot(&current, &frames),
                if latched { Some(Pending::Caught) } else { wait }
            );
            assert!(flight.swing.is_none());
        }
    }
}

#[test]
fn pending_repeat_needs_a_recent_owned_launch_consistent_pose_and_unique_target() {
    for case in [
        "v5",
        "no evidence",
        "absent marker",
        "stale",
        "deadline",
        "not repeated",
        "new lamp",
        "switched",
        "unmatched",
        "no advance",
        "ambiguous",
        "unowned",
        "stale shot",
        "wrong action",
        "no takeoff",
        "no attempt",
        "foreign shot",
        "behind lamp",
        "unconfirmed motion",
        "second lamp",
        "other hook",
        "unknown hp",
        "rush",
        "focus",
        "terrain change",
        "moved marker",
        "implausible marker",
        "inconsistent launch",
        "no shot",
    ] {
        let (mut flight, mut scene, mut frames) = launch();
        match case {
            "v5" => flight.evidence.learned.as_mut().unwrap().schema = 5,
            "no evidence" => {
                flight.evidence.recent_heal = false;
            }
            "absent marker" => frames[2].healing_y = None,
            "stale" => frames[2].t = 1.041,
            "deadline" => {
                frames[1].t = 1.055;
                frames[2].t = 1.061;
            }
            "not repeated" => flight.evidence.progress = Some(1),
            "new lamp" => {
                scene = Scene::fixture(&[mark(ANCHOR, 500, 287), mark(HEALING, 286, 423)])
            }
            "switched" => flight.evidence.target = Some(4),
            "unmatched" => flight.evidence.target = None,
            "no advance" => frames[0].anchor = Some(499),
            "ambiguous" => flight.evidence.ambiguous = true,
            "unowned" => flight.held = None,
            "stale shot" => flight.shot = Some((0.9, Some(3))),
            "wrong action" => flight.held = Some((Action::Jump, 1.)),
            "no takeoff" => flight.airborne = false,
            "no attempt" => flight.attempted = false,
            "foreign shot" => flight.shot = Some((1., Some(4))),
            "behind lamp" | "unconfirmed motion" => {
                let x = if case == "behind lamp" { 527 } else { 363 };
                scene = Scene::fixture(&[
                    mark(ANCHOR, 499, 287),
                    mark(HEALING, 286, 423),
                    mark(HOOK, x, 350),
                ]);
                frames[1].hook = Some((x, 350));
                frames[2].hook = Some((x, 350));
                flight.evidence.projectile = case == "behind lamp";
            }
            "second lamp" => scene.add_prediction(mark(ANCHOR, 575, 287)),
            "other hook" => scene.add_prediction(mark(HOOK, 400, 303)),
            "unknown hp" => scene.hp = -1,
            "rush" => scene.rush = 5,
            "focus" => frames[2].active = false,
            "terrain change" => frames[2].support = Some((210, 600)),
            "moved marker" => frames[2].healing_y = Some(440),
            "implausible marker" => frames[0].healing_y = Some(399),
            "inconsistent launch" => frames[0].feet = Some((287, 560)),
            "no shot" => flight.shot = None,
            _ => unreachable!(),
        }
        assert_eq!(flight.pending_shot(&scene, &frames), None, "{case}");
    }
}

#[test]
fn a_moving_laser_blink_can_preserve_a_pending_shot() {
    let (mut flight, _, [launch, first, _]) = launch();
    flight.laser_jump = true;
    flight.evidence.progress = Some(1);
    let scene = Scene::fixture(&[
        mark(ANCHOR, 499, 287),
        Mark {
            left: 209,
            right: 740,
            ..mark(LASER, 420, 553)
        },
    ]);
    let samples = [
        Frame { t: 0.985, ..launch },
        launch,
        Frame {
            healing_y: None,
            laser_top: Some(553),
            ..first
        },
    ];
    assert_eq!(
        flight.pending_shot(&scene, &samples),
        Some(Pending::Hold("pending-grapple"))
    );
}
