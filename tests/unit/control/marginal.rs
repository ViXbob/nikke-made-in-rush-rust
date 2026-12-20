use super::*;
use crate::{
    control::{
        Action, Controller, Policy,
        learning::Online,
        planner::rank::{self, Reference},
    },
    model::{Mode, ModelSnapshot},
    vision::{Mark, kind::*},
};
use std::sync::Arc;

#[test]
fn no_delayed_launch_can_introduce_a_new_response_or_a_core_contact() {
    let now = Coverage {
        possible: 0.9,
        responses: 0b011,
        ..Default::default()
    };
    let later = Coverage {
        possible: 0.4,
        responses: 0b001,
        ..Default::default()
    };
    assert_eq!(now.marginal_limit(&[later, Coverage::default()]), Some(0.4));
    assert_eq!(now.marginal_limit(&[later, now]), Some(0.9));
    assert_eq!(now.marginal_limit(&[]), None);
    for other in [
        Coverage {
            core: 0.01,
            ..later
        },
        Coverage {
            responses: 0b100,
            ..later
        },
    ] {
        assert_eq!(now.marginal_limit(&[later, other]), None);
    }
    for current in [
        Coverage { core: 0.2, ..now },
        Coverage {
            unknown: 0.1,
            ..now
        },
        Coverage::default(),
    ] {
        assert_eq!(current.marginal_limit(&[later]), None);
    }
}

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

#[test]
fn multi_tick_descent_can_rescue_only_an_eligible_fatal_gap() {
    let gap = mark(GAP, 210, 750, 591);
    let lamp = mark(ANCHOR, 633, 643, 287);
    let samples = [
        (0., 681, 367, 400),
        (0.019, 667, 383, 429),
        (0.056, 638, 411, 451),
    ]
    .map(|(t, x, y, foot)| {
        let mut f = Frame {
            t,
            face: Some((274, y)),
            feet: Some((288, foot)),
            anchor: Some(x),
            active: true,
            ..Frame::default()
        };
        f.motion.speed = Some(860.);
        f
    });
    let mut learner = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Online);
    let fit = physics::trajectory(860., Some(435)).unwrap();
    for case in [
        "rescue",
        "legacy",
        "one tick",
        "repeat",
        "missing progress",
        "short",
        "conflict",
        "safe",
        "no lamp",
        "predicted",
        "ambiguous",
        "unsupported",
        "stale",
        "rush",
        "hook",
        "no pose",
        "disabled",
        "no health",
    ] {
        let mut scene = Scene::fixture(&[gap, lamp]);
        let mut history = samples;
        let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
        d.frame = samples[2];
        d.anchor = Some(638);
        d.landing = Some((383, false));
        let e = &mut d.evidence;
        e.modes = [0., 0., 0., 1.];
        e.target = Some(1);
        e.target_samples = 6;
        e.age = 0.;
        e.progress = Some(2);
        e.ambiguous = false;
        e.sigma = 1.2;
        let mut f = learner.observe(d.frame, e, false);
        f.speed = 865.45;
        f.noise = 0.4;
        match case {
            "legacy" => f.schema = 4,
            "one tick" => e.progress = Some(1),
            "repeat" => e.progress = Some(0),
            "missing progress" => e.progress = None,
            "conflict" => scene = Scene::fixture(&[gap, lamp, mark(FLOOR, 380, 570, 591)]),
            "safe" => scene = Scene::fixture(&[lamp, mark(FLOOR, 210, 750, 591)]),
            "no lamp" => scene = Scene::fixture(&[gap]),
            "predicted" => {
                scene = Scene::fixture(&[gap]);
                scene.add_prediction(lamp);
            }
            "ambiguous" => e.ambiguous = true,
            "unsupported" => d.landing = None,
            "stale" => e.age = 0.2,
            "rush" => d.rush = true,
            "hook" => scene.add_prediction(mark(HOOK, 400, 411, 289)),
            "no pose" => history[1].feet = None,
            "disabled" => e.policy.rescue = false,
            "no health" => scene.hp = 0,
            _ => {}
        }
        e.learned = Some(f);
        let t = fit.0.seconds - 96. / 860.;
        let g = rescue(
            &scene,
            &history,
            d,
            860.,
            t,
            (case != "short").then_some(fit),
        );
        d.comparison.gap = g;
        let reference = Reference {
            aligned: false,
            advance: false,
            closing: false,
            marker: false,
        };
        let result = rank::choose(&scene, &mut d, Action::Transfer, t, reference);
        assert_eq!(
            result,
            (case == "rescue").then_some("marginal-transfer"),
            "{case} {g:?}"
        );
        if case == "rescue" {
            assert!(g.wait.possible > 0. && g.now.possible > 0.5);
            assert_eq!(g.now.core, 0.);
            assert_eq!(d.comparison.rank.wait, g.marginal_limit.unwrap());
            assert!(d.comparison.rank.ranked);
        }
    }
}
