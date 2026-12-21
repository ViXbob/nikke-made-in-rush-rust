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

// Save one pre-press projection for offline inspection. The controller
// reads neither the saved values nor the later images used to date them.
thread_local! {
    static FORECAST:std::cell::RefCell<Option<Descent>>=const {std::cell::RefCell::new(None)};
    static PROJECTED: std::cell::RefCell<Option<Vec<Coverage>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn capture_projection(motion: &Descent, scores: &[Coverage]) {
    if !motion.measured {
        PROJECTED.with_borrow_mut(|slot| {
            if let Some(saved) = slot
                && saved.is_empty()
            {
                FORECAST.set(Some(motion.clone()));
                saved.extend_from_slice(scores);
            }
        });
    }
}

pub(crate) fn begin_window() {
    FORECAST.set(None);
    PROJECTED.set(Some(Vec::new()));
}

/// Reprice the pre-press branch at a particular world advance. Do not
/// use the recorded outbound hook or its effect on the player pose.
pub(crate) fn take_window(steps: &[usize]) -> anyhow::Result<Vec<(f64, f64, risk::Pair)>> {
    let scores = PROJECTED.take().unwrap();
    let descent = FORECAST
        .take()
        .ok_or_else(|| anyhow::anyhow!("missing projection"))?;
    let m = descent.learned.unwrap();
    let mut prev = 0;
    let mut result = Vec::new();
    for (i, &step) in steps.iter().enumerate() {
        let mut future = m;
        let mut opportunities = scores[step..].to_vec();
        if i > 0 {
            let delta = step - prev;
            future.cadence = if delta == 0 {
                m.after_repeat
            } else {
                m.after_step[usize::from(delta > 1)]
            };
            if delta > 1 {
                let v = &mut opportunities[0];
                v.shot = v.after_multiple.unwrap_or(v.shot);
            }
        }
        let p = risk::compare(&opportunities, future).unwrap();
        let face = descent.forecast(step);
        let feet = descent
            .projected(step, 0.)
            .map_or(descent.feet + face - descent.y, |p| p.feet);
        result.push((face, feet, p));
        prev = step;
    }
    Ok(result)
}

#[test]
#[ignore = "set RUSH_STRESS_MANIFEST to the complete import through live-42"]
fn wait_projection() -> anyhow::Result<()> {
    use crate::{calibration, control::learning::Player};
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        return Ok(());
    };
    let manifest = calibration::Manifest::read(std::path::Path::new(&path))?;
    let base = ModelSnapshot::builtin()?;
    for (session, frame, latch) in [(34, 10285, 10296), (38, 10989, 10999)] {
        let archive = manifest
            .archives
            .iter()
            .find(|a| a.id.session == session && a.id.run == 3)
            .ok_or_else(|| anyhow::anyhow!("missing live-{session} run 3"))?;
        let data = calibration::load(archive)?;
        let mut ctrl = Player::new(
            Policy::predictive(true),
            Some((Arc::new(base.clone()), Mode::Online)),
        )
        .active;
        for v in &data.inputs[..frame] {
            ctrl.step(&v.scene, v.capture, v.observed, v.focus);
        }
        let v = &data.inputs[frame];
        let mut old = ctrl.clone();
        Arc::make_mut(&mut old.online.as_mut().unwrap().base).schema = 13;
        let previous = old.step(&v.scene, v.capture, v.observed, v.focus);
        PROJECTED.set(Some(Vec::new()));
        let key = ctrl.step(&v.scene, v.capture, v.observed, v.focus);
        let scores = PROJECTED.take().unwrap();
        let m = key.evidence.learned.unwrap();
        let pair = key.comparison.gap.risk.unwrap();
        let before = previous.comparison.gap.risk.unwrap();
        assert_eq!(previous.action, Action::Wait);
        assert_eq!(key.action, Action::Transfer);
        assert_eq!(pair.now.loss, before.now.loss);
        assert!(pair.wait.unspent > pair.now.loss);
        assert!(pair.wait.loss >= pair.wait.unspent);
        assert_eq!(risk::compare(&scores, m).unwrap().wait.loss, pair.wait.loss);
        // Emit all projected delays for each advance class before seeing
        // another observation. The report only joins by world step.
        for i in 0..scores.len() {
            for class in 0..=usize::from(i > 1) {
                let mut future = m;
                let mut branch = scores[i..].to_vec();
                if i > 0 {
                    future.cadence = m.after_step[class];
                }
                if class == 1 {
                    branch[0].shot = branch[0].after_multiple.unwrap();
                }
                let p = risk::compare(&branch, future).unwrap();
                println!(
                    "WAIT_TRACE,{session},{frame},{i},{class},{:?},{},{},{},{},{},{},{}",
                    scores[i].opportunity,
                    p.now.loss,
                    p.now.lower,
                    p.now.upper,
                    p.wait.loss,
                    p.wait.lower,
                    p.wait.upper,
                    p.wait.unspent
                );
            }
        }
        for (i, obs) in data
            .inputs
            .iter()
            .enumerate()
            .take(latch + 1)
            .skip(frame + 1)
        {
            let held = ctrl.step(&obs.scene, obs.capture, obs.observed, obs.focus);
            assert_eq!(held.action, Action::Hold, "live-{session} frame {i}");
            if i == latch {
                assert!(held.evidence.latch);
            }
        }
    }
    Ok(())
}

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
fn only_a_lone_unassociated_launch_mark_can_leave_a_transfer_eligible() {
    use crate::control::belief::Hook;
    // Live-36/2 5130. Frozen is still deciding, while the policy that
    // recorded the image had already launched one observation earlier.
    let lamp = mark(ANCHOR, 584, 595, 287);
    let raw = mark(HOOK, 346, 381, 363);
    let scene = Scene::fixture(&[lamp, raw]);
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame = Frame {
        t: 0.72,
        face: Some((305, 411)),
        feet: Some((296, 446)),
        anchor: Some(589),
        active: true,
        ..Frame::default()
    };
    d.anchor = d.frame.anchor;
    let mut online = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Frozen);
    d.evidence.learned = Some(online.observe(d.frame, &d.evidence, false));
    d.evidence.hook = Hook::Gone;
    d.evidence.descending = true;
    d.evidence.target = Some(7);
    d.evidence.target_samples = 6;
    d.evidence.progress = Some(2);
    let veto = |s: &Scene, d: &Decision| rank::hook_conflict(s, d, Action::Transfer);
    assert!(!veto(&scene, &d));
    // Live-35 run 2, 8040. A rising pose contradicts an unused descent.
    let mut rising = d;
    rising.evidence.descending = false;
    assert!(veto(&scene, &rising));
    assert!(rank::hook_conflict(&scene, &d, Action::Grapple));
    for other in [
        mark(HOOK, 384, 419, 337),
        mark(HOOK, 346, 381, 289),
        mark(HOOK, 346, 381, 480),
        Mark { quality: 0, ..raw },
    ] {
        assert!(veto(&Scene::fixture(&[lamp, other]), &d));
        assert!(veto(&Scene::fixture(&[lamp, raw, other]), &d));
    }
    for stage in [Hook::Idle, Hook::Flying, Hook::Settling, Hook::Confirmed] {
        let mut current = d;
        current.evidence.hook = stage;
        assert!(veto(&scene, &current));
    }
    let mut current = d;
    current.frame.hook = Some(raw.center());
    assert!(veto(&scene, &current));
    let mut current = d;
    current.evidence.projectile = true;
    assert!(veto(&scene, &current));
    let mut current = d;
    current.evidence.progress = Some(0);
    assert!(veto(&scene, &current));
    let mut current = d;
    current.evidence.learned.as_mut().unwrap().schema = 5;
    assert!(veto(&scene, &current));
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
        "launch mark",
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
        e.descending = true;
        e.ambiguous = false;
        e.sigma = 1.2;
        let mut f = learner.observe(d.frame, e, false);
        f.speed = 865.45;
        f.noise = 0.4;
        match case {
            "launch mark" => {
                scene = Scene::fixture(&[gap, lamp, mark(HOOK, 346, 381, 363)]);
                e.hook = crate::control::belief::Hook::Gone;
            }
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
            false,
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
            matches!(case, "rescue" | "launch mark").then_some("marginal-transfer"),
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
