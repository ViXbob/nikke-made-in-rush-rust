//! Exact paired action check on complete historical observations.
//! The recording cannot show a changed pickup total.
use super::{Action, Policy, learning::Player};
use crate::{
    calibration::{Manifest, load},
    model::{Mode, ModelSnapshot},
    vision::kind::*,
};
use anyhow::{Result, ensure};
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

// Only the offline trajectory audit needs the exact swing basis.
impl super::Controller {
    pub(crate) fn pickup_curve(&self) -> Option<(crate::physics::Prediction, f64)> {
        let swing = self.flight.swing.as_ref()?;
        Some((swing.prediction?.0, swing.fit_time))
    }
}

#[test]
#[ignore = "Set RUSH_COLLECTION_MANIFEST and RUSH_COLLECTION_OUT for live-23 through live-50"]
fn collection_history() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_COLLECTION_MANIFEST") else {
        return Ok(());
    };
    let manifest = Manifest::read(Path::new(&path))?;
    ensure!(
        manifest.archives.len() == 94
            && manifest.archives.iter().map(|a| a.frames).sum::<usize>() == 908855,
        "expected 94 complete attempts"
    );
    let dest = std::env::var_os("RUSH_COLLECTION_OUT").expect("output CSV");
    let mut w = BufWriter::new(crate::recording::create_output(Path::new(&dest))?);
    writeln!(
        w,
        "session,run,frame,observed_us,face_y,feet_y,landing_x,hp,fragments,speed,gold,silver,coin_points,prop_value,reward,wait,decision,heal_value,shield_value,magnet_value,fragment_value,magnet_coins,hp_value,shield_effect,extra_rush,wait_one,wait_probability,earliest_ms,hold_ticks,wait_expected,latched_us"
    )?;
    let base = Arc::new(ModelSnapshot::builtin()?);
    let mut next = if let Some(path) = std::env::var_os("RUSH_COLLECTION_PROFILE") {
        ModelSnapshot::parse(&std::fs::read(path)?)?
    } else {
        // This comparison isolates collection. Rush timing has its own
        // paired 97-run comparison, including intentional jump retimings.
        let mut collection = (*base).clone();
        collection.enable_collection()?;
        collection.handoff = None;
        collection.schema = crate::model::TIMED_COLLECTION;
        collection.physics.collection = Some(crate::physics::collection::Study::TIMED);
        collection.rush_entry = None;
        collection
    };
    next.enable_collection()?;
    let check_windows = next.physics.collection == Some(crate::physics::collection::Study::TIMED);
    // Each range starts at the recorded swing release and ends before
    // the first grounded pose. A proposed press alone is insufficient.
    let windows = [2304..2328, 2856..2882, 3173..3200, 3325..3351, 3573..3600];
    let mut completed = [false; 5];
    let next = Arc::new(next);
    let mut total = 0;
    let (mut jumps, mut shots, mut confirmed) = (0, 0, 0);
    for archive in &manifest.archives {
        let id = archive.id;
        let data = load(archive)?;
        let controller =
            |profile| Player::new(Policy::predictive(true), Some((profile, Mode::Online))).active;
        let mut old = controller(Arc::clone(&base));
        let mut new = controller(Arc::clone(&next));
        let mut pressed = None;
        let mut window = None;
        let mut pending = false;
        for (i, v) in data.inputs.iter().enumerate() {
            let a = old.step(&v.scene, v.capture, v.observed, v.focus);
            let b = new.step(&v.scene, v.capture, v.observed, v.focus);
            if a.action == Action::Jump {
                jumps += 1;
            } else if matches!(a.action, Action::Grapple | Action::Transfer) {
                shots += 1;
                pending = true;
            }
            if pending && a.evidence.latch {
                confirmed += 1;
                pending = false;
            }
            if a.action == Action::Release {
                pending = false;
            }
            if let Some(value) = b.comparison.collection {
                ensure!(value.coins >= 0. && value.props >= 0. && value.total().is_finite());
                ensure!((0. ..=1.).contains(&value.shield_effect));
                ensure!((0. ..=1.).contains(&value.extra_rush));
                ensure!((0. ..=1.).contains(&value.wait_probability));
                ensure!((3..=9).contains(&value.ticks));
                ensure!(value.ticks as f64 / 60. <= value.earliest);
                ensure!(value.wait == value.wait_one.min(value.wait_expected));
                ensure!(value.magnet_coins <= value.coins + 1e-8);
                ensure!(value.fire == (b.action == Action::Collect));
                writeln!(
                    w,
                    "{},{},{i},{},{},{},{},{},{},{:.4},{:.5},{:.5},{:.3},{:.3},{:.3},{:.3},{:?},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.6},{:.6},{:.3},{:.6},{:.3},{},{:.3},{}",
                    id.session,
                    id.run,
                    v.observed,
                    b.frame.face.unwrap().1,
                    b.frame.feet.unwrap().1,
                    b.landing.unwrap().0,
                    v.scene.hp,
                    v.scene.fragments,
                    b.evidence.learned.unwrap().speed,
                    value.gold,
                    value.silver,
                    value.coins,
                    value.props,
                    value.total(),
                    value.wait,
                    b.action,
                    value.heal,
                    value.shield,
                    value.magnet,
                    value.fragment,
                    value.magnet_coins,
                    value.hp_value,
                    value.shield_effect,
                    value.extra_rush,
                    value.wait_one,
                    value.wait_probability,
                    value.earliest * 1000.,
                    value.ticks,
                    value.wait_expected,
                    (b.flight.latched.expect("owned swing") * 1e6).round() as u64
                )?;
            }
            if a.action != b.action {
                ensure!(
                    a.action == Action::Wait,
                    "{} displaced {:?} at {i}",
                    id.name(),
                    a.action
                );
                match b.action {
                    Action::Collect => {
                        if id.session == 50 && id.run == 1 {
                            window = windows.iter().position(|span| span.contains(&i));
                        }
                        let deadline = b.deadline.expect("missing pickup deadline");
                        let ticks = b.comparison.collection.unwrap().ticks;
                        ensure!((deadline - b.frame.t - ticks as f64 / 60.).abs() < 1e-7);
                        ensure!(pressed.replace(deadline).is_none());
                        ensure!(
                            b.landing.is_some_and(|(_, clear)| clear)
                                && b.anchor.is_none()
                                && !b.rush
                                && !b.frame.grounded()
                        );
                        ensure!(
                            v.focus
                                && v.scene.hp > 0
                                && b.frame.hook.is_none()
                                && v.scene
                                    .find(ANCHOR)
                                    .is_none_or(|m| m.center().0 <= crate::physics::ROOT_X)
                        );
                        ensure!(
                            b.comparison
                                .collection
                                .is_some_and(|r| r.fire && r.total() >= r.wait)
                        );
                        total += 1;
                    }
                    Action::Hold => ensure!(
                        pressed.is_some_and(|deadline| b.frame.t < deadline)
                            && b.deadline == pressed
                            && b.reason == "pickup-flight"
                    ),
                    Action::Release => {
                        let deadline = pressed.take().expect("unowned release");
                        if let Some(k) = window.take() {
                            completed[k] = b.reason == "pickup-complete" && windows[k].contains(&i);
                        }
                        ensure!(
                            b.frame.t <= deadline + super::STALE_US as f64 * 1e-6
                                && matches!(b.reason, "pickup-complete" | "pickup-interrupted")
                        );
                    }
                    _ => anyhow::bail!("unexpected input at {} frame {i}", id.name()),
                }
            } else {
                ensure!(
                    pressed.is_none(),
                    "unclosed collection press at {} frame {i}",
                    id.name()
                );
            }
            ensure!(
                a.evidence.latch == b.evidence.latch,
                "changed confirmation at {} frame {i}",
                id.name()
            );
            ensure!((a.reason == "stationary") == (b.reason == "stationary"));
        }
        ensure!(pressed.is_none(), "held at end of {}", id.name());
    }
    w.flush()?;
    ensure!(total > 0, "no pickup opportunities");
    ensure!(
        !check_windows || completed.iter().all(|&ok| ok),
        "incomplete live-50 collection windows: {completed:?}"
    );
    eprintln!(
        "{} attempts, {total} collection presses, {jumps} jumps, {shots} attachment shots, {confirmed} confirmed, no displaced jumps or shots",
        manifest.archives.len()
    );
    Ok(())
}
