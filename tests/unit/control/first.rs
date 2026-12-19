use super::*;
use crate::{
    control::{Controller, Policy, learning::Online},
    model::{Mode, ModelSnapshot},
    vision::Mark,
};
use std::sync::Arc;
fn decision(s: &Scene) -> Decision {
    let mut d = Controller::new(Policy::predictive(true)).step(s, 0, 0, true);
    d.frame.motion.speed = Some(600.);
    d.evidence.hp = Some(15);
    d.evidence.progress = Some(1);
    let mut online = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Frozen);
    d.evidence.learned = Some(online.observe(d.frame, &d.evidence, false));
    d
}
fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 5,
        bottom: y + 5,
        quality: 96,
    }
}
fn floor() -> Mark {
    Mark {
        left: 209,
        right: 751,
        ..mark(FLOOR, 400, 587)
    }
}
#[test]
fn risk_ordering_retains_misses_and_uncertainty() {
    let d = decision(&Scene::fixture(&[floor()]));
    let m = d.evidence.learned.unwrap();
    let rich = Risk {
        reward: 1e6,
        ..Risk::lost()
    };
    let hit = Risk {
        damage: 10.,
        ..Risk::default()
    };
    assert!(hit.dominates(rich, 0., m.profile));
    assert!(!rich.dominates(hit, 0., m.profile));
    assert!(!Risk::unknown().dominates(Risk::lost(), 0., m.profile));
    let attempt = shot_risk(m, true, Risk::lost(), 0.2, 0.45);
    assert!(attempt.fatal >= 0.55 && attempt.unresolved >= 0.25);
    assert!(attempt.fatal + attempt.unresolved <= 1.);
    let mut r = Ranking::default();
    assert_eq!(
        r.compare(Action::Grapple, m, [attempt, rich, rich]),
        Some(true)
    );
    assert_eq!(
        r.compare(Action::Transfer, m, [rich, attempt, rich]),
        Some(false)
    );
    assert_eq!(
        r.compare(Action::Release, m, [Risk::unknown(), rich, rich]),
        None
    );
    assert_eq!(
        r.compare(
            Action::Jump,
            m,
            [
                Risk {
                    reward: 50.,
                    ..Default::default()
                },
                Risk::default(),
                Risk::default()
            ]
        ),
        Some(true)
    );
}

#[test]
fn waiting_after_repeats_accounts_for_every_scenario() {
    let mut m = decision(&Scene::fixture(&[floor()]))
        .evidence
        .learned
        .unwrap();
    m.cadence = [0.5, 0.25, 0.25, 0.];
    m.after_repeat = [0.75, 0., 0.125, 0.125];
    assert_eq!(advances(m), [0.25, 0.5, 0.25]);
    m.after_repeat = [1., 0., 0., 0.];
    assert_eq!(advances(m).iter().sum::<f64>(), 0.5);
}

#[test]
fn contact_allowance_and_overlapping_rows_charge_once() {
    let s = Scene::fixture(&[
        floor(),
        mark(OBSTACLE, 352, 590),
        mark(OBSTACLE, 361, 590),
        mark(OBSTACLE, 370, 590),
        mark(GOLD, 372, 585),
    ]);
    let d = decision(&s);
    let m = d.evidence.learned.unwrap();
    let w = World::swept(&s, m.speed, m.profile.body);
    let mut o = Outcome::initial(&s, d.evidence);
    w.travel(&mut o, 0., 0.08, None);
    assert_eq!(o.exposure(m.profile.silver).damage, m.profile.damage);
    w.travel(&mut o, 0.08, 0.2, None);
    w.travel(&mut o, 0.2, 0.4, None);
    let risk = o.exposure(m.profile.silver);
    assert_eq!(risk.damage, m.profile.damage);
    assert_eq!(risk.reward, m.profile.gold);
    assert_eq!(risk.fatal, 0.);
}

#[test]
fn ground_and_held_decisions_use_the_same_comparison() {
    let scene = Scene::fixture(&[floor(), mark(GOLD, 445, 417)]);
    let mut d = decision(&scene);
    d.landing = Some((580, true));
    assert!(!jump(&scene, &mut d, false));
    let r = d.comparison.rank;
    assert!(r.evaluated);
    assert_eq!(r.immediate, Some(Action::Jump));
    assert!(r.options[0].reward > r.options[2].reward);
    d.frame.t = 0.52;
    assert!(!attached(&scene, &mut d, 0., 0.64));
    assert_eq!(d.comparison.rank.immediate, Some(Action::Release));
    assert!(attached(&scene, &mut d, 0., 0.52));
}

#[test]
fn ambiguous_marker_and_predicted_lamp_never_create_a_shot() {
    let mut scene = Scene::fixture(&[floor()]);
    scene.add_prediction(mark(ANCHOR, 570, 287));
    let mut d = decision(&scene);
    d.anchor = Some(570);
    d.evidence.target = Some(1);
    d.frame.healing_y = Some(365);
    d.frame.face = None;
    let reference = super::super::rank::Reference {
        aligned: true,
        closing: true,
        advance: true,
        marker: true,
    };
    assert!(super::super::rank::choose(&scene, &mut d, Action::Transfer, 0.8, reference).is_none());
    assert_eq!(d.comparison.rank.choice, "ineligible");
    let real = Scene::fixture(&[floor(), mark(ANCHOR, 570, 287)]);
    d.evidence.ambiguous = true;
    assert!(super::super::rank::choose(&real, &mut d, Action::Transfer, 0.8, reference).is_none());
    d.evidence.ambiguous = false;
    d.comparison.scenarios = 9;
    d.comparison.now.lost = 0.1;
    d.comparison.wait.lost = 0.7;
    d.comparison.gap.coast = Coast::FatalGap;
    assert!(super::super::rank::choose(&real, &mut d, Action::Transfer, 0.8, reference).is_some());
    let r = d.comparison.rank;
    assert!(r.evaluated && !r.ranked && r.options[0].unresolved >= 0.9);
}
