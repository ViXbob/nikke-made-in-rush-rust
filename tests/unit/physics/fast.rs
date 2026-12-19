use super::*;

#[test]
fn interpolated_offsets_respect_endpoints() {
    let values = std::array::from_fn(|i| i as i16);
    assert_eq!(interpolate(values, -1.), 0.);
    assert_eq!(interpolate(values, 1.5), 8.);
    assert_eq!(interpolate(values, 0.5625), 4.5);
}

fn flight(i: usize) -> Landing {
    let mut p = Landing {
        session: 29,
        run: 1 + (i % 2) as u32,
        frame: i,
        speed: 980. + i as f64,
        hook: 360 + i as i32,
        release: 0.525,
        samples: Vec::new(),
        duration: 0.,
    };
    let basis = p.baseline();
    p.duration = basis.seconds + 0.01;
    p.samples = (0..=64)
        .map(|i| {
            let f = f64::from(i) / 64.;
            (
                f * p.duration,
                basis.feet_y(f * basis.seconds) + f64::from(i % 64 > 0) * 8.,
            )
        })
        .collect();
    p
}

#[test]
fn full_high_speed_fit_uses_only_supported_releases_and_requires_replication() {
    let data: Vec<_> = (0..12).map(flight).collect();
    let train = data.iter().collect::<Vec<_>>();
    let dev = vec![&data[1], &data[2]];
    let fit = SwingFit::fit(&train, &dev).unwrap();
    let (p, margin) = fit
        .predict(data[1].speed, data[1].hook, data[1].release)
        .unwrap();
    assert!(p.fast());
    assert!((p.seconds - data[1].duration).abs() < 1e-9);
    assert!((p.feet_y(0.5 * p.seconds) - data[1].samples[32].1).abs() < 1e-9);
    assert!(margin >= 1. / 60.);
    for (speed, x, release) in [
        (977., 365, 0.525),
        (995., 365, 0.525),
        (980., 379, 0.525),
        (981., 365, 0.4),
        (f64::NAN, 365, 0.525),
    ] {
        assert!(fit.predict(speed, x, release).is_none());
    }
    assert!(SwingFit::fit(&train, &dev[..1]).is_none());
    let mut late = flight(1);
    late.duration += 0.15;
    assert!(SwingFit::fit(&train, &[&late, &data[2]]).is_none());
    assert!(
        SwingFit {
            max_speed: f64::INFINITY,
            ..fit
        }
        .validate()
        .is_err()
    );
    assert!(
        SwingFit {
            feet_shift_px: [i16::MIN; KNOTS],
            ..fit
        }
        .validate()
        .is_err()
    );
}
