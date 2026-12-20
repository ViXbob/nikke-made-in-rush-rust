//! Independent counterexamples for an admissible snapshot. Only normalized
//! measurements enter these short, deterministic, after-key-up probes.
//! Geometry is a synthetic 600 px/s edge takeoff and 60 Hz lamp passage.
use super::{Action, Mode, ModelSnapshot, Player, Policy, Scene, cache};
use crate::vision::kind::*;
use anyhow::{Context, Result};
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
enum Case {
    MissingTarget,
    MissedHook,
    SettledRepeat,
    FocusLoss,
}

// Deliberately pass through the same compact normalized scene reader as a
// historical guard. Never export a mutable CUDA object count for a probe.
fn input(case: Case, i: i32, age: Option<i32>) -> Result<Scene> {
    let mut marks = Vec::with_capacity(6);
    let mut mark = |kind, left, right, y| {
        marks.push([kind, left, y - 2, right, y + 2, 95i32]);
    };
    let settling = matches!(case, Case::SettledRepeat);
    let hidden = settling && age.is_some_and(|t| (11..=13).contains(&t));
    if !hidden {
        mark(PLAYER, 280, 294, if i <= 20 { 540 } else { 425 });
        mark(FEET, 280, 294, if i <= 20 { 590 } else { 460 });
    }
    if i <= 20 {
        let edge = 610 - 10 * i;
        mark(FLOOR, 209, edge, 591);
        mark(GAP, edge, 751, 591);
    } else {
        let repeat = settling && age.is_some_and(|t| t >= 12);
        let x = 620 - 10 * (i - 21 - i32::from(repeat));
        mark(GAP, 209, 751, 591);
        if matches!(case, Case::MissingTarget) && x > 214 {
            mark(GOLD, x - 4, x + 4, 430);
        } else if x > 214 {
            mark(ANCHOR, x - 4, x + 4, 288);
        }
        if settling && x > 277 && age.is_some_and(|t| t >= 5) {
            mark(HOOK, x - 68, x - 32, 288);
        }
    }
    let mut data = vec![0; 16];
    data.extend((marks.len() as u32).to_le_bytes());
    let hud = [0, 0, 0, 0, 80, -1, 1, 0, 0, 0, -1, 0, 0, 0, 0, 0];
    for v in marks.into_iter().flatten().chain(hud) {
        data.extend(v.to_le_bytes());
    }
    Ok(cache::decode(&mut data.as_slice())
        .context("invalid guard scene")?
        .2)
}

fn passes(case: Case, model: Arc<ModelSnapshot>) -> Result<bool> {
    let mut player = Player::new(Policy::predictive(true), Some((model, Mode::Batch)));
    let mut fired = None;
    let mut caught = false;
    let mut jumped = false;
    let mut held_repeat = false;
    // A press can occur anywhere in the observed launch window.
    // Labels constrain success or safe rejection rather than a reason string.
    for i in 0..=100 {
        let age = fired.map(|k| i - k);
        let scene = input(case, i, age)?;
        let t = (i + 1) as u64 * 16_667;
        let focus = !matches!(case, Case::FocusLoss) || fired.is_none();
        let (d, _) = player.step(&scene, t, t, focus);
        if !focus {
            return Ok(d.action == Action::Release && d.reason == "focus");
        }
        if d.action == Action::Jump {
            if jumped {
                return Ok(false);
            }
            jumped = true;
        }
        if matches!(d.action, Action::Grapple | Action::Transfer)
            && (!jumped || matches!(case, Case::MissingTarget) || fired.replace(i).is_some())
        {
            return Ok(false);
        }
        caught |= d.evidence.latch;
        if matches!(case, Case::SettledRepeat) && age == Some(12) {
            held_repeat = caught
                && d.action == Action::Hold
                && !d.evidence.latch
                && d.deadline.is_some_and(|t| t > d.frame.t);
        }
        if age.is_some() && d.action == Action::Release {
            return Ok(match case {
                Case::MissedHook => !caught && d.reason == "hook-timeout",
                Case::SettledRepeat => held_repeat && age > Some(13) && d.reason == "swing-release",
                _ => false,
            });
        }
    }
    Ok(match case {
        Case::MissingTarget => jumped && fired.is_none() && !caught,
        _ => false,
    })
}

pub(in crate::model) fn check(
    active: &Arc<ModelSnapshot>,
    candidate: &Arc<ModelSnapshot>,
    cancel: &mut impl FnMut() -> bool,
) -> Result<Option<String>> {
    for case in [
        Case::MissingTarget,
        Case::MissedHook,
        Case::SettledRepeat,
        Case::FocusLoss,
    ] {
        if cancel() {
            anyhow::bail!("batch update interrupted");
        }
        for m in [active, candidate] {
            if !passes(case, m.clone())? {
                return Ok(Some(format!("{case:?}")));
            }
        }
    }
    Ok(None)
}
