use super::*;
use crate::{model::ModelSnapshot, physics::projectile};

#[test]
fn paired_fit_separates_response_lag_and_descent() {
    let mut data = vec![];
    for face in [315., 340., 370., 400., 420.] {
        for descent in [13., 16., 20.] {
            for gap in [25., 35., 50.] {
                for lag in 1..=2 {
                    let pose = Pose {
                        face,
                        feet: face + gap,
                        descent,
                        lag,
                    };
                    let y = face - 55. + (lag - 1) as f64 * 18. + (gap - 35.) / 5.;
                    let rise = 27. - (face - 370.) / 20. + (descent - 16.) / 2.;
                    data.push((pose, y, rise));
                }
            }
        }
    }
    let [offset_coeff, rise_coeff] = coefficients(data.iter().copied()).unwrap();
    let mut fit = ModelSnapshot::builtin().unwrap().physics.launch.unwrap();
    fit.offset_coeff = offset_coeff;
    fit.rise_coeff = rise_coeff;
    fit.descent = [13., 20.];
    fit.rise = [15., 40.];
    for &(pose, y, rise) in &data {
        let predicted = fit.predict(pose);
        assert!((predicted.0 - y).abs() < 1e-8 && (predicted.1 - rise).abs() < 1e-8);
    }
    assert!(coefficients(data.iter().copied().filter(|(p, _, _)| p.lag == 1)).is_err());
}

#[test]
fn late_transfers_are_supported_without_inventing_a_latch() {
    let model = ModelSnapshot::builtin().unwrap().physics;
    let fit = model.launch.unwrap();
    assert_eq!((fit.through, fit.attempts), (42, 78));
    // Live-42/6 at 13018 and 13253. Check the first observed slot,
    // independently of the later snap and the action fallback.
    for (face, feet, lamp, y) in [(421., 449., 598, 382.), (419., 446., 604, 380.)] {
        let pose = Pose {
            face,
            feet,
            descent: 14.,
            lag: 1,
        };
        let (first, _) = fit.predict(pose);
        assert!((first - y).abs() < fit.error[fit.phase(face)]);
        assert!((first - y).abs() < (projectile::baseline(pose).0 - y).abs());
        let path = projectile::calibrated((lamp, 287), 960., pose, 1., 8., model, fit);
        assert!(!path.unsupported);
        let extrapolated = Pose {
            face: fit.face[1] + 1.,
            ..pose
        };
        assert!(
            projectile::calibrated((lamp, 287), 960., extrapolated, 1., 8., model, fit).unsupported
        );
    }
}
