use super::super::super::tests::released_swing;
use super::super::{HOLD, horizon};
use super::*;

#[test]
fn decide_after_observing_pose_without_knowing_the_next_residual() {
    let (window, m) = fixture(HOLD + 2. * TICK + 0.012);
    let a = 35. / 52.;
    // On the first observation the high reward is worth taking.
    // The other two states should wait. A fresh independent draw
    // has mean 300, even in the state where 900 will be available.
    let value = solve_paths(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |world, _, _| {
            if world == 1 {
                [400., 0., 0.]
            } else {
                [900., 0., 0.]
            }
        },
        |_, _| [1. / 3.; 3],
    );
    assert!((value.points - a * (400. + 2. * a * 300.) / 3.).abs() < 1e-8);
    // Only one of the three last states pays enough to press.
    assert!((value.press - a * (1. + 2. * a / 3.) / 3.).abs() < 1e-8);
}

#[test]
fn constant_pose_values_reduce_to_the_single_path_result() {
    let (window, m) = fixture(0.245);
    let reward = |world: usize| if world == 3 { 620. } else { 100. };
    let plain = solve(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |world, _, _| reward(world),
    );
    let mixed = solve_paths(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |world, _, _| [reward(world); 3],
        trajectory::transition,
    );
    assert!((plain.points - mixed.points).abs() < 1e-8);
    assert!((plain.press - mixed.press).abs() < 1e-8);
}

fn fixture(earliest: f64) -> (Window, Forecast) {
    let (_, d) = released_swing();
    let mut m = d.evidence.learned.unwrap();
    m.cadence = [0., 1., 0., 0.];
    m.after_step = [m.cadence; 2];
    let window = Window {
        motion: None,
        earliest,
        adaptive: false,
        recent_heal: true,
        drop_px: None,
    };
    (window, m)
}

#[test]
fn waits_through_an_unprofitable_intermediate_frame() {
    // Three callbacks fit with up to 5 ms excess each, but a fourth
    // cannot arrive before the last full-length cast.
    let (window, m) = fixture(HOLD + 3. * TICK + 0.0165);
    let a: f64 = 35. / 52.;
    let result = solve(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |step, ticks, _| {
            assert_eq!(ticks, TICKS);
            match step {
                1 => 100.,
                2 => 0.,
                3 => 1000.,
                _ => panic!("past deadline"),
            }
        },
    );
    assert!((result.points - 1000. * a.powi(3)).abs() < 1e-8);
    assert!((result.press - a.powi(3)).abs() < 1e-8);
    assert!(result.points > 100.);
}

#[test]
fn stops_once_and_never_sums_future_shots() {
    let (window, m) = fixture(0.24);
    let result = solve(&window, &m, |t| horizon(t, false), |_| 300., |_, _, _| 200.);
    assert!((result.points - 200. * 35. / 52.).abs() < 1e-8);
    assert!((result.press - 35. / 52.).abs() < 1e-8);
}

#[test]
fn uses_last_advance_for_successor_cadence_and_response() {
    let (window, mut m) = fixture(HOLD + 3. * TICK + 0.01);
    m.cadence = [0., 0., 1., 0.];
    m.after_step[0] = [0., 0., 0., 1.];
    m.after_step[1] = [0., 1., 0., 0.];
    let result = solve(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |step, _, last| {
            if step == 3 && last == 0 { 1000. } else { 0. }
        },
    );
    assert!((result.points - 1000. * (35_f64 / 52.).powi(2)).abs() < 1e-8);
}

#[test]
fn repeat_spends_time_but_does_not_move_items_or_renormalize() {
    let (window, mut m) = fixture(HOLD + 0.022814);
    m.cadence = [1., 0., 0., 0.];
    m.after_repeat = [0.5, 0.5, 0., 0.];
    let result = solve(
        &window,
        &m,
        |t| horizon(t, false),
        |_| 300.,
        |world, _, _| {
            assert_eq!(world, 1);
            500.
        },
    );
    // The fastest repeat consumes 22.815 ms. Check one microsecond either side.
    assert_eq!(result.points, 0.);
    let later = Window {
        earliest: HOLD + 0.022816,
        ..window
    };
    let result = solve(&later, &m, |t| horizon(t, false), |_| 300., |_, _, _| 500.);
    assert!((result.press - 0.5 * (35. / 52.) / 5.).abs() < 1e-8);
}

#[test]
fn exhausted_budget_invalid_pose_and_below_stake_return_zero() {
    for (time, face, price) in [(HOLD, 300., 500.), (0.3, f64::NAN, 500.), (0.3, 300., 49.)] {
        let (window, m) = fixture(time);
        let result = solve(
            &window,
            &m,
            |t| horizon(t, false),
            |_| face,
            |_, _, _| price,
        );
        assert_eq!(result.points, 0.);
        assert_eq!(result.press, 0.);
    }
}

#[test]
fn projected_height_has_no_execution_cutoff_in_the_current_model() {
    let (window, mut m) = fixture(0.24);
    for y in [222., 249.9, 420.1, 424.] {
        let forecast =
            |m: &Forecast| solve(&window, m, |t| horizon(t, false), |_| y, |_, _, _| 200.);
        m.schema = crate::model::STOPPING;
        assert_eq!(forecast(&m).points, 0.);
        m.schema = crate::model::FREE_HEIGHT;
        assert!(forecast(&m).points > 0.);
    }
}

#[test]
fn complete_outward_cast_survives_a_fractional_deadline() {
    // live-36 run 01, frame 2389. Even the 20.949 ms callback leaves
    // seven complete ticks. A whole-millisecond ceiling loses this branch.
    let (window, m) = fixture(0.138206);
    let result = solve(
        &window,
        &m,
        |t| horizon(t, true).filter(|&ticks| ticks >= 7),
        |_| 300.,
        |world, ticks, _| {
            assert_eq!((world, ticks), (1, 7));
            100.
        },
    );
    assert!((result.points - 100. * 35. / 52.).abs() < 1e-9);
}
