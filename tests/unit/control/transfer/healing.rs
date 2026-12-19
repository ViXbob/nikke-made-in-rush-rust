use super::*;

pub(super) fn apex(i: usize, controller: &Controller, d: &Decision) {
    match i {
        11946 => assert_eq!(d.reason, "attached"),
        11974..=11975 => {
            assert!(d.frame.hook.is_none() && d.frame.face.is_none());
            assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
        }
        11976 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
        11977..=11989 => {
            assert!(controller.flight.swing.is_some());
            assert_eq!((d.action, d.reason), (Action::Wait, "coast"));
        }
        11990 => {
            assert_eq!((d.anchor, d.frame.healing_y), (Some(650), Some(399)));
            assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"));
        }
        // There was no such shot in the recording. Hold through input
        // latency, then release without counting a new attachment.
        11991..=11993 => assert_eq!(d.action, Action::Hold),
        11994 => assert_eq!(d.action, Action::Release),
        11995.. => assert_eq!(d.action, Action::Wait),
        _ => {}
    }
}

pub(super) fn check(session: usize, run: usize, i: usize, controller: &Controller, d: &Decision) {
    match (session, run) {
        (25, 3) => match i {
            4157 => assert_eq!(d.frame.hook, Some((228, 288))),
            4167..=4174 => {
                assert_eq!(d.action, Action::Hold);
                assert!(controller.flight.swing.as_ref().unwrap().following_heal);
            }
            4175 => assert_eq!((d.action, d.reason), (Action::Release, "swing-release")),
            4176..=4192 => assert_eq!((d.action, d.reason), (Action::Wait, "coast")),
            4193 => {
                assert_eq!(d.anchor, Some(609));
                assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"));
            }
            4194..=4197 => assert_eq!(d.action, Action::Hold),
            4198 => assert_eq!(d.action, Action::Release),
            4199.. => assert!(!d.action.down() && controller.flight.swing.is_none()),
            _ => {}
        },
        (25, 5) | (26, 2) => {
            let (first, shot, hit) = if session == 25 {
                (4965, 4970, 4978)
            } else {
                (3757, 3767, 3775)
            };
            if (first..shot).contains(&i) {
                assert!(controller.flight.swing.is_some() && d.frame.laser_top.is_some());
                assert_eq!((d.action, d.reason), (Action::Wait, "coast"));
            }
            if i == shot {
                assert_eq!(d.action, Action::Transfer);
                assert!(d.frame.healing_y.is_some() && d.frame.laser_top.is_some());
            }
            if (shot + 1..=hit).contains(&i) {
                assert!(!d.action.press() && controller.flight.swing.is_none());
                if i == hit {
                    assert!(!d.action.down())
                }
            }
        }
        (26, 5) if i == 4449 => assert!(d.frame.grounded()),
        _ => {}
    }
    if session == 26 {
        let (first, release, shot, end) = match run {
            2 => (7736, 7739, 7743, 7756),
            3 => (7727, 7729, 7744, 7748),
            4 => (5052, 5074, 5088, 5098),
            _ => return,
        };
        if (first..release).contains(&i) {
            assert_eq!(d.action, Action::Hold, "{run} frame {i}");
            if run != 2 {
                assert!(controller.flight.swing.is_some());
            }
        } else if i == release {
            assert_eq!(d.action, Action::Release);
            assert_eq!(
                d.reason,
                if run == 2 {
                    "tap-complete"
                } else {
                    "swing-release"
                }
            );
        } else if (release + 1..shot).contains(&i) {
            assert_eq!(d.action, Action::Wait);
        } else if i == shot {
            assert!(d.anchor.is_some());
            assert_eq!(
                d.action,
                if run == 2 {
                    Action::Grapple
                } else {
                    Action::Transfer
                }
            );
        } else if (shot + 1..end).contains(&i) {
            // A proposed shot cannot establish an attachment in footage
            // where Space was never pressed.
            assert!(controller.flight.swing.is_none());
            assert_eq!(d.action, Action::Hold);
        } else if i == end {
            assert_eq!(d.action, Action::Release);
        }
    }
}
