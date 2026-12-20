//! Compare proposals from exact copies of the causal online state.
//! A later latch is a label on the unchanged trace only.
use crate::{
    calibration,
    control::{
        Action, Controller,
        visibility::{change, online},
    },
    vision::{
        Scene,
        kind::{ANCHOR, PLAYER},
    },
};
use anyhow::{Result, ensure};
use std::{
    io::Write,
    path::{Component, Path},
};

fn shifted(scene: &Scene, kind: i32, delta: i32) -> Scene {
    change(scene, |mark| {
        if mark.kind == kind && mark.quality > 0 {
            if kind == ANCHOR {
                mark.left += delta;
                mark.right += delta;
            } else {
                mark.top += delta;
                mark.bottom += delta;
            }
        }
        true
    })
}

#[derive(Clone, Copy)]
struct Sample<'a> {
    scene: &'a Scene,
    capture: u64,
    observed: u64,
    focus: bool,
}

impl Sample<'_> {
    fn step(self, ctrl: &mut Controller) -> Action {
        ctrl.step(self.scene, self.capture, self.observed, self.focus)
            .action
    }

    fn at(self, ctrl: &Controller, delta: i64) -> Option<Action> {
        let capture = self.capture.checked_add_signed(delta)?;
        let observed = self.observed.checked_add_signed(delta)?;
        if ctrl
            .previous
            .is_some_and(|(t, u)| capture <= t || observed <= u)
        {
            return None;
        }
        Some(
            ctrl.clone()
                .step(self.scene, capture, observed, self.focus)
                .action,
        )
    }

    fn pixel(self, ctrl: &Controller, kind: i32, delta: i32) -> Option<Action> {
        self.scene
            .objects()
            .iter()
            .any(|m| m.kind == kind && m.quality > 0)
            .then(|| {
                ctrl.clone()
                    .step(
                        &shifted(self.scene, kind, delta),
                        self.capture,
                        self.observed,
                        self.focus,
                    )
                    .action
            })
    }
}

struct Proposal {
    index: usize,
    reference: Action,
    confirmed: bool,
    choices: [Option<Action>; 8],
    earlier: bool,
}

#[test]
#[ignore = "optional pre-launch study over RUSH_STRESS_MANIFEST"]
fn launch_sensitivity() -> Result<()> {
    let Some(path) = std::env::var_os("RUSH_STRESS_MANIFEST") else {
        // The routine suite does not depend on a local calibration manifest.
        let mut scene = Scene::fixture(&[crate::vision::Mark {
            kind: ANCHOR,
            left: 494,
            right: 505,
            quality: 99,
            ..Default::default()
        }]);
        scene.hp = -1;
        let sample = Sample {
            scene: &scene,
            capture: 1000,
            observed: 1000,
            focus: false,
        };
        let ctrl = online();
        assert_eq!(sample.pixel(&ctrl, ANCHOR, -1), Some(Action::Wait));
        assert_eq!(sample.at(&ctrl, 1000), Some(Action::Wait));
        assert_eq!(scene.find(ANCHOR).unwrap().center().0, 499);
        assert!(ctrl.previous.is_none());
        println!("Synthetic fork only. Set RUSH_STRESS_MANIFEST for historical comparisons.");
        return Ok(());
    };
    let manifest = calibration::Manifest::read(Path::new(&path))?;
    let mut rows = Vec::new();
    writeln!(
        rows,
        "session,run,frame,reference,confirmed,lamp_minus,lamp_plus,face_minus,face_plus,time_minus,time_plus,skip,repeat,repeat_changed_earlier"
    )?;
    let mut count = 0;
    let mut eligible = [0usize; 8];
    let mut changed = [0usize; 8];
    for archive in &manifest.archives {
        let run = calibration::load(archive)?;
        let mut controller = online();
        let mut lag = None;
        let mut pending: Option<usize> = None;
        let mut proposals: Vec<Proposal> = vec![];
        for (i, v) in run.inputs.iter().enumerate() {
            let before = controller.clone();
            let sample = Sample {
                scene: &v.scene,
                capture: v.capture,
                observed: v.observed,
                focus: v.focus,
            };
            let d = controller.step(&v.scene, v.capture, v.observed, v.focus);
            if d.action.press() {
                count += 1;
                let mut skip = None;
                let mut repeat = None;
                let mut earlier = false;
                // At t-1, either skip the callback entirely or show the
                // t-2 image again on the actual t-1 clocks. The t image
                // then contains the correlated advance. Preserve focus.
                if i >= 2
                    && run.inputs[i - 2].focus
                    && run.inputs[i - 1].focus
                    && let Some((prev, Action::Wait)) = &lag
                {
                    skip = Some(sample.step(&mut Controller::clone(prev)));
                    let mut fork = Controller::clone(prev);
                    let p = &run.inputs[i - 1];
                    let alt = fork.step(&run.inputs[i - 2].scene, p.capture, p.observed, p.focus);
                    earlier = alt.action != Action::Wait;
                    if !earlier {
                        repeat = Some(sample.step(&mut fork));
                    }
                }
                let choices = [
                    sample.pixel(&before, ANCHOR, -1),
                    sample.pixel(&before, ANCHOR, 1),
                    sample.pixel(&before, PLAYER, -1),
                    sample.pixel(&before, PLAYER, 1),
                    sample.at(&before, -1000),
                    sample.at(&before, 1000),
                    skip,
                    repeat,
                ];
                pending = (d.action != Action::Jump).then_some(proposals.len());
                proposals.push(Proposal {
                    index: i,
                    reference: d.action,
                    confirmed: false,
                    choices,
                    earlier,
                });
            } else if d.action == Action::Hold
                && d.evidence.latch
                && let Some(j) = pending.take()
            {
                proposals[j].confirmed = true;
            } else if !d.action.down() {
                pending = None;
            }
            lag = Some((before, d.action));
        }
        for p in proposals {
            write!(
                rows,
                "{},{},{},{:?},{}",
                run.id.session, run.id.run, p.index, p.reference, p.confirmed
            )?;
            for (j, choice) in p.choices.into_iter().enumerate() {
                write!(rows, ",")?;
                if let Some(a) = choice {
                    eligible[j] += 1;
                    changed[j] += usize::from(a != p.reference);
                    write!(rows, "{a:?}")?;
                }
            }
            writeln!(rows, ",{}", p.earlier)?;
        }
    }
    ensure!(
        count > 0 && eligible.iter().all(|n| *n > 0),
        "incomplete launch study"
    );
    if let Some(file) = std::env::var_os("RUSH_LAUNCH_OUTPUT") {
        let path = Path::new(&file);
        let local = path.strip_prefix("recordings")?;
        ensure!(
            local
                .components()
                .all(|p| matches!(p, Component::Normal(_))),
            "expected local output under recordings/"
        );
        crate::recording::create_output(path)?.write_all(&rows)?;
    }
    println!("{count} reference presses, eligible {eligible:?}, changed {changed:?}");
    Ok(())
}
