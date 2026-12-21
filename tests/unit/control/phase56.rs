use super::*;
use crate::model::{Mode, ModelSnapshot};
use std::sync::Arc;

#[path = "handoff.rs"]
mod handoff;

fn trained(f: Frame) -> learning::Forecast {
    let mut online =
        learning::Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Online);
    online.observe(f, &belief::Estimate::default(), false)
}

#[test]
fn a_supported_delay_can_veto_an_ordinary_shot_but_cannot_spend_a_last_rescue() {
    let s = Scene::fixture(&[mark(GAP, 210, 750, 591), mark(ANCHOR, 585, 595, 287)]);
    let mut d = Controller::new(Policy::predictive(true)).step(&s, 0, 0, true);
    d.frame.motion.speed = Some(800.);
    d.anchor = Some(590);
    d.evidence.target = Some(3);
    d.evidence.ambiguous = false;
    d.evidence.progress = Some(1);
    d.evidence.sigma = 1.;
    d.evidence.learned = Some(trained(d.frame));
    d.comparison.gap.coast = route::Coast::FatalGap;
    d.comparison.gap.now.core = 0.15;
    d.comparison.gap.now.possible = 0.3;
    d.comparison.gap.wait.core = 0.9;
    d.comparison.gap.wait.possible = 1.;
    let prior = planner::rank::Reference {
        aligned: true,
        closing: false,
        advance: false,
        marker: false,
    };
    assert_eq!(
        planner::rank::choose(&s, &mut d, Action::Transfer, 0.85, prior),
        None
    );
    assert_eq!(d.comparison.rank.choice, "prefer-wait");
    d.comparison.gap.wait = Default::default();
    assert!(planner::rank::choose(&s, &mut d, Action::Transfer, 0.85, prior).is_some());
    assert_eq!(d.comparison.rank.choice, "last-resort-transfer");
    d.evidence.ambiguous = true;
    assert!(planner::rank::choose(&s, &mut d, Action::Transfer, 0.85, prior).is_none());
}

#[test]
fn repeat_budget_uses_the_last_distinct_measurement_and_yields_to_detachment() {
    let scene = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    let mut flight = Flight {
        held: Some((Action::Grapple, 0.9)),
        ..Default::default()
    };
    let frame = |t, x| {
        let mut f = Frame {
            t,
            active: true,
            hook: Some((x, 288)),
            anchor: Some(x + 55),
            ..Frame::default()
        };
        f.motion.speed = Some(720.);
        f
    };
    flight.latch(frame(1., 408), false);
    let mut recent = [frame(1.10, 340), frame(1.12, 316), frame(1.137101, 316)];
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame = recent[2];
    let m = trained(d.frame);
    d.evidence.learned = Some(m);
    d.evidence.support.hook_age = 0.017101;
    assert_eq!(
        flight
            .reconcile(&scene, &recent, d, Default::default())
            .unwrap()
            .action,
        Action::Hold
    );
    let late = (m.repeat_us + 1) as f64 * 1e-6;
    recent[2].t = recent[1].t + late;
    d.frame = recent[2];
    d.evidence.support.hook_age = late;
    assert!(
        flight
            .reconcile(&scene, &recent, d, Default::default())
            .is_none()
    );
    d.evidence.support.hook = belief::Visibility::Contradiction;
    assert_eq!(
        flight
            .reconcile(&scene, &recent, d, Default::default())
            .unwrap()
            .action,
        Action::Release
    );
}

#[test]
fn side_contact_needs_coherent_measured_motion_and_one_lamp() {
    let lamp = mark(ANCHOR, 461, 472, 287);
    let hook = mark(HOOK, 533, 568, 289);
    let recent = [
        (0.090, 500, 531, 304),
        (0.115, 484, 566, 288),
        (0.137, 466, 550, 289),
    ]
    .map(|(t, x, h, y)| Frame {
        t,
        active: true,
        anchor: Some(x),
        hook: Some((h, y)),
        ..Frame::default()
    });
    for case in [
        "moving",
        "stale",
        "unrelated",
        "different-row",
        "fly-by",
        "ambiguous",
        "no hook",
        "two lamps",
        "unowned",
    ] {
        let mut f = Flight {
            held: Some((Action::Transfer, 0.)),
            airborne: true,
            ..Default::default()
        };
        f.evidence.learned = Some(trained(recent[2]));
        let mut marks = vec![lamp, hook];
        let mut samples = recent;
        samples[1].face = Some((277, 540));
        samples[1].feet = Some((277, 591));
        match case {
            "stale" => samples[2].t = 0.3,
            "unrelated" => samples[1].anchor = Some(414),
            "different-row" => samples[1].hook = Some((566, 238)),
            "fly-by" => samples[1].hook = Some((518, 289)),
            "ambiguous" => f.evidence.ambiguous = true,
            "no hook" => {
                marks.pop();
            }
            "two lamps" => marks.push(mark(ANCHOR, 528, 539, 287)),
            "unowned" => f.held = None,
            _ => {}
        }
        assert_eq!(
            f.pending_shot(&Scene::fixture(&marks), &samples),
            (case == "moving").then_some(Pending::Hold("settling-hook")),
            "{case}"
        );
        assert!(f.swing.is_none());
    }
}

#[test]
fn descent_requires_support_and_consistent_measured_travel() {
    let frames = [(0., 655, 409), (0.02, 639, 429), (0.04, 623, 450)].map(|(t, x, h)| {
        let mut f = Frame {
            t,
            active: true,
            anchor: Some(x),
            feet: Some((288, h)),
            face: Some((280, h - 35)),
            ..Frame::default()
        };
        f.motion.speed = Some(933.);
        f
    });
    let m = trained(frames[2]);
    let (x, pad, t) = physics::descent::landing(&frames, m).unwrap();
    assert!(x > physics::ROOT_X && pad > 0 && t > 0.);
    let mut bad = frames;
    bad[1].anchor = None;
    assert!(physics::descent::landing(&bad, m).is_none());
    assert!(
        physics::descent::landing(
            &frames,
            learning::Forecast {
                fast_supported: false,
                ..m
            }
        )
        .is_none()
    );
    assert!(
        physics::descent::landing(
            &frames,
            learning::Forecast {
                speed: m.profile.max_descent_speed + 1.,
                ..m
            }
        )
        .is_none()
    );
}

#[test]
fn high_speed_descent_can_replace_a_fit_from_an_earlier_speed() {
    let frames = [
        (0., 689, 350, 381),
        (0.019, 672, 368, 404),
        (0.049, 640, 398, 442),
    ]
    .map(|(t, x, y, foot)| {
        let mut f = Frame {
            t,
            active: true,
            face: Some((268, y)),
            feet: Some((271, foot)),
            anchor: Some(x),
            ..Default::default()
        };
        f.motion.speed = Some(1009.);
        f
    });
    let gap = mark(GAP, 210, 750, 591);
    let lamp = mark(ANCHOR, 635, 646, 287);
    let scene = Scene::fixture(&[gap, lamp]);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame = frames[2];
    d.anchor = Some(640);
    d.landing = Some((429, false));
    d.evidence.target = Some(1);
    d.evidence.target_samples = 5;
    d.evidence.progress = Some(2);
    d.evidence.age = 0.;
    d.evidence.modes = [0., 0., 0., 1.];
    let mut m = trained(frames[2]);
    m.speed = 1002.53;
    m.noise = 0.69;
    d.evidence.learned = Some(m);
    let (curve, margin) = physics::trajectory(950., Some(455)).unwrap();
    let assess = |s: &Scene, d: Decision| {
        planner::window::rescue(
            s,
            &frames,
            d,
            1009.,
            curve.seconds - 0.14,
            Some((curve, margin)),
            false,
        )
    };
    let g = assess(&scene, d);
    assert!(
        g.short && g.coast == route::Coast::FatalGap && g.now.possible > 0.,
        "{g:?}"
    );
    let floor = Scene::fixture(&[gap, lamp, mark(FLOOR, 400, 550, 591)]);
    assert!(!assess(&floor, d).fire);
    d.evidence.learned.as_mut().unwrap().fast_supported = false;
    let unsupported = assess(&scene, d);
    assert!(!unsupported.fire && unsupported.reason == "unsupported-speed");
}

#[test]
fn rush_entry_shortens_a_frozen_hold_on_the_same_callback() {
    let mut flight = Flight {
        held: Some((Action::Transfer, 0.)),
        ..Default::default()
    };
    let scene = Scene::fixture(&[mark(GAP, 209, 750, 591)]);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame.t = 0.1;
    d.frame.hook = Some((420, 288));
    d.frame.motion.speed = Some(750.);
    d.evidence.learned = Some(trained(d.frame));
    flight.latch(d.frame, false);
    flight.freeze_release(&d);
    assert!(flight.deadline(&d).unwrap() > 0.5);
    d.frame.t = 0.5;
    d.rush = true;
    d.evidence.support.hook = belief::Visibility::Measured;
    let up = flight
        .reconcile(&scene, &[d.frame; 3], d, Default::default())
        .unwrap();
    assert_eq!(up.action, Action::Release);
    assert!(flight.held.is_none());
    assert_eq!(flight.trace().release_by, Some(0.455));
}

#[test]
fn released_healing_bridge_cannot_refresh_itself_or_press_a_key() {
    let scene = Scene::fixture(&[mark(GAP, 210, 750, 591)]);
    for case in [
        "missing",
        "reacquired",
        "late",
        "no pickup",
        "unrelated",
        "hook",
        "unreleased",
        "occupied",
    ] {
        let mut flight = Flight {
            held: Some((Action::Grapple, 0.)),
            ..Default::default()
        };
        let mut latch = Frame {
            t: 0.12,
            hook: Some((437, 289)),
            ..Frame::default()
        };
        latch.motion.speed = Some(855.);
        flight.latch(latch, false);
        flight.swing.as_mut().unwrap().hook_at_edge = true;
        flight.held = None;
        flight.released = Some(0.58);
        let last = Frame {
            active: true,
            t: 0.64,
            face: Some((287, 244)),
            feet: Some((287, 267)),
            ..Frame::default()
        };
        let mut f = Frame {
            t: 0.657,
            feet: None,
            face: None,
            ..last
        };
        f.motion.speed = Some(855.);
        let mut d = Controller::default().step(&scene, 0, 0, true);
        d.evidence.learned = Some(trained(f));
        d.evidence.recent_heal = true;
        match case {
            "reacquired" => {
                f.healing_y = Some(279);
                f.t = 0.672;
            }
            "late" => f.t += 0.050,
            "no pickup" => d.evidence.recent_heal = false,
            "unrelated" => f.healing_y = Some(499),
            "hook" => f.hook = Some((380, 289)),
            "unreleased" => flight.released = None,
            "occupied" => flight.attempted = true,
            _ => {}
        }
        d.frame = f;
        let result = flight.coast_hidden(
            &scene,
            &[last, last, f],
            d,
            history::Estimate {
                feet: Some(263),
                ..Default::default()
            },
        );
        assert_eq!(
            result.map(|x| (x.action, x.reason)),
            matches!(case, "missing" | "reacquired").then_some((Action::Wait, "coast")),
            "{case}"
        );
        assert!(flight.held.is_none());
        assert_eq!(
            flight.swing.as_ref().unwrap().following_heal,
            case == "reacquired"
        );
    }
}
