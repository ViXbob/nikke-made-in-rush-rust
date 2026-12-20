use super::*;

#[test]
fn coin_check_compares_adjacent_readings_only() {
    let mut silver = CounterCheck::default();
    for (a, b) in [
        (1319, 1319),
        (1328, 1320),
        (1321, 1321),
        (-1, -1),
        (7, 7),
        (8, 8),
        (-1, 9),
        (10, -1),
        (1, 1),
    ] {
        silver.observe(a, b);
    }
    assert_eq!(silver.readable_pairs, 3);
    assert_eq!(silver.changed_frames, 1);
    assert_eq!(silver.prior_missing, 2);
    assert_eq!(silver.revised_missing, 2);
    assert_eq!(silver.changed_visibility, 2);
    assert_eq!(silver.prior_decreases, 1);
    assert_eq!(silver.revised_decreases, 0);
}

#[test]
fn transfer_velocity_and_spread_use_the_same_supported_legs() {
    let legs = [(38., 27.), (38., 28.), (39., 29.), (75., 60.), (76., 58.)];
    let (rise, spread) = transfer_rise(&legs, 38., 1.).unwrap();
    assert_eq!((rise, spread), (28., 1.));
    assert!(transfer_rise(&legs, 10., 1.).is_err());
}

#[test]
fn one_bad_hud_reading_cannot_define_the_value_model() {
    let rows = (1..=8)
        .map(|k| {
            let x = f64::from(k);
            ResultCard {
                session: 1,
                run: k,
                features: [x, x * x, 1.],
                score: 100. * x + 50. * x * x + if k == 2 { 9000. } else { 5. },
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(payouts(&rows).unwrap(), [100., 50., 5.]);
    assert!(payouts(&rows[..2]).is_err());
}

#[test]
fn high_speed_coverage_counts_flights_and_their_worst_innovation() {
    let point = Contact {
        session: 30,
        run: 3,
        frame: 1,
        landing: 15,
        fast: true,
        feet: 408,
        ticks: 9.,
        speed: 980.,
    };
    let other = Contact {
        frame: 2,
        ticks: 4.,
        ..point
    };
    let third = Contact {
        session: 31,
        ..point
    };
    assert_eq!(
        flights(&[point, other, third], [9., 6., 3., 1.], 1., true),
        (2, 1)
    );
    assert_eq!(
        flights(&[point, third], [9., 6., 3., 1.], 1., false),
        (0, 0)
    );
}
