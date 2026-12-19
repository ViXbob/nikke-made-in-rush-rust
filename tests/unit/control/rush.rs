use super::*;

#[test]
fn predictive_rush_reserves_time_for_takeoff_and_a_grapple() {
    let run = |predictive, gauge| {
        let mut controller = Controller::new(Policy::predictive(predictive));
        for i in 0..=12 {
            let x = 740 - i * 10;
            let mut marks = vec![
                mark(FLOOR, 209, 751, 591),
                mark(PLAYER, 291, 301, 541),
                person(FEET, 586),
                mark(ANCHOR, x - 5, x + 5, 288),
            ];
            for y in [341, 380, 419, 457] {
                for u in [x - 175, x - 137, x - 98] {
                    marks.push(mark(GOLD, u - 5, u + 5, y));
                }
            }
            let mut scene = Scene::fixture(&marks);
            scene.rush = gauge;
            let d = tick(&mut controller, i, &scene);
            if i == 12 {
                return (d.action, d.reason);
            }
            assert_eq!(d.action, Action::Wait);
        }
        unreachable!()
    };
    assert_eq!(run(true, 1), (Action::Wait, "rush-approach"));
    assert_eq!(run(true, 8), (Action::Wait, "rush-approach"));
    assert_eq!(run(true, 9), (Action::Jump, "rush-lane"));
    assert_eq!(run(false, 1), (Action::Jump, "rush-lane"));
}

#[test]
fn rush_exit_suppresses_a_first_grapple_only_on_recent_clear_floor() {
    let attempt = |exit, hazard| {
        let mut marks = vec![
            mark(FLOOR, 209, 751, 591),
            mark(ANCHOR, 495, 505, 288),
            person(PLAYER, 415),
            person(FEET, 445),
        ];
        if let Some(kind) = hazard {
            marks.push(mark(kind, 380, 600, 555));
        }
        let mut scene = Scene::fixture(&marks);
        scene.rush = 0;
        let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
        d.frame.motion.speed = Some(1030.);
        d.frame.t = 0.3;
        d.evidence.rush_exit = exit;
        let mut flight = Flight {
            airborne: true,
            launch: Some(0.),
            ..Default::default()
        };
        flight.update(&scene, &[d.frame; 3], d, 415).action
    };
    assert_eq!(attempt(true, None), Action::Wait);
    assert_eq!(attempt(false, None), Action::Grapple);
    for hazard in [GAP, LASER, OBSTACLE] {
        assert_eq!(attempt(true, Some(hazard)), Action::Grapple);
    }
}

#[test]
fn a_lingering_rush_lamp_is_skipped_only_over_clear_floor() {
    let transfer = |gauge, terrain| {
        let mut controller = Controller::default();
        // No landing estimate for a latch outside the fitted range.
        controller.flight.latch(Frame::default(), true);
        for i in 0..=10 {
            let x = 676 - i * 16;
            let y = if i == 10 { 318 } else { 270 };
            let mut s = Scene::fixture(&[
                person(PLAYER, y),
                person(FEET, y + 36),
                mark(ANCHOR, x - 5, x + 5, 288),
                terrain,
            ]);
            s.rush = if i == 10 { gauge } else { 1 };
            let d = tick(&mut controller, i, &s);
            if i == 10 {
                return d.action;
            }
            assert_eq!(d.action, Action::Wait);
        }
        unreachable!()
    };
    let floor = mark(FLOOR, 209, 751, 591);
    assert_eq!(transfer(0, floor), Action::Wait);
    assert_eq!(transfer(1, floor), Action::Transfer);
    assert_eq!(transfer(0, mark(GAP, 209, 751, 591)), Action::Transfer);
}

#[test]
fn rush_launch_needs_three_running_poses_a_moving_pattern_and_a_clear_floor() {
    let mut marks = vec![mark(FLOOR, 209, 751, 591), mark(PLAYER, 291, 301, 541)];
    for y in [341, 380, 419, 457] {
        for x in [625, 663, 702] {
            marks.push(mark(GOLD, x - 5, x + 5, y));
        }
    }
    let mut scene = Scene::fixture(&marks);
    let mut sample = Frame::new(&scene, 1., true, &mut Scroll::default());
    sample.motion.speed = Some(850.);
    sample.motion.step = Some(14);
    let mut poses = [sample; 3];
    assert!(!route::rush_takeoff(&scene, &poses, None));
    scene.rush = 100;
    assert!(route::rush_takeoff(&scene, &poses, None));
    assert!(!route::rush_takeoff(&scene, &poses, Some(510)));
    poses[0].face = None;
    assert!(!route::rush_takeoff(&scene, &poses, None));
    poses[0] = sample;
    poses[2].feet = Some((280, 505));
    assert!(!route::rush_takeoff(&scene, &poses, None));
    poses[2] = sample;
    for f in &mut poses {
        f.motion.step = Some(0);
    }
    assert!(!route::rush_takeoff(&scene, &poses, None));
    marks.push(mark(LASER, 500, 710, 525));
    let mut hazard = Scene::fixture(&marks);
    hazard.rush = 99;
    assert!(!route::rush_takeoff(&hazard, &[sample; 3], Some(720)));
}
