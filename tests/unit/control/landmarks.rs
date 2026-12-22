use super::*;
use crate::{
    control::{Controller, Policy, learning::Online},
    model::{Mode, ModelSnapshot},
    vision::{
        Mark,
        kind::{FLOOR, GAP, LASER},
    },
};

fn sample(t: f64, x: i32, cross: i32) -> (Scene, Decision) {
    let point = |kind, cx, cy| Mark {
        kind,
        left: cx - 4,
        right: cx + 4,
        top: cy - 4,
        bottom: cy + 4,
        quality: 100,
    };
    let scene = Scene::fixture(&[
        Mark {
            kind: GAP,
            left: 210,
            right: 750,
            top: 582,
            bottom: 600,
            quality: 100,
        },
        point(ANCHOR, x, 287),
        point(HEALING, 286, cross - 22),
    ]);
    let mut model = ModelSnapshot::builtin().unwrap();
    model.enable_collection().unwrap();
    let mut d = Controller::new(Policy::predictive(true)).step(&scene, 0, 0, true);
    d.frame.t = t;
    d.frame.anchor = Some(x);
    d.frame.healing_y = Some(cross);
    d.frame.face = None;
    d.frame.feet = None;
    d.anchor = Some(x);
    d.landing = Some((510, false));
    d.evidence.target = Some(227);
    d.evidence.target_samples = 6;
    d.evidence.progress = Some(2);
    d.evidence.sigma = 1.;
    d.evidence.ambiguous = false;
    let mut m = Online::new(model.into(), Mode::Frozen).observe(d.frame, &d.evidence, false);
    m.speed = 870.;
    d.evidence.learned = Some(m);
    (scene, d)
}

#[test]
fn apex_requires_recent_rise_and_both_speed_endpoints() {
    let (_, d) = sample(0.62, 587, 246);
    let m = d.evidence.learned.unwrap();
    let mut phase = Phase {
        origin: Some(450),
        last: None,
        pixels: 129,
        ticks: 9,
    };
    let first = (0.551733, 256);
    let prior = (0.586263, 247);
    let now = (0.620106, 246);
    assert!(phase.supports(m, 0., first, prior, now));
    assert!(!phase.supports(m, 0., first, prior, (now.0, 248)));
    assert!(!phase.supports(m, 0., (0.4, 256), prior, now));
    assert!(!phase.supports(m, 0., first, prior, (now.0, 180)));
    phase.pixels = 103;
    assert!(!phase.supports(m, 0., first, prior, now));
    phase.ticks = 0;
    assert!(!phase.supports(m, 0., first, prior, now));
}

#[test]
fn mixed_pose_retains_distinct_marker_descent_and_requires_a_gap() {
    let mut h = History::default();
    for (t, x, y) in [
        (0., 644, 299),
        (0.014, 644, 299),
        (0.035, 616, 326),
        (0.046, 616, 326),
    ] {
        let (scene, mut d) = sample(t, x, y);
        if t == 0.014 || t == 0.046 {
            d.evidence.progress = Some(0);
        }
        h.observe(&scene, &d);
    }
    let (scene, mut d) = sample(0.066, 587, 357);
    d.frame.face = Some((274, 378));
    h.observe(&scene, &d);
    assert!(h.marker_descent(&scene, &d));
    assert_eq!(
        h.markers.0.map(|f| f.healing_y),
        [Some(299), Some(326), Some(357)]
    );
    let pose = h.partial(&scene, &d, &[Frame::default(); 3]).unwrap();
    assert_eq!(pose.face, 378);
    assert_eq!(pose.feet, 405);
    assert_eq!(pose.rate, 15.5);
    assert!(pose.alternates().all(|p| p.unwrap().face == 378));
    assert!(d.frame.feet.is_none());
    let floor = Mark {
        kind: FLOOR,
        left: 209,
        right: 751,
        top: 582,
        bottom: 600,
        quality: 100,
    };
    assert!(!h.marker_descent(
        &Scene::fixture(&[
            floor,
            Mark {
                kind: LASER,
                ..floor
            }
        ]),
        &d
    ));
    d.evidence.target = Some(228);
    h.observe(&scene, &d);
    assert!(!h.marker_descent(&scene, &d));
    assert!(h.partial(&scene, &d, &[Frame::default(); 3]).is_none());
}

#[test]
fn partial_pose_envelope_never_changes_a_measured_foot() {
    let (_, mut d) = sample(0.066, 587, 357);
    let marker = physics::descent::Partial::healing(d.frame, 15.5).unwrap();
    assert_eq!(marker.alternates().count(), 8);
    d.frame.feet = Some((288, 391));
    let partial = physics::descent::Partial::healing(d.frame, 15.5).unwrap();
    assert_eq!(partial.alternates().count(), 2);
    assert!(partial.alternates().all(|r| r.unwrap().feet == 391));
    assert!(physics::descent::Partial::healing(d.frame, -1.).is_none());
}
