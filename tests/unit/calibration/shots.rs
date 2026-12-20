use super::*;

#[test]
fn a_latent_delay_contributes_one_outcome_and_zero_weight_paths_have_no_effect() {
    let fixed = [true, false, true].map(|yes| Sample {
        paths: [[1., f64::from(yes)], [1., -100.]],
        mass: [1., 0.],
        yes,
    });
    let latent = [true, false, true].map(|yes| Sample {
        paths: [[1., f64::from(yes)]; 3],
        mass: [0.1, 0.7, 0.2],
        yes,
    });
    let a = regress(&fixed).unwrap();
    let b = regress(&latent).unwrap();
    assert!(a[1] > 0.);
    for (x, y) in a.into_iter().zip(b) {
        assert!((x - y).abs() < 1e-10);
    }
    assert!(regress(&fixed[..1]).is_err());
}
