use super::*;
use crate::control::{Controller, Policy};
use crate::vision::Mark;

#[test]
fn timing_changes_require_a_dominant_isolated_prop() {
    let (_, d) = released_swing();
    let m = d.evidence.learned.unwrap();
    let mut r = Reward {
        coins: 100.,
        props: 200.,
        heal: 200.,
        ..Reward::default()
    };
    let scene = Scene::fixture(&[mark(CHOCOLATE, 530, 548)]);
    assert!(window::can_retime(&scene, r, &m, 744.));
    let close = Scene::fixture(&[mark(CHOCOLATE, 390, 410), mark(FRAGMENT, 710, 730)]);
    assert!(!window::can_retime(&close, r, &m, 744.));
    r.coins = 250.;
    assert!(!window::can_retime(&scene, r, &m, 744.));
    assert!(!window::can_retime(&scene, Reward::default(), &m, 744.));
}

#[test]
fn marginal_chocolate_can_wait_for_an_eight_tick_cast() {
    let (flight, d) = released_swing();
    let mut m = d.evidence.learned.unwrap();
    m.schema = crate::model::CONDITIONAL;
    m.cadence = [0., 1., 0., 0.];
    let curve = flight.swing.unwrap().prediction.unwrap().0;
    let cast = Cast {
        ticks: 9,
        projected: None,
        face: 284.,
        pose: 2,
        speed: 858.7,
        elapsed: curve.seconds - 0.222,
        curve,
        response: [1., 0., 0.],
        hp: 42,
        shield: false,
    };
    let scene = Scene::fixture(&[Mark {
        top: 290,
        bottom: 319,
        ..mark(CHOCOLATE, 550, 579)
    }]);
    let mut window = window::Window {
        motion: None,
        earliest: 0.156,
        adaptive: true,
        drop_px: Some(15),
        recent_heal: false,
    };
    let mut r = cast.reward(&scene, m.profile, 0.);
    assert!(r.heal > 0.);
    window.compare(&scene, &m, cast, &mut r, true);
    assert!(r.wait > 0.);
    let mut reset = Reward {
        props: r.props,
        ..Reward::default()
    };
    window.earliest = 0.122;
    window.compare(&scene, &m, Cast { ticks: 7, ..cast }, &mut reset, true);
    assert_eq!(reset.wait, 0.);
}

fn mark(kind: i32, left: i32, right: i32) -> Mark {
    Mark {
        kind,
        left,
        right,
        top: 580,
        bottom: 600,
        quality: 100,
    }
}

#[test]
fn requires_continuous_measured_floor_and_no_attachment_or_hazard() {
    let floor = mark(FLOOR, 209, 751);
    assert!(clear_path(&Scene::fixture(&[floor]), 666));
    assert!(!clear_path(&Scene::fixture(&[floor]), 751));
    assert!(!clear_path(
        &Scene::fixture(&[mark(FLOOR, 209, 510), mark(FLOOR, 511, 751)]),
        664
    ));
    for kind in [GAP, ANCHOR, OBSTACLE, LASER] {
        assert!(!clear_path(
            &Scene::fixture(&[floor, mark(kind, 625, 665)]),
            600
        ));
    }
    assert!(!clear_path(
        &Scene::fixture(&[Mark {
            quality: 0,
            ..floor
        }]),
        500
    ));
}

#[test]
fn optional_press_has_its_own_deadline_and_stays_spent_after_release() {
    let floor = mark(FLOOR, 209, 751);
    let scene = Scene::fixture(&[floor]);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame.face = Some((287, 295));
    d.frame.feet = Some((283, 325));
    d.frame.t = 0.;
    let mut flight = Flight::default();
    let sent = flight.start_collection(d);
    assert!(sent.action.press() && sent.action.down());
    assert_eq!(flight.deadline(&sent), Some(HOLD));
    assert!(flight.attempted && flight.pending.is_none());
    d.frame.t = HOLD / 2.;
    assert_eq!(flight.collecting(&scene, d).unwrap().action, Action::Hold);
    let mut interrupted = flight.clone();
    let lamp = Scene::fixture(&[floor, mark(ANCHOR, 510, 520)]);
    assert_eq!(
        interrupted.collecting(&lamp, d).unwrap().action,
        Action::Release
    );
    assert!(interrupted.attempted && !interrupted.ready(d.frame.t));
    d.frame.t = HOLD;
    assert_eq!(
        flight.collecting(&scene, d).unwrap().action,
        Action::Release
    );
    assert!(flight.attempted && flight.held.is_none());
    assert!(flight.collecting(&scene, d).is_none());
}

pub(super) fn released_swing() -> (Flight, Decision) {
    use crate::control::learning::Player;
    use crate::model::{Mode, ModelSnapshot};
    let mut snapshot = ModelSnapshot::builtin().unwrap();
    snapshot.enable_collection().unwrap();
    let mut player = Player::new(
        Policy::predictive(true),
        Some((snapshot.into(), Mode::Frozen)),
    );
    let scene = Scene::fixture(&[mark(FLOOR, 360, 751), mark(GAP, 209, 360)]);
    let mut d = player.active.step(&scene, 0, 0, true);
    d.evidence.learned.as_mut().unwrap().speed = 606.;
    d.evidence.sigma = 3.;
    d.evidence.progress = Some(1);
    d.evidence.descending = true;
    d.frame.motion.speed = Some(606.);
    d.frame.face = Some((287, 281));
    d.frame.feet = Some((287, 316));
    d.frame.hook = Some((415, 287));
    let mut flight = Flight {
        held: Some((Action::Grapple, 0.)),
        ..Flight::default()
    };
    flight.latch(d.frame, false);
    flight.held = None;
    d.frame.hook = None;
    d.frame.t = flight.swing.as_ref().unwrap().prediction.unwrap().0.seconds - 0.32;
    (flight, d)
}

#[test]
fn trajectory_checks_the_lip_and_entire_landing_interval() {
    let (flight, mut d) = released_swing();
    let swing = flight.swing.as_ref().unwrap();
    let floor = mark(FLOOR, 360, 751);
    let gap = mark(GAP, 209, 360);
    assert!(safe_trajectory(&Scene::fixture(&[floor, gap]), &d, swing));
    for unsafe_mark in [
        mark(GAP, 209, 460),
        mark(GAP, 540, 558),
        mark(LASER, 300, 332),
        mark(OBSTACLE, 660, 720),
        mark(ANCHOR, 440, 470),
        Mark { top: 325, ..gap },
    ] {
        assert!(!safe_trajectory(
            &Scene::fixture(&[floor, unsafe_mark]),
            &d,
            swing
        ));
    }
    for bad_floor in [
        Mark {
            quality: 0,
            ..floor
        },
        Mark { left: 450, ..floor },
        Mark {
            right: 540,
            ..floor
        },
    ] {
        assert!(!safe_trajectory(
            &Scene::fixture(&[bad_floor, gap]),
            &d,
            swing
        ));
    }
    d.evidence.sigma = 100.;
    assert!(!safe_trajectory(&Scene::fixture(&[floor, gap]), &d, swing));
}

#[test]
fn evaluates_measured_heights_outside_the_historical_band() {
    let (flight, mut d) = released_swing();
    let swing = flight.swing.as_ref().unwrap();
    for y in [223, 249, 421, 424] {
        let scene = Scene::fixture(&[
            mark(FLOOR, 360, 751),
            mark(GAP, 209, 360),
            Mark {
                top: y - 115,
                bottom: y - 85,
                ..mark(CHOCOLATE, 475, 505)
            },
        ]);
        d.frame.face = Some((287, y));
        d.frame.feet = Some((287, y + 32));
        d.evidence.learned.as_mut().unwrap().schema = crate::model::FREE_HEIGHT;
        let quote = flight
            .collection_reward(&scene, &d, swing, Some((287, y - 3)))
            .unwrap_or_else(|| panic!("no collection estimate at face Y {y}"));
        assert!(quote.heal > 0. && quote.wait.is_finite(), "face {y}");
        d.evidence.descending = false;
        assert!(flight.collection_reward(&scene, &d, swing, None).is_none());
        d.evidence.descending = true;
        d.evidence.learned.as_mut().unwrap().schema = crate::model::STOPPING;
        assert!(flight.collection_reward(&scene, &d, swing, None).is_none());
    }
}

#[test]
fn healed_pose_loss_can_only_bridge_an_existing_bounded_hold() {
    let (mut flight, mut d) = released_swing();
    let scene = Scene::fixture(&[mark(FLOOR, 360, 751), mark(GAP, 209, 360)]);
    d.comparison.collection = Some(Reward {
        ticks: 6,
        ..Reward::default()
    });
    let start = d.frame.t;
    flight.start_collection(d);
    d.frame.t += 0.02;
    d.frame.feet = None;
    d.evidence.recent_heal = true;
    d.evidence.height = Some(330.);
    d.evidence.spread = 10.;
    d.evidence.age = 0.02;
    assert_eq!(flight.deadline(&d), Some(start + 0.1));
    assert_eq!(flight.collecting(&scene, d).unwrap().action, Action::Hold);
    for (healed, age) in [(false, 0.02), (true, 0.09)] {
        let mut copy = flight.clone();
        let mut lost = d;
        lost.evidence.recent_heal = healed;
        lost.evidence.age = age;
        assert_eq!(
            copy.collecting(&scene, lost).unwrap().reason,
            "pickup-interrupted"
        );
    }
    d.frame.t = start + 0.101;
    assert_eq!(
        flight.collecting(&scene, d).unwrap().reason,
        "pickup-complete"
    );
    assert!(flight.attempted && flight.collection_hold.is_none());
    assert!(
        flight
            .collection_reward(&scene, &d, flight.swing.as_ref().unwrap(), None)
            .is_none()
    );
}

#[test]
fn wait_loses_expired_mass_without_renormalizing() {
    let (flight, d) = released_swing();
    let mut m = d.evidence.learned.unwrap();
    m.schema = crate::model::CONDITIONAL;
    let curve = flight.swing.unwrap().prediction.unwrap().0;
    let cast = Cast {
        ticks: 9,
        projected: None,
        face: 281.,
        pose: 0,
        speed: 606.,
        elapsed: curve.seconds - 0.248,
        curve,
        response: [0.2, 0.7, 0.1],
        hp: 80,
        shield: false,
    };
    let scene = Scene::fixture(&[
        Mark {
            top: 216,
            bottom: 237,
            ..mark(GOLD, 485, 506)
        },
        Mark {
            top: 216,
            bottom: 237,
            ..mark(GOLD, 523, 544)
        },
    ]);
    let window = window::Window {
        motion: None,
        earliest: 0.167,
        adaptive: true,
        drop_px: Some(9),
        recent_heal: false,
    };
    m.cadence = [0., 1., 0., 0.];
    let mut r = Reward::default();
    window.compare(&scene, &m, cast, &mut r, true);
    assert!(r.wait_one > 50.);
    assert!((r.wait_probability - 3. / 5. * 652. / 698.).abs() < 1e-9);
    assert!((r.wait - r.wait_probability * r.wait_one).abs() < 1e-8);
    m.cadence = [1., 0., 0., 0.];
    m.after_repeat = [0., 1., 0., 0.];
    let mut expired = Reward::default();
    window.compare(&scene, &m, cast, &mut expired, true);
    assert_eq!(expired.wait, 0.);
    assert!(expired.wait_one > 0.);
    let mut old = Reward::default();
    window.compare(&scene, &m, cast, &mut old, false);
    assert_eq!(old.wait, r.wait_one);
}

#[test]
fn short_cast_never_prices_unreachable_ticks() {
    assert_eq!(window::horizon(0.1497, false), None);
    assert_eq!(window::horizon(0.1497, true), Some(8));
    assert_eq!(window::horizon(0.049, true), None);
    assert_eq!(window::horizon(0.050, true), Some(3));
    assert_eq!(window::horizon(0.3, true), Some(9));
}
