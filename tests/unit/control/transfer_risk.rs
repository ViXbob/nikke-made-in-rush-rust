use super::*;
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
