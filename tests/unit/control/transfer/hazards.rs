use super::*;

#[test]
#[ignore = "requires live-22, live-25 and live-26 rabbit damage clips and CUDA"]
fn jumps_before_grouped_rabbits() -> Result<()> {
    for (session, run, start, len, hit, jump) in [
        (22, 3, 6464, 126, 6499, 6486),
        (25, 4, 6869, 125, 6904, 6892),
        (26, 1, 7801, 121, 7836, 7824),
        (26, 5, 7022, 126, 7057, 7046),
    ] {
        let dir = format!("recordings/live-{session}/run-{run:02}");
        let file = format!("damage-{hit:06}.rush");
        replay_observations(
            Path::new(&dir),
            Some(&file),
            start,
            len,
            start..jump,
            |i, _, d| {
                if i == jump {
                    assert_eq!(d.action, Action::Jump);
                    assert!(d.frame.grounded());
                } else if (jump + 1..=hit).contains(&i) {
                    assert!(!d.action.press(), "second jump at {i}");
                    if i == hit {
                        assert!(!d.action.down());
                    }
                } else if session == 22 {
                    // The recorded collision led to a blink on the next
                    // laser jump. Reacquire only after three measured faces.
                    match i {
                        6571 => assert_eq!(d.action, Action::Jump),
                        6572 => assert_eq!(d.action, Action::Release),
                        6573..=6581 => assert_eq!(d.action, Action::Wait),
                        6582 => {
                            assert_eq!(d.anchor, Some(397));
                            assert_eq!((d.action, d.reason), (Action::Grapple, "blink-grapple"));
                        }
                        6583..=6585 => {
                            assert_eq!((d.action, d.reason), (Action::Hold, "pending-grapple"))
                        }
                        6586 => assert_eq!(d.action, Action::Release),
                        _ => {}
                    }
                }
            },
        )?;
    }
    Ok(())
}

#[test]
#[ignore = "requires live-22 observations, three ending clips and CUDA"]
fn repeated_coin_grid_and_both_closing_chandelier_windows() -> Result<()> {
    for (run, file, start, len, unchanged) in [
        (1, "ending-003727.rush", 3727, 118, 0..3844),
        (2, "ending-006510.rush", 6510, 121, 6529..6611),
        (3, "ending-006662.rush", 6662, 120, 5480..6745),
    ] {
        let dir = format!("recordings/live-22/run-{run:02}");
        let mut checked = false;
        replay_observations(
            Path::new(&dir),
            Some(file),
            start,
            len,
            unchanged,
            |i, _, d| match (run, i) {
                (1, 3843) => assert_eq!(d.frame.motion.step, Some(37)),
                (1, 3844) => {
                    assert_ne!(d.reason, "stationary");
                    checked = true;
                }
                (2, 6611) => {
                    assert_eq!(d.anchor, Some(633));
                    assert_eq!((d.action, d.reason), (Action::Transfer, "closing-transfer"));
                    checked = true;
                }
                (3, 6744) => assert_eq!(d.action, Action::Wait),
                (3, 6745) => {
                    assert_eq!(d.anchor, Some(406));
                    assert_eq!(d.action, Action::Grapple);
                    checked = true;
                }
                _ if checked => assert!(!d.action.press(), "retry in run {run} at {i}"),
                _ => {}
            },
        )?;
        assert!(checked);
    }
    Ok(())
}

#[test]
#[ignore = "requires live-13 annotations, damage-007001.rush and CUDA"]
fn closing_windows_over_a_laser_and_the_final_gap() -> Result<()> {
    let mut shots = Vec::new();
    replay_observations(
        Path::new("recordings/live-13/run-01"),
        Some("damage-007001.rush"),
        6966,
        124,
        6966..6993,
        |i, _, d| {
            if d.reason == "closing-transfer" {
                assert_eq!(d.action, Action::Transfer);
                assert_eq!(d.plan.unwrap().now(), Action::Transfer);
                shots.push((i, d.anchor.unwrap()));
            }
            if i > 7401 {
                assert!(!d.action.press(), "retry at {i}");
            }
        },
    )?;
    // The clip covers the laser. The final gap is in the remaining boxes.
    assert_eq!(shots, [(6993, 616), (7401, 619)]);
    Ok(())
}

#[test]
#[ignore = "requires live-16 observations"]
fn high_speed_obstacles_before_the_last_gap() -> Result<()> {
    let mut takeoff = None;
    let mut checked = 0;
    replay_observations(
        Path::new("recordings/live-16/run-01"),
        None,
        0,
        0,
        0..6042,
        |i, _, d| {
            if i == 6042 {
                assert_eq!((d.action, d.reason), (Action::Jump, "edge-obstacle"));
                assert_eq!(d.landing, Some((712, false)));
                assert!(d.shield && d.plan.unwrap().risk > 0);
                takeoff = Some(d.frame.t);
            }
            if i == 6049 {
                assert_eq!(d.action, Action::Release);
            }
            // Check only the terrain. The logged player did not take this route.
            if let Some(t) = takeoff
                && (0.453..=0.553).contains(&(d.frame.t - t))
            {
                assert!(
                    d.frame.support.is_some() && !d.frame.obstacle && d.frame.laser_top.is_none()
                );
                checked += 1;
            }
        },
    )?;
    assert_eq!(checked, 6);
    Ok(())
}

#[test]
#[ignore = "requires live-18 observations"]
fn unbroken_high_speed_descent_over_the_final_gap() -> Result<()> {
    let mut transferred = false;
    replay_observations(
        Path::new("recordings/live-18/run-01"),
        None,
        0,
        0,
        0..7084,
        |i, _, d| {
            if i == 7084 {
                assert_eq!(d.anchor, Some(676));
                assert_eq!((d.action, d.reason), (Action::Transfer, "closing-transfer"));
                assert_eq!(d.plan.unwrap().now(), Action::Transfer);
                transferred = true;
            }
            if i > 7084 {
                assert!(!d.action.press(), "unexpected retry at frame {i}");
            }
        },
    )?;
    assert!(transferred);
    Ok(())
}

#[test]
#[ignore = "requires live-19 run 2, ending-004628.rush and CUDA"]
fn healing_in_flight_and_motion_through_laser_damage() -> Result<()> {
    replay_observations(
        Path::new("recordings/live-19/run-02"),
        Some("ending-004628.rush"),
        4628,
        120,
        0..4690,
        |i, _, d| {
            if (4690..=4710).contains(&i) {
                assert!(
                    d.frame.face.is_some() && d.frame.feet.is_some(),
                    "frame {i}"
                );
            }
            if i >= 4714 {
                assert_ne!(d.reason, "stationary", "frame {i}");
                assert!(d.frame.motion.speed.is_some_and(|v| v > 450.0));
            }
            match i {
                4690 => assert_eq!((d.action, d.reason), (Action::Release, "tap-complete")),
                4698 => {
                    assert!(d.frame.healing_y.is_some());
                    assert_eq!((d.action, d.reason), (Action::Grapple, "chandelier"));
                }
                4699..=4710 => assert_eq!(d.action, Action::Hold),
                4711 => assert_eq!((d.action, d.reason), (Action::Release, "lost-player")),
                4746 => assert_eq!(d.frame.motion.step, Some(13)),
                4747 => assert_eq!((d.action, d.reason), (Action::Wait, "lost-player")),
                _ => {}
            }
        },
    )
}
