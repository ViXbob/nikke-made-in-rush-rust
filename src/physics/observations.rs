//! Replay the actual recordings. Keep only small CUDA observations and
//! focused Space edges. All times are seconds on the raw input QPC clock.
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::motion::{Motion, Scroll};
use crate::{
    recording::Replay,
    vision::{Detector, Input, Scene, Size, kind::*},
};

const REFERENCE: Size = Size {
    width: 960,
    height: 740,
};
pub(super) const ROOT_X: i32 = 287;

#[derive(Default)]
pub(super) struct Frame {
    pub t: f64,
    pub active: bool,
    pub motion: Motion,
    pub face: Option<(i32, i32)>,
    pub feet: Option<(i32, i32)>,
    pub anchor: Option<i32>,
    pub hook: Option<(i32, i32)>,
    pub support: Option<(i32, i32)>,
    pub laser_top: Option<i32>,
}

impl Frame {
    fn new(scene: &Scene, t: f64, focused: bool, scroll: &mut Scroll) -> Self {
        let active = focused && scene.fragments >= 0;
        let position = |k| scene.find(k).map(|m| m.center());
        let floor = scene
            .objects()
            .iter()
            .find(|m| m.kind == FLOOR && m.left <= ROOT_X && ROOT_X < m.right);
        Self {
            t,
            active,
            motion: scroll.update(if active { scene.objects() } else { &[] }, t),
            face: position(PLAYER),
            feet: position(FEET),
            anchor: position(ANCHOR).map(|p| p.0),
            hook: position(HOOK),
            support: floor.map(|m| (m.left, m.right)),
            laser_top: scene
                .objects()
                .iter()
                .find(|m| m.kind == LASER && m.left <= ROOT_X && ROOT_X < m.right)
                .map(|m| m.top),
        }
    }
    pub fn grounded(&self) -> bool {
        self.active
            && self.support.is_some()
            && self.feet.is_some_and(|p| (580..=602).contains(&p.1))
            && self.face.is_some_and(|p| (525..=555).contains(&p.1))
    }
    pub fn height(&self) -> Option<f64> {
        self.feet.map(|p| f64::from(p.1))
    }
}

pub(super) struct Run {
    pub frames: Vec<Frame>,
    pub trials: Vec<Trial>,
}

#[derive(Clone, Copy)]
struct Press {
    index: usize,
    time: f64,
    release: Option<f64>,
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) enum Action {
    Jump,
    Grapple,
    Unconfirmed,
}

pub(super) struct Trial {
    pub index: usize,
    pub action: Action,
    pub down: f64,
    pub hold: Option<f64>,
    pub latency: Option<f64>,
    pub start: Option<usize>,
    pub anchor: Option<i32>,
    pub chain: bool,
    pub landing: Option<usize>,
    pub outcome: &'static str,
}

impl Trial {
    pub fn origin(&self, frames: &[Frame]) -> f64 {
        // The jump starts at the raw press. A grapple forecast becomes
        // possible only on the third observation of an attached hook.
        match self.action {
            Action::Grapple => frames[self.start.unwrap()].t,
            _ => self.down,
        }
    }
    pub fn duration(&self, frames: &[Frame]) -> Option<f64> {
        self.landing.map(|j| frames[j].t - self.origin(frames))
    }
    pub fn speed(&self, frames: &[Frame]) -> Option<f64> {
        frames[self.start?]
            .motion
            .speed
            .filter(|v| (300.0..=1200.0).contains(v))
    }
    pub fn hook_x(&self, frames: &[Frame]) -> Option<f64> {
        if self.action != Action::Grapple {
            return None;
        }
        frames[self.start?].hook.map(|p| f64::from(p.0))
    }
    pub fn observed_travel(&self, frames: &[Frame]) -> Option<f64> {
        // No velocity substitution for unobserved intervals.
        frames[self.start? + 1..=self.landing?]
            .iter()
            .map(|r| r.motion.step.map(f64::from))
            .sum()
    }
}

// A flying hook may cross the lamp row once even when the grab fails.
// Require three observations on that row moving left together.
fn attached(window: &[Frame]) -> bool {
    let [a, b, c] = window else { return false };
    let [Some((x, _)), Some((y, _)), Some((z, _))] = [a.hook, b.hook, c.hook] else {
        return false;
    };
    window
        .iter()
        .all(|r| r.active && r.hook.is_some_and(|p| p.1.abs_diff(288) <= 2))
        && c.t - a.t <= 0.080
        && x >= 330
        && (5..=55).contains(&(x - z))
        && x + 2 >= y
        && y + 2 >= z
}

fn classify(frames: &[Frame], press: Press, next: Option<&Press>) -> Trial {
    let i = press.index;
    let t = press.time;
    let before = frames[..=i].iter().rev().take_while(|r| t - r.t <= 0.075);
    let grounded = before.clone().any(Frame::grounded);
    let anchor = before.filter(|r| r.t <= t).find_map(|r| r.anchor);
    // Several taps may be queued between callbacks. An image after a
    // second press cannot establish the response to the first press.
    let until = next.map_or(t + 0.210, |p| p.time.min(t + 0.210));
    let end = frames[i..].partition_point(|r| r.t < until) + i;
    let begin = frames[i..end].partition_point(|r| r.t < t) + i;
    let nearby = &frames[begin..end];
    let lock = nearby.windows(3).position(attached).map(|j| begin + j + 2);
    let (action, start, response) = if let Some(j) = lock {
        (
            Action::Grapple,
            Some(j),
            nearby.iter().find(|r| r.hook.is_some()),
        )
    } else if grounded {
        let pose = nearby
            .iter()
            .take_while(|r| r.t <= t + 0.100)
            .find(|r| r.active && r.face.is_some_and(|(x, y)| x <= 286 && y <= 535));
        let prior = frames[..=i]
            .partition_point(|r| r.t <= t)
            .checked_sub(1)
            .filter(|&k| frames[k].active && t - frames[k].t <= 0.100);
        if pose.is_some() {
            (Action::Jump, prior, pose)
        } else {
            (Action::Unconfirmed, None, None)
        }
    } else {
        (Action::Unconfirmed, None, None)
    };
    Trial {
        index: i,
        action,
        down: t,
        hold: press.release.map(|up| up - t),
        latency: response.map(|r| r.t - t).filter(|v| *v >= 0.0),
        start,
        anchor,
        chain: false,
        landing: None,
        outcome: "unconfirmed",
    }
}

fn label(frames: &[Frame], presses: &[Press]) -> Vec<Trial> {
    let mut trials: Vec<_> = presses
        .iter()
        .enumerate()
        .map(|(i, &p)| classify(frames, p, presses.get(i + 1)))
        .collect();
    for i in 0..trials.len() {
        let (past, next) = trials.split_at_mut(i + 1);
        let trial = &mut past[i];
        if trial.action == Action::Unconfirmed {
            continue;
        }
        let start = trial.index;
        let origin = trial.origin(frames);
        let deadline = trial.down
            + if trial.action == Action::Jump {
                0.85
            } else {
                1.65
            };
        let interrupt = next.iter_mut().find(|n| n.action != Action::Unconfirmed);
        let until = interrupt
            .as_ref()
            .map_or(deadline, |n| n.down.min(deadline));
        trial.outcome = "no_contact";
        let mut air = false;
        for j in start..frames.len() {
            let r = &frames[j];
            if !r.active || j > start && r.t - frames[j - 1].t > 0.100 {
                trial.outcome = "interrupted";
                break;
            }
            if r.t >= until {
                if let Some(n) = interrupt.filter(|n| n.down <= deadline) {
                    trial.outcome = if n.action == Action::Grapple {
                        n.chain = trial.action == Action::Grapple;
                        "transfer"
                    } else {
                        "next_jump"
                    };
                }
                break;
            }
            air |= r.feet.is_some_and(|p| p.1 < 540);
            if air
                && r.t - origin > 0.20
                && frames
                    .get(j..j + 3)
                    .is_some_and(|s| s[2].t - r.t < 0.100 && s.iter().all(Frame::grounded))
            {
                trial.outcome = "landed";
                trial.landing = Some(j);
                break;
            }
        }
    }
    trials
}

pub(super) fn read(path: &Path) -> Result<Run> {
    let mut replay = Replay::open(path)?;
    ensure!(!replay.legacy, "RUSH0002 Space events required");
    ensure!(
        replay.format.size == REFERENCE,
        "physics requires the calibrated 960 x 740 layout"
    );
    let mut gpu = Detector::new(REFERENCE, None)?;
    let mut pixels = vec![0; REFERENCE.bytes()];
    let mut scroll = Scroll::default();
    let mut frames = Vec::new();
    let mut presses: Vec<Press> = Vec::new();
    let mut held = false;
    let mut last = 0;
    let mut previous = None;
    while let Some(sample) = replay.next(Some(&mut pixels))? {
        let i = frames.len();
        ensure!(
            previous.is_none_or(|ts| ts < sample.observed_us),
            "non-increasing callback time at frame {i}"
        );
        previous = Some(sample.observed_us);
        for c in sample.changes {
            ensure!(
                c.at_us > last && c.down != held,
                "inconsistent input at frame {i}"
            );
            last = c.at_us;
            held = c.down;
            let t = c.at_us as f64 * 1e-6;
            if held {
                presses.push(Press {
                    index: i,
                    time: t,
                    release: None,
                });
            } else {
                presses.last_mut().context("orphan release")?.release = Some(t);
            }
        }
        if let Some(state) = sample.space {
            ensure!(held == state, "missing Space event at frame {i}");
        } else {
            held = false;
        }
        let scene = gpu
            .detect(Input::Replay(&pixels), None)
            .with_context(|| format!("frame {i}"))?;
        ensure!(scene.overflow == 0, "overflow at frame {i}");
        frames.push(Frame::new(
            &scene,
            sample.observed_us as f64 * 1e-6,
            sample.space.is_some(),
            &mut scroll,
        ));
    }
    ensure!(!presses.is_empty(), "no focused Space presses in recording");
    let trials = label(&frames, &presses);
    Ok(Run { frames, trials })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn airborne(i: usize) -> Frame {
        Frame {
            t: i as f64 / 60.,
            active: true,
            feet: Some((280, 455)),
            face: Some((292, 424)),
            ..Frame::default()
        }
    }

    fn contact(i: usize) -> Frame {
        Frame {
            feet: Some((290, 590)),
            face: Some((297, 540)),
            support: Some((240, 600)),
            ..airborne(i)
        }
    }

    fn press(index: usize) -> Press {
        Press {
            index,
            time: (index as f64 - 0.5) / 60.,
            release: None,
        }
    }

    #[test]
    fn rapid_taps_cannot_share_a_hook_confirmation() {
        let mut frames: Vec<_> = (0..12).map(airborne).collect();
        for i in 0..3 {
            frames[3 + i].hook = Some((450 - 10 * i as i32, 288));
        }
        let events = [press(1), press(2)];
        let trials = label(&frames, &events);
        assert_eq!(trials[0].action, Action::Unconfirmed);
        assert_eq!(trials[1].action, Action::Grapple);
        assert_eq!(trials[1].start, Some(5));
    }

    #[test]
    fn transfer_needs_a_settled_hook_and_a_landing_needs_support() {
        let mut frames: Vec<_> = (0..95).map(airborne).collect();
        frames[0] = contact(0);
        frames[1].face = Some((282, 533));
        frames[1].motion.speed = Some(600.);
        for i in 0..3 {
            frames[21 + i].hook = Some((445 - 10 * i as i32, 288));
            frames[60 + i] = contact(60 + i);
            frames[60 + i].support = None;
            frames[85 + i] = contact(85 + i);
        }
        let events = [press(1), press(18)];
        let trials = label(&frames, &events);
        assert_eq!(trials[0].start, Some(0));
        assert_eq!(trials[0].speed(&frames), None);
        assert_eq!(trials[0].outcome, "transfer");
        assert_eq!(trials[0].landing, None);
        assert_eq!(trials[1].start, Some(23));
        assert_eq!(trials[1].landing, Some(85));
        frames[22].hook = Some((435, 315));
        assert_eq!(label(&frames, &events)[1].action, Action::Unconfirmed);
    }

    #[test]
    fn a_missing_interval_excludes_world_travel_but_keeps_contact_time() {
        let mut frames: Vec<_> = (0..35).map(airborne).collect();
        frames[0] = contact(0);
        frames[1].face = Some((282, 533));
        for (i, f) in frames.iter_mut().enumerate() {
            if i >= 31 {
                *f = contact(i);
            }
            f.motion.step = Some(10);
        }
        let t = &label(&frames, &[press(1)])[0];
        assert_eq!(t.observed_travel(&frames), Some(310.));
        frames[15].motion.step = None;
        assert_eq!(t.observed_travel(&frames), None);
        assert!(t.duration(&frames).is_some());
        frames[20].active = false;
        assert_eq!(label(&frames, &[press(1)])[0].outcome, "interrupted");
    }
}
