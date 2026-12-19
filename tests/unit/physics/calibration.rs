//! Exact trajectories exercise the fitter independently of archived key events.
use super::*;
use observations::{Frame, Trial};

fn flight_set(start: f64) -> Run {
    let mut run = Run {
        frames: Vec::new(),
        trials: Vec::new(),
    };
    // Three isolated jumps, followed by five swings with independent
    // horizontal speeds and hook positions. Time is in seconds.
    for (n, (speed, hook)) in [
        (600, 0),
        (700, 0),
        (800, 0),
        (600, 380),
        (700, 480),
        (800, 360),
        (900, 470),
        (950, 390),
    ]
    .into_iter()
    .enumerate()
    {
        let index = run.frames.len();
        let down = start + n as f64 * 2.;
        let jump = hook == 0;
        let steps = if jump { 26 } else { 32 };
        let duration = if jump {
            0.52
        } else {
            0.6 + f64::from(hook - 200) / f64::from(speed)
        };
        for k in 0..=steps {
            let t = down + duration * f64::from(k) / f64::from(steps);
            // Gravity 5000 px/s² after a 20 ms delay. At each swing knot
            // the height is affine in hook X, including the final landing.
            let y = if jump {
                591 - (k - 1).max(0) * (26 - k)
            } else {
                591 - k * (32 - k) + if k == steps { 0 } else { (hook - 400) / 10 }
            };
            let mut frame = Frame {
                t,
                active: true,
                feet: Some((ROOT_X, y)),
                face: Some((ROOT_X, y - 45)),
                support: (k == steps).then_some((209, 751)),
                hook: (!jump && k == 0).then_some((hook, 288)),
                ..Default::default()
            };
            frame.motion.speed = Some(f64::from(speed));
            run.frames.push(frame);
        }
        run.trials.push(Trial {
            index,
            action: if jump { Action::Jump } else { Action::Grapple },
            down,
            hold: Some(0.1),
            latency: Some(0.02),
            start: Some(index),
            anchor: None,
            chain: false,
            landing: Some(run.frames.len() - 1),
            outcome: "landed",
        });
    }
    run
}

#[test]
fn fit_recovers_known_flights_and_validates_on_a_separate_clock() -> Result<()> {
    let training = flight_set(0.);
    let model = fit(&[&training])?;
    let close = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}")
    };
    close(model.floor_y, 591.);
    close(model.delay, 0.02);
    close(model.jump_time, 0.52);
    close(model.gravity, 5000.);
    close(model.swing_tail, 0.6);
    close(model.swing_x, 200.);
    for (i, [base, slope]) in model.swing.into_iter().enumerate() {
        let k = 2. * i as f64;
        close(base, 591. - k * (32. - k));
        close(slope, if i == 16 { 0. } else { 0.1 });
    }
    let mut errors = Validation::default();
    let mut csv = Vec::new();
    evaluate(
        &model,
        &flight_set(120.),
        2,
        &mut csv,
        std::io::sink(),
        &mut errors,
    )?;
    assert_eq!(String::from_utf8(csv)?.lines().count(), 8);
    assert_eq!(
        (errors.jumps.seconds.len(), errors.grapples.seconds.len()),
        (3, 5)
    );
    for e in [&errors.jumps, &errors.grapples] {
        assert!(e.seconds.iter().all(|x| *x < 1e-6));
        close(e.margin(0.025)?, 2. / 60.);
    }
    Ok(())
}
