use super::*;

#[test]
fn partial_landmarks_widen_bounds_and_keep_the_nominal_estimate() {
    let outcome = |p| Outcome::paired(p, [p; 4], 0.);
    let mut pair = Pair {
        now: outcome(0.1),
        wait: outcome(0.7),
    };
    pair.enclose(Some(Pair {
        now: outcome(0.8),
        wait: outcome(0.2),
    }));
    assert_eq!((pair.now.loss, pair.wait.loss), (0.1, 0.7));
    assert_eq!((pair.now.lower, pair.now.upper), (0.1, 0.8));
    assert_eq!((pair.wait.lower, pair.wait.upper), (0.2, 0.7));
    assert_eq!(pair.fire(0., false), None);
    pair.enclose(None);
    assert_eq!((pair.now.lower, pair.wait.upper), (0., 1.));
}
use crate::control::visibility;

const PRIOR: Attachment = Attachment {
    lower: 0.7,
    mean: 0.8,
    upper: 0.9,
    reviewed: 20,
};

fn inner() -> Intercept {
    Intercept {
        hit: Hit::Core,
        swept_inner: true,
        ..Default::default()
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} vs {b}");
}

#[test]
fn compare_common_residuals_without_combining_incompatible_endpoints() {
    let now = Outcome::paired(0.3, [0.1, 0.2, 0.4, 0.5], 0.);
    let wait = Outcome::paired(0.4, [0.2, 0.3, 0.5, 0.6], 0.);
    assert!(now.upper > wait.lower);
    let pair = Pair { now, wait };
    assert_eq!(pair.fire(0.05, false), Some(true));
    assert_eq!(pair.fire(0.11, false), None);
    assert_eq!(
        Pair {
            now: wait,
            wait: now
        }
        .fire(0.05, false),
        Some(false)
    );
    let reversed = Outcome::paired(0.4, [0.6, 0.5, 0.3, 0.2], 0.);
    assert_eq!(
        Pair {
            now,
            wait: reversed
        }
        .fire(0., true),
        None
    );
    let mixed = Outcome::wait([0.5, 0.5, 0.], &[[wait; 2], [reversed; 2]]);
    close(mixed.lower, 0.4);
    close(mixed.upper, 0.4);
    close(
        Pair {
            now,
            wait: Outcome::EXPIRED,
        }
        .advantage()
        .unwrap()[0],
        0.5,
    );
}

#[test]
fn perturbations_preserve_delay_mass_and_exclude_fatal_continuations() {
    for row in [[0.7, 0.2, 0.1], [1., 0., 0.], [0., 0.9, 0.1]] {
        let limits = timing_limits(row, 260.);
        assert!(limits[0][0] <= row[0] && limits[1][0] >= row[0]);
        for weights in limits {
            close(weights.iter().sum(), 1.);
            assert!(weights.iter().all(|v| (0.0..=1.).contains(v)));
        }
    }
    let mut shot = Shot::default();
    shot.perturb([0.6, 0.7], [0.9, 0.7]);
    shot.perturb([0.4, 0.3], [0., 0.]);
    shot.predict(0.65, inner(), Some(Coast::Safe), 0.8);
    shot.predict(0.35, inner(), Some(Coast::FatalGap), 1.);
    let r = shot.evaluate(PRIOR);
    close(r.loss, 1. - 0.65 * 0.8);
    close(r.lower, 1. - 0.7 * 0.9);
    close(r.upper, 1. - 0.6 * 0.7);
}

#[test]
fn conditional_attachment_replaces_the_pooled_prior_and_keeps_fatal_landings() {
    let mut shot = Shot::default();
    shot.predict(0.4, inner(), Some(Coast::Safe), 0.75);
    shot.predict(0.5, inner(), Some(Coast::FatalGap), 0.95);
    shot.predict(0.1, Intercept::default(), None, 0.);
    let result = shot.evaluate(PRIOR);
    close(result.loss, 0.7);
    assert!(result.lower <= result.loss && result.loss <= result.upper);
}

#[test]
fn missing_the_lamp_and_dying_after_a_catch_both_cost_survival() {
    let mut shot = Shot::default();
    shot.observe(0.5, inner(), Some(Coast::Safe));
    shot.observe(0.25, inner(), Some(Coast::FatalGap));
    shot.observe(0.25, Intercept::default(), None);
    let r = shot.evaluate(PRIOR);
    // .25 geometric misses, .75 * .2 failed attachments and
    // .25 * .8 successful attachments with a fatal continuation.
    close(r.loss, 0.6);
    close(r.lower, 0.55);
    close(r.upper, 0.65);
    close(r.unknown, 0.);
}

#[test]
fn unknown_continuation_retains_an_imperfect_contact_forecast() {
    let mut shot = Shot::default();
    shot.observe(1., inner(), None);
    let r = shot.evaluate(PRIOR);
    close(r.loss, 0.2);
    close(r.unknown, 1.);
    close(r.risk().fatal, 0.1);
    close(r.risk().unresolved, 0.2);
    let mut weak = Shot::default();
    weak.observe(
        1.,
        Intercept {
            hit: Hit::Marginal,
            ..Default::default()
        },
        None,
    );
    let pair = Pair {
        now: weak.evaluate(PRIOR),
        wait: r,
    };
    assert_eq!(pair.fire(0., false), None);
    assert_eq!(pair.fire(0., true), Some(false));
}

#[test]
fn unmeasured_launch_height_is_not_evidence_of_certain_death() {
    let mut shot = Shot::default();
    shot.observe(
        1.,
        Intercept {
            unsupported: true,
            ..Default::default()
        },
        None,
    );
    let r = shot.evaluate(PRIOR);
    close(r.lower, 0.);
    close(r.upper, 1.);
}

#[test]
fn expiration_and_conditional_misses_are_counted_once() {
    let mut shot = Shot::default();
    shot.observe(1., inner(), None);
    let next = [[shot.evaluate(PRIOR); 2]];
    // A repeat followed by a one-step advance can still make the shot.
    let w = advances([0.2, 0.5, 0.3, 0.], [0.5, 0.25, 0.25, 0.]);
    close(Outcome::wait(w, &next).loss, 0.4 + 0.6 * 0.2);
    close(
        Outcome::wait(advances([1., 0., 0., 0.], [1., 0., 0., 0.]), &next).loss,
        1.,
    );
}

#[test]
fn wait_conditions_on_future_progress_and_never_reuses_the_current_clock() {
    let mut ctrl = visibility::online();
    let mut m =
        ctrl.online
            .as_mut()
            .unwrap()
            .observe(Default::default(), &Default::default(), false);
    m.cadence = [0., 0.6, 0.4, 0.];
    m.after_step = [[0., 0., 0., 1.]; 2];
    let mut scores = [Coverage::default(); 3];
    scores[0].shot.predict(1., inner(), None, 0.9);
    for score in &mut scores[1..] {
        score.shot.predict(1., inner(), None, 0.3);
        score
            .after_multiple
            .get_or_insert_default()
            .predict(1., inner(), None, 0.8);
    }
    let pair = compare(&scores, m).unwrap();
    close(pair.now.loss, 0.1);
    close(pair.wait.loss, 1. - (0.6 * 0.3 + 0.4 * 0.8));
}

#[test]
fn waiting_replans_after_measured_progress_without_choosing_a_response_lag() {
    let mut ctrl = visibility::online();
    let mut m =
        ctrl.online
            .as_mut()
            .unwrap()
            .observe(Default::default(), &Default::default(), false);
    m.profile.motion.as_mut().unwrap().catches[1] = Some(PRIOR);
    m.cadence = [0., 0.5, 0.5, 0.];
    m.after_step = [[0., 0., 1., 0.], [0., 1., 0., 0.]];
    let mut scores = [Coverage::default(); 4];
    scores[1].shot.observe(0.25, inner(), None);
    scores[2].shot.observe(0.75, inner(), None);
    scores[3].shot.observe(0.5, inner(), None);
    // At step 1 expect a double, so wait for step 3. At step 2 fire.
    let pair = compare(&scores, m).unwrap();
    close(pair.wait.loss, 1. - (0.5 * 0.5 + 0.5 * 0.75) * PRIOR.mean);
    close(pair.now.loss, 1.);
    assert_eq!(pair.fire(0., false), Some(false));
    close(compare(&scores[3..], m).unwrap().wait.loss, 1.);
}

#[test]
fn speculative_skip_requires_a_consistent_wait_advantage() {
    let pair = Pair {
        now: Outcome::paired(0.16, [0.08, 0.10, 0.14, 0.31], 0.),
        wait: Outcome::paired(0.066, [0.066; 4], 0.),
    };
    assert_eq!(pair.fire(0.06, false), None);
    assert_eq!(pair.fire(0.06, true), Some(false));
    assert_eq!(pair.fire(0.10, true), None);
    let mixed = Pair {
        wait: Outcome::paired(0.066, [0.09, 0.03, 0.07, 0.06], 0.),
        ..pair
    };
    assert_eq!(mixed.fire(0.06, true), None);
}

#[test]
fn repeats_must_leave_time_for_a_fresh_observation() {
    let mut ctrl = visibility::online();
    let mut m =
        ctrl.online
            .as_mut()
            .unwrap()
            .observe(Default::default(), &Default::default(), false);
    m.schema = 14;
    m.repeat_us = 20_000;
    m.interval_us = 20_000;
    m.after_repeat = [0.5, 0.25, 0.25, 0.];
    let row = [0.4, 0.5, 0.1, 0.];
    // At two ticks, only a direct advance can meet the budget.
    assert_eq!(timely_advances(row, &m, 2), [0.5, 0.1, 0.]);
    let one = timely_advances(row, &m, 3);
    close(one.iter().sum(), 0.8);
    let two = timely_advances(row, &m, 6);
    close(two.iter().sum(), 0.9);
    m.schema = 13;
    close(timely_advances(row, &m, 2).iter().sum(), 1.);
}

#[test]
fn wait_charges_unreachable_shots_and_keeps_later_executable_branches() {
    let mut ctrl = visibility::online();
    let mut m =
        ctrl.online
            .as_mut()
            .unwrap()
            .observe(Default::default(), &Default::default(), false);
    m.cadence = [0., 0.6, 0.4, 0.];
    m.after_step = [[0., 1., 0., 0.]; 2];
    let mut scores = [Coverage::default(); 3];
    for s in &mut scores {
        s.shot.predict(1., inner(), Some(Coast::Safe), 0.9);
        s.shot.perturb([1.; 2], [0.9; 2]);
    }
    for s in &mut scores[1..] {
        s.opportunity = Opportunity::Unavailable;
    }
    let pair = compare(&scores, m).unwrap();
    close(pair.now.loss, 0.1);
    close(pair.wait.loss, 1.);
    close(pair.wait.lower, 1.);
    close(pair.wait.unspent, 1.);

    // A skip past the only usable shot is fatal. On the other branch
    // the 10% miss rate applies only to the 60% that can press.
    scores[1].opportunity = Opportunity::Ready;
    let pair = compare(&scores, m).unwrap();
    close(pair.wait.unspent, 0.4);
    close(pair.wait.loss, 0.4 + 0.6 * 0.1);

    // A temporary block is not terminal if a later step can fire.
    scores[1].opportunity = Opportunity::Unavailable;
    scores[2].opportunity = Opportunity::Ready;
    let pair = compare(&scores, m).unwrap();
    close(pair.wait.unspent, 0.);
    close(pair.wait.loss, 0.1);

    // A rescue dependent on fresh evidence can widen the interval
    // without guaranteeing the shot to the nominal policy.
    scores[2].opportunity = Opportunity::Rescue;
    let pair = compare(&scores, m).unwrap();
    close(pair.wait.lower, 0.1);
    close(pair.wait.upper, 1.);
    close(pair.advantage().unwrap()[0], 0.);
    assert_eq!(pair.fire(0.01, false), None);
}

#[test]
fn bounded_regret_requires_material_expected_gain_and_limited_downside() {
    let now = Outcome::paired(0.46, [0.247, 0.30, 0.60, 0.688], 0.);
    let wait = Outcome::paired(0.246, [0.248, 0.21, 0.05, 0.01], 0.);
    let pair = Pair { now, wait };
    assert_eq!(pair.fire(0.03, false), None);
    assert_eq!(pair.bounded_regret(0.03), Some(false));
    assert_eq!(
        Pair {
            now: wait,
            wait: now
        }
        .bounded_regret(0.03),
        Some(true)
    );
    let unsafe_delay = Outcome::paired(0.20, [0.30, 0.21, 0.05, 0.01], 0.);
    assert_eq!(
        Pair {
            now,
            wait: unsafe_delay
        }
        .bounded_regret(0.03),
        None
    );
    assert_eq!(Pair { now, wait: now }.bounded_regret(0.03), None);
    assert_eq!(
        Pair {
            now,
            wait: Outcome::EXPIRED
        }
        .bounded_regret(0.03),
        Some(true)
    );
}
