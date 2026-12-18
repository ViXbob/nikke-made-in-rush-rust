use super::*;

#[test]
fn robust_fit_ignores_an_outlier_and_rejects_no_speed_variation() -> Result<()> {
    let points = [(1., 5.), (2., 8.), (3., 11.), (4., 14.), (5., -500.)];
    assert_eq!(line(&points, 0.5)?, [2., 3.]);
    assert!(line(&[(1., 2.), (1., 4.)], 0.01).is_err());
    Ok(())
}
