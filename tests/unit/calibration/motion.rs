use super::*;
fn shot(weight: f64, outcome: Outcome) -> Shot {
    Shot {
        session: 28,
        run: 1,
        frame: 2,
        transfer: false,
        outcome,
        weight,
        confirmation: outcome == Outcome::Hit,
    }
}
#[test]
fn survey_weights_and_censoring_are_independent_of_latch() {
    let a = [
        shot(20., Outcome::Hit),
        shot(20., Outcome::Hit),
        shot(1., Outcome::Miss),
    ];
    let p = prior(a.iter()).unwrap();
    assert!(p.mean > 2. / 3. && p.lower < p.mean && p.upper > p.mean);
    assert_eq!(
        prior(a.iter().chain([shot(999., Outcome::Interrupted)].iter())),
        Some(p)
    );
    let censored = prior(a.iter().chain([shot(5., Outcome::Ambiguous)].iter())).unwrap();
    assert!(censored.lower < p.lower);
    assert!(
        prior(
            [
                shot(10., Outcome::Interrupted),
                shot(1., Outcome::Ambiguous)
            ]
            .iter()
        )
        .is_none()
    );
}
