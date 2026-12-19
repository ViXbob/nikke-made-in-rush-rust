use super::*;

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
fn repeated_images_do_not_retime_the_descent_or_bridge_a_pose_loss() {
    let mut flight = Flight::default();
    flight.latch(Frame::default(), false);
    let swing = flight.swing.as_mut().unwrap();
    let gap = Scene::fixture(&[mark(GAP, 209, 751, 591)]);
    let pose = |t, y, x| Frame {
        t,
        face: Some((287, y)),
        feet: Some((287, y + 35)),
        anchor: Some(x),
        ..Frame::default()
    };
    // Run 4, frames 10576–10580. The clock still advances on duplicates.
    for (t, y, x, fresh) in [
        (0., 311, 735, true),
        (0.010800, 311, 735, false),
        (0.033387, 352, 702, true),
        (0.046309, 352, 702, false),
        (0.066623, 386, 669, true),
    ] {
        assert_eq!(swing.observe(pose(t, y, x), false), fresh);
    }
    assert_eq!(swing.descent.map(|p| p.t), [0., 0.033387, 0.066623]);
    assert!(planner::closing_transfer(&gap, &swing.descent, 669, 942.));
    let mut stale = swing.descent;
    stale[2].t = 0.081;
    assert!(!planner::closing_transfer(&gap, &stale, 669, 942.));
    assert!(!swing.observe(Frame::default(), false));
    assert!(swing.observe(pose(0.078, 400, 653), false));
    assert!(!planner::closing_transfer(&gap, &swing.descent, 653, 927.));
}

#[test]
fn incomplete_transfer_needs_a_moving_hook_at_the_lamp() {
    let prepare = |action: Option<Action>| {
        let mut c = Controller::default();
        c.flight.airborne = true;
        c.flight.held = action.map(|a| (a, 0.0));
        let visible = Scene::fixture(&[
            mark(GAP, 209, 751, 591),
            person(PLAYER, 450),
            person(FEET, 478),
        ]);
        tick(&mut c, 6, &visible);
        c
    };
    let hidden = |x: i32, y, lamp: i32| {
        let mut marks = vec![mark(GAP, 209, 751, 591)];
        if x > 0 {
            marks.push(mark(HOOK, x - 4, x + 4, y));
        }
        if lamp > 0 {
            marks.push(mark(ANCHOR, lamp - 4, lamp + 4, 288));
        }
        Scene::fixture(&marks)
    };
    let first = hidden(479, 288, 519);
    let mut idle = prepare(None);
    assert_eq!(tick(&mut idle, 7, &first).action, Action::Wait);
    let mut grapple = prepare(Some(Action::Grapple));
    assert_eq!(tick(&mut grapple, 7, &first).action, Action::Release);
    for bad in [
        hidden(0, 288, 507),
        hidden(467, 288, 0),
        hidden(467, 281, 507),
        hidden(467, 288, 620),
        hidden(467, 288, 519),
        hidden(491, 288, 531),
    ] {
        let mut c = prepare(Some(Action::Transfer));
        assert_eq!(tick(&mut c, 7, &first).reason, "settling-hook");
        assert_eq!(tick(&mut c, 8, &bad).action, Action::Release);
        assert_eq!(tick(&mut c, 9, &first).action, Action::Wait);
    }
    let mut stalled = prepare(Some(Action::Transfer));
    for i in 7..=9 {
        let d = tick(&mut stalled, i, &first);
        assert_eq!(d.action, if i < 9 { Action::Hold } else { Action::Release });
    }
    let mut timeout = prepare(Some(Action::Transfer));
    assert_eq!(
        timeout.step(&first, 186_000, 186_000, true).action,
        Action::Release
    );
    let mut late = prepare(Some(Action::Transfer));
    assert_eq!(tick(&mut late, 11, &approach(400)).action, Action::Hold);
    assert_eq!(tick(&mut late, 13, &first).action, Action::Release);
    let mut lost_focus = prepare(Some(Action::Transfer));
    assert_eq!(tick(&mut lost_focus, 7, &first).action, Action::Hold);
    assert_eq!(
        lost_focus.step(&first, 133_336, 133_336, false).action,
        Action::Release
    );
}

#[test]
fn first_grapple_needs_two_settled_samples_before_holding_without_a_pose() {
    let sample = |lamp, hook, y, visible| {
        let mut marks = vec![
            mark(GAP, 209, 750, 591),
            mark(ANCHOR, lamp - 4, lamp + 4, 287),
            mark(HOOK, hook - 4, hook + 4, y),
        ];
        if visible {
            marks.extend([person(PLAYER, 555), person(FEET, 594)]);
        }
        Scene::fixture(&marks)
    };
    let prepare = || {
        let mut c = Controller::default();
        c.flight.airborne = true;
        c.flight.held = Some((Action::Grapple, 0.));
        tick(&mut c, 6, &sample(607, 548, 288, true));
        c
    };
    for bad in [
        sample(607, 548, 288, false),
        sample(607, 519, 288, false),
        sample(579, 519, 281, false),
        sample(579, 540, 288, false),
    ] {
        let mut c = prepare();
        assert_eq!(tick(&mut c, 7, &bad).action, Action::Release);
        assert_eq!(tick(&mut c, 8, &bad).action, Action::Wait);
    }
    let mut c = prepare();
    let hidden = sample(579, 519, 289, false);
    assert_eq!(tick(&mut c, 7, &hidden).reason, "settling-hook");
    assert!(c.flight.swing.is_none());
    assert_eq!(tick(&mut c, 8, &hidden).reason, "tracking-hook");
    assert!(c.flight.swing.is_some());
    let gone = Scene::fixture(&[mark(GAP, 209, 750, 591)]);
    assert_eq!(tick(&mut c, 9, &gone).action, Action::Release);
}

#[test]
fn transfer_can_confirm_while_hidden_then_follow_normal_release_timing() {
    let mut c = Controller::default();
    c.flight.airborne = true;
    c.flight.held = Some((Action::Transfer, 0.0));
    for i in 6..=39 {
        let mut marks = vec![mark(GAP, 209, 751, 591)];
        if (7..=9).contains(&i) {
            let x = 347 - (i - 7) * 12;
            marks.extend([
                mark(HOOK, x - 4, x + 4, 288),
                mark(ANCHOR, x + 36, x + 44, 288),
            ]);
        } else {
            marks.extend([person(PLAYER, 440), person(FEET, 476)]);
        }
        let d = tick(&mut c, i, &Scene::fixture(&marks));
        match i {
            7..=8 => assert_eq!(d.reason, "settling-hook"),
            9 => {
                assert_eq!(d.reason, "tracking-hook");
                assert_eq!(c.flight.swing.as_ref().unwrap().highest, None);
            }
            10..=38 => assert_eq!(d.reason, "attached"),
            39 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
            _ => {}
        }
    }
}

#[test]
fn only_a_continuously_visible_latch_can_sustain_a_hold_during_occlusion() {
    for stop in ["lost-hook", "focus", "timeout", "no-hold"] {
        let mut c = Controller::default();
        c.flight.held = (stop != "no-hold").then_some((Action::Transfer, 0.0));
        let mut deadline = None;
        for i in 1..=52 {
            let x = 493 - i * 5;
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
            let due = *deadline.get_or_insert_with(|| d.deadline.unwrap());
            if i == 4 || (stop == "timeout" && d.frame.t < due) {
                assert_eq!((d.action, d.reason), (Action::Hold, "tracking-hook"));
                assert_eq!(d.deadline, Some(due));
                continue;
            }
            assert_eq!(d.action, Action::Release);
            assert!(c.flight.held.is_none());
            if stop == "timeout" {
                assert!(i > 24 && d.frame.t >= due);
                assert_eq!((d.state, d.reason), (State::Releasing, "swing-release"));
            } else {
                assert_eq!(d.state, State::Suspended);
            }
            break;
        }
        assert!(c.flight.held.is_none(), "{stop} never finished");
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
fn early_grapple_needs_a_lamp_that_will_still_be_ahead_at_dispatch() {
    let shot = |x, speed, elapsed| route::grapple_ready(x, 439, speed, elapsed, false);
    assert!(shot(406, 832., 0.1656));
    assert!(!shot(406, 832., 0.1498));
    assert!(!shot(406, 600., 0.1656));
    assert!(!shot(399, 887., 0.167));
    assert!(!shot(411, 860., 0.166));
    assert!(!shot(396, 880., 0.198));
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
