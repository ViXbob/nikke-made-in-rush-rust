use super::super::reference::*;
use super::*;
use std::path::Path;

#[test]
#[ignore = "replays both complete local recordings on CUDA"]
fn recorded_physics() -> Result<()> {
    let runs = [
        observations::read(Path::new("recordings/real-01.rush"))?,
        observations::read(Path::new("recordings/real-02.rush"))?,
    ];
    let mut errors = Validation::default();
    for (i, test) in runs.iter().enumerate() {
        let fitted = fit(&[&runs[1 - i]])?;
        evaluate(
            &fitted,
            test,
            i + 1,
            std::io::sink(),
            std::io::sink(),
            &mut errors,
        )?;
    }
    let m = fit(&[&runs[0], &runs[1]])?;
    for (actual, expected) in [
        (m.floor_y, CALIBRATED.floor_y),
        (m.delay, CALIBRATED.delay),
        (m.jump_time, CALIBRATED.jump_time),
        (m.gravity, CALIBRATED.gravity),
        (m.swing_tail, CALIBRATED.swing_tail),
        (m.swing_x, CALIBRATED.swing_x),
    ]
    .into_iter()
    .chain(
        m.swing
            .into_iter()
            .flatten()
            .zip(CALIBRATED.swing.into_iter().flatten()),
    ) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "{actual} differs from profile {expected}"
        );
    }
    assert_eq!(
        (errors.jumps.seconds.len(), errors.grapples.seconds.len()),
        (28, 61)
    );
    assert_eq!(
        (errors.jumps.travel.len(), errors.grapples.travel.len()),
        (19, 43)
    );
    let cadence = report_runs(&runs)?;
    assert_eq!(errors.jumps.margin(cadence)?, JUMP_MARGIN);
    assert_eq!(errors.grapples.margin(cadence)?, SWING_MARGIN);
    assert!(quantile(errors.jumps.travel, 0.95).unwrap() < 12.);
    assert!(quantile(errors.grapples.travel, 0.95).unwrap() < 25.);
    let edge = &runs[1].frames[3376];
    assert!(edge.grounded() && edge.support.unwrap().0 == 281);
    assert_eq!(runs[1].frames[4428].laser_top, Some(553));
    let hook = runs[1].trials.iter().find(|e| e.index == 4912).unwrap();
    assert!(hook.chain);
    assert_eq!(hook.start, Some(4919));
    Ok(())
}
