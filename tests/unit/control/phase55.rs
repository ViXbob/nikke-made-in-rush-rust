//! Frame-specific Phase 5.5 evidence. All actions are also checked by the shared runner.
use super::*;

pub(super) fn check(
    (session, run, i): (usize, usize, usize),
    s: &Scene,
    d: &Decision,
    deadline: &mut Option<f64>,
) {
    match session {
        24 => match i {
            11973 => *deadline = d.deadline,
            11974 => {
                assert!(d.frame.t >= deadline.unwrap());
                assert_eq!((d.action, d.reason), (Action::Release, "swing-release"));
            }
            11975..=11989 => assert_eq!((d.action, d.reason), (Action::Wait, "coast")),
            11990 => assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer")),
            _ => {}
        },
        27 => check_live27(run, i, s, d),
        28 => check_live28(run, i, d, deadline),
        29 => check_live29(run, i, d),
        30 => check_live30(run, i, d, deadline),
        31 => check_live31(run, i, d, deadline),
        32 => check_live32(run, i, s, d),
        _ => unreachable!(),
    }
}

fn check_live27(run: usize, i: usize, s: &Scene, d: &Decision) {
    match (run, i) {
        (1, 2207 | 2831 | 4963) | (3, 8145) | (4, 8869) | (5, 1955) => {
            assert!(d.frame.grounded())
        }
        (1, 4934..=4936) | (2, 6136..=6143) => assert_eq!(d.action, Action::Hold),
        (1, 4937) | (3, 9599) => {
            assert_eq!((d.action, d.reason), (Action::Release, "swing-release"))
        }
        (1, 9316 | 9722) | (4, 9912) => assert_eq!(d.action, Action::Transfer),
        (1, 9882) => assert!(d.comparison.scenarios > 0 && !d.comparison.supported),
        (2, 6135) => assert_eq!(d.reason, "healing-transfer"),
        (2, 6256) => assert!(!d.action.down()),
        (3, 9583) => assert!(d.evidence.exit),
        (3, 9600) => assert_eq!(d.reason, "coast"),
        (3, 9618) => assert!(d.comparison.wait.lost > d.comparison.now.lost),
        (4, 8837) => assert_eq!((s.hp, d.action, d.reason), (14, Action::Jump, "obstacle")),
        (4, 8854) => assert!(d.frame.feet.unwrap().1 < 510),
        (4, 8925) => assert_eq!(s.hp, 13),
        (4, 10029) => assert_eq!(s.hp, 0),
        (5, 7157) => {
            assert!(d.comparison.wait.lost > d.comparison.now.lost && d.comparison.scenarios == 12)
        }
        (5, 7159) => assert!(!d.action.press()),
        _ => {}
    }
    if run == 2 && matches!(i, 6139 | 6140) {
        assert!(d.evidence.projectile);
        assert!(
            d.frame
                .hook
                .unwrap()
                .1
                .abs_diff(if i == 6139 { 233 } else { 208 })
                <= 2
        );
    }
    if run == 2 && i == 6143 {
        assert!(d.evidence.latch);
    }
}

fn check_live28(run: usize, i: usize, d: &Decision, deadline: &mut Option<f64>) {
    match (run, i) {
        (2, 3625) => *deadline = d.deadline,
        (2, 3626..=3628) => {
            if i == 3626 {
                assert_eq!(d.frame.motion.speed, None);
                assert!(d.frame.face.is_none() && d.frame.feet.is_none());
            }
            assert!(d.anchor.is_none() && d.frame.laser_top.is_some());
            assert_eq!((d.action, d.reason), (Action::Hold, "healing-swing"));
            assert_eq!(d.deadline, *deadline);
            assert!(d.frame.t < deadline.unwrap());
        }
        (2, 3629) => {
            assert_eq!((d.action, d.reason), (Action::Release, "swing-release"));
            assert!(d.frame.t >= deadline.unwrap());
        }
        (2, 3630..=3646) => assert_eq!((d.action, d.reason), (Action::Wait, "coast")),
        (2, 3647) => assert_eq!(
            (d.action, d.reason, d.anchor),
            (Action::Transfer, "healing-transfer", Some(603))
        ),
        (2, 3648..=3651) => assert_eq!(d.action, Action::Hold),
        (2, 3652) => assert_eq!(d.action, Action::Release),
        (3, 10461) => assert_eq!(d.reason, "window-transfer"),
        (3, 10469) => assert!(d.evidence.latch),
        _ => {}
    }
}

fn check_live29(run: usize, i: usize, d: &Decision) {
    match (run, i) {
        (2, 6775) => assert!(
            d.frame.face.is_some() && d.frame.healing_y.is_some() && d.action == Action::Transfer
        ),
        (2, 6777..=6796) => {
            assert_eq!(d.action, Action::Hold);
            if i == 6784 {
                assert!(!d.evidence.latch);
            }
            if i == 6785 {
                assert!(d.evidence.latch);
            }
        }
        (2, 6797 | 6896) | (5, 1583 | 5081) => assert_eq!(d.action, Action::Release),
        (2, 6902) => assert_eq!((d.action, d.reason), (Action::Grapple, "blink-grapple")),
        (3, 4216) | (4, 6178) => {
            assert_eq!((d.action, d.reason), (Action::Transfer, "window-transfer"));
            assert!(d.comparison.wait.lost > 0.4 && d.evidence.progress == Some(2));
        }
        (3, 4217) | (4, 6179) => assert!(!d.action.press()),
        (5, 1455) => assert_eq!(d.action, Action::Grapple),
        (5, 1465 | 1590) => assert!(!d.action.press()),
        (5, 1576) => {
            assert!(d.frame.feet.is_none() && d.evidence.blink);
            assert_eq!((d.action, d.reason), (Action::Jump, "blink-obstacle"));
        }
        (5, 5072..=5080) => assert_eq!(d.action, Action::Hold),
        (5, 5098) => assert_eq!(d.reason, "healing-transfer"),
        _ => {}
    }
}

fn check_live30(run: usize, i: usize, d: &Decision, deadline: &mut Option<f64>) {
    match (run, i) {
        (1, 8119) | (2, 7282) => *deadline = d.deadline,
        (1, 8120..=8123) | (2, 7283..=7291) => {
            if matches!((run, i), (1, 8120) | (2, 7283)) {
                assert!(d.evidence.recent_heal);
            }
            assert_eq!(d.action, Action::Hold);
            assert_eq!(d.deadline, *deadline);
            assert!(d.frame.t < deadline.unwrap());
        }
        (1, 8124) | (2, 7292) => {
            assert_eq!(d.reason, "swing-release");
            assert!(d.frame.t >= deadline.unwrap());
        }
        (1, 8145) | (2, 7306) => {
            assert_eq!((d.action, d.reason), (Action::Transfer, "healing-transfer"))
        }
        (2, 7408) => {
            assert!(d.action == Action::Jump && d.frame.grounded() && d.evidence.blink)
        }
        (2, 7410) => assert!(!d.action.press()),
        (4, 4445) => assert_eq!(d.action, Action::Hold),
        (4, 4453) => assert!(d.evidence.latch),
        (4, 11759) | (5, 9499) => {
            assert_eq!((d.action, d.reason), (Action::Transfer, "window-transfer"));
            assert!(!d.comparison.supported && d.comparison.now.lost < d.comparison.wait.lost);
        }
        (1, 8149) | (2, 7313) | (4, 11767) | (5, 9509) => {
            assert_eq!(d.action, Action::Release)
        }
        _ => {}
    }
}

fn check_live31(run: usize, i: usize, d: &Decision, deadline: &mut Option<f64>) {
    match (run, i) {
        (1, 6683) | (2, 11894) => {
            assert_eq!(d.reason, "window-transfer");
            assert!(
                d.comparison.now.lost < d.comparison.wait.lost && d.comparison.wait.lost > 0.25
            );
        }
        (2, 7187) => {
            assert!(d.evidence.latch);
            *deadline = d.deadline;
        }
        (2, 7192..=7205) => {
            assert_eq!(d.reason, "attached");
            assert_eq!(d.deadline, *deadline);
        }
        (2, 7206) => {
            assert_eq!(d.reason, "swing-release");
            assert!(d.frame.t >= deadline.unwrap());
        }
        (4, 6439) => *deadline = d.deadline,
        (4, 6444) => {
            assert_eq!(d.reason, "pending-grapple");
            assert_eq!(d.deadline, *deadline);
            assert_eq!(d.evidence.progress, Some(0));
            assert!(!d.evidence.latch);
        }
        (4, 6445) => assert!(d.evidence.latch),
        _ => {}
    }
}

fn check_live32(run: usize, i: usize, s: &Scene, d: &Decision) {
    match (run, i) {
        (1, 3801..=3812) | (4, 6342..=6358) => {
            let expected = if run == 1 {
                32_678_555_656
            } else {
                33_181_766_005
            };
            assert_eq!((d.deadline.unwrap() * 1e6).round() as u64, expected);
            assert!(d.frame.t < d.deadline.unwrap());
            if i == 6342 {
                assert_eq!(d.frame.hook, Some((223, 289)));
                assert_eq!(d.frame.healing_y, Some(482));
                assert_eq!(d.evidence.hook, belief::Hook::Confirmed);
                assert_eq!(d.evidence.support.hook, belief::Visibility::Clipped);
                assert!(d.evidence.support.feet_age > 0.350);
                assert_eq!(d.evidence.support.projected, Some((209, 235)));
            }
            if matches!(i, 3801 | 6343) {
                assert_eq!(d.evidence.support.hook, belief::Visibility::Exited);
                assert!(d.evidence.support.rising);
            }
        }
        (1, 3813) | (4, 6359) => assert_eq!(d.reason, "swing-release"),
        (4, 6313) => assert_eq!(d.action, Action::Grapple),
        (4, 6375) => assert_eq!(d.reason, "next-chandelier"),
        (3, 3323) | (5, 11132) => assert!(!d.action.down()),
        (1, 8959) | (2, 6564) => {
            let g = d.comparison.gap;
            assert_eq!(g.coast, route::Coast::FatalGap);
            assert!(g.now.possible > 0. && g.wait.core > g.now.core);
            assert_eq!((g.delay, g.reason), (1, "wait-intercept"));
            assert!(d.comparison.wait.lost > d.comparison.now.lost);
            assert_eq!(d.evidence.progress, Some(1));
        }
        (1, 8960) | (2, 6566) => {
            assert_eq!(d.evidence.progress, Some(2));
            let g = d.comparison.gap;
            assert!(g.selected && g.now.possible > 0. && g.wait.possible == 0.);
            assert_eq!(
                (d.action, d.reason),
                (Action::Transfer, "last-resort-transfer")
            );
            assert!(d.frame.face.unwrap().1 >= 410 && d.anchor.unwrap() > 610);
        }
        (1, 8961) | (2, 6565) => assert_eq!(d.evidence.progress, Some(0)),
        (2, 3124) => assert_eq!(d.frame.hook, Some((330, 289))),
        (2, 3190) => assert_eq!((s.rush, d.reason), (1, "rush-approach")),
        (2, 5765) => assert_eq!(d.reason, "healing-transfer"),
        (2, 5773) | (3, 6222 | 8785) | (4, 6321) | (5, 10375) => assert!(d.evidence.latch),
        (3, 6213 | 8776) | (5, 10367) => assert_eq!(d.reason, "closing-transfer"),
        (5, 575 | 601) => {
            assert!(
                s.objects()
                    .iter()
                    .any(|m| m.kind == OBSTACLE && m.top == 510)
            );
            assert_eq!(s.hp, if i == 575 { 98 } else { 87 });
        }
        (5, 8380) => {
            assert_eq!(d.reason, "edge-obstacle");
            assert_eq!(
                s.objects()
                    .iter()
                    .filter(|m| m.kind == OBSTACLE && m.top == 510)
                    .count(),
                3
            );
        }
        (5, 8395) => assert!(d.frame.feet.unwrap().1 < 510),
        _ => {}
    }
}
