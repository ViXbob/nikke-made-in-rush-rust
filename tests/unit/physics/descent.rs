use super::*;
use crate::{
    control::learning::Online,
    model::{Mode, ModelSnapshot},
};
use std::sync::Arc;

fn trajectory(x: i32, jitter: f64) -> ([Frame; 3], Forecast) {
    let frames = [
        (0., 650, 354, 1),
        (0.017, 637, 370, 1),
        (0.05 + jitter, 611, 402, 2),
    ]
    .map(|(dt, lamp, y, k)| {
        let mut f = Frame {
            t: 1. + dt,
            face: Some((x, y)),
            feet: Some((290, y + 40)),
            active: true,
            anchor: Some(lamp),
            ..Frame::default()
        };
        f.motion.speed = Some(780.);
        f.motion.step = Some(k * 13);
        f
    });
    let mut online = Online::new(Arc::new(ModelSnapshot::builtin().unwrap()), Mode::Frozen);
    let m = online.observe(frames[2], &Default::default(), false);
    (frames, m)
}

#[test]
fn paired_motion_survives_a_missed_apex_boundary_and_skipped_tick() {
    for x in [265, 266, 267, 302, 303, 304, 307, 308] {
        for dt in [-0.001, 0., 0.001] {
            let (q, m) = trajectory(x, dt);
            let rate = measure(&q, m, 5., None).unwrap();
            assert_eq!(rate.dy, 16.);
            assert!(!rate.curve && rate.uncertainty > 0.);
            let p = crate::physics::trajectory(780., Some(410)).unwrap().0;
            assert!(
                measure(&q, m, 5., Some((p, 0.8 * p.seconds)))
                    .unwrap()
                    .curve
            );
            assert!(measure(&q, m, 5., Some((p, 0.4 * p.seconds))).is_none());
        }
    }
}
#[test]
fn sparse_descent_needs_an_independent_curve_and_conflicting_steps_cannot_certify_it() {
    let (mut q, m) = trajectory(287, 0.);
    q[0] = Frame::default();
    let p = crate::physics::trajectory(780., Some(430)).unwrap().0;
    let fit = Some((p, 0.87 * p.seconds));
    assert!(measure(&q, m, 5., None).is_none());
    assert!(measure(&q, m, 5., fit).is_some());
    for k in 0..7 {
        let mut b = q;
        match k {
            0 => b[2].motion.step = Some(0),
            1 => b[2].anchor = Some(649),
            2 => b[2].t += 0.1,
            3 => b[2].face = Some((290, 355)),
            4 => b[2].feet = None,
            5 => b[2].motion.step = Some(38),
            _ => b[1].t = b[2].t,
        }
        assert!(measure(&b, m, 5., fit).is_none(), "{k}");
    }
}
