//! Local route choices in the calibrated 960 x 740 viewport.
use crate::physics::ROOT_X;
use crate::vision::{Mark, Scene, kind::*};

#[derive(Clone, Copy, Debug)]
pub(super) struct Landing {
    pub x: i32,
    pub clear: bool,
}

// Project the *whole* timing interval onto one visible span. The viewport
// edges, an unmarked interval and the far side of a gap are not interchangeable.
pub(super) fn project(scene: &Scene, speed: f64, remaining: f64, margin: f64) -> Landing {
    let x = ROOT_X + (speed * remaining.max(0.)).round() as i32;
    let pad = (speed * margin).ceil() as i32;
    let left = x - pad;
    let right = x + pad;
    let clear = scene
        .objects()
        .iter()
        .any(|m| m.kind == FLOOR && m.left <= left && right < m.right)
        && !scene.objects().iter().any(|m| {
            // A laser can reach the falling player before her feet touch the floor.
            let extra = if m.kind == LASER {
                (0.050 * speed).ceil() as i32
            } else {
                0
            };
            matches!(m.kind, GAP | LASER) && m.left <= right + extra && m.right > left - extra
        });
    Landing { x, clear }
}

pub(super) fn next_anchor(scene: &Scene) -> Option<i32> {
    scene
        .objects()
        .iter()
        .filter(|m| m.kind == ANCHOR)
        .map(|m| m.center().0)
        .filter(|&x| x > ROOT_X + 100)
        .min()
}

fn gold_arc(marks: &[Mark], speed: f64) -> bool {
    // The highest coin sits near the jump apex. Require both shoulders
    // of the arc so a stray bright sprite cannot trigger a jump.
    let target = ROOT_X + (0.27 * speed) as i32;
    marks.iter().filter(|m| m.kind == GOLD).any(|m| {
        let (x, y) = m.center();
        (403..=435).contains(&y)
            && (target - 18..=target + 44).contains(&x)
            && [-1, 1].into_iter().all(|sign| {
                marks.iter().any(|side| {
                    let (u, v) = side.center();
                    side.kind == GOLD
                        && (28..=48).contains(&((u - x) * sign))
                        && (28..=48).contains(&(v - y))
                })
            })
    })
}

pub(super) fn takeoff(
    scene: &Scene,
    speed: f64,
    landing: Option<Landing>,
    anchor: Option<i32>,
    rush: bool,
) -> Option<&'static str> {
    let hazard = scene
        .objects()
        .iter()
        .filter(|m| matches!(m.kind, GAP | LASER) && m.right > ROOT_X)
        .min_by_key(|m| m.left);
    if let Some(m) = hazard {
        let lead = f64::from(m.left - ROOT_X) / speed;
        let laser = m.kind == LASER;
        if lead > if laser { 0.280 } else { 0.220 } {
            return None;
        }
        if landing.is_some_and(|l| l.clear && l.x >= m.right) {
            return Some(if laser { "laser" } else { "gap" });
        }
        // A short gap can be crossed by delaying takeoff until there
        // is a landing margin. Long gaps can hide the first chandelier.
        // A clipped far edge may resolve into a reachable platform one
        // frame later. Allow it to enter view before committing without
        // an anchor, but keep at least 100 ms of takeoff lead.
        let short = f64::from(m.right - m.left) < speed * 0.36;
        if short && lead > 0.100 && (anchor.is_none() || (!laser && m.right < 746)) {
            return None;
        }
        return Some(if laser { "laser-route" } else { "gap-route" });
    }
    if rush && anchor.is_some_and(|x| x >= 620) {
        return Some("rush-anchor");
    }
    if landing.is_some_and(|l| l.clear) && gold_arc(scene.objects(), speed) {
        return Some("gold-arc");
    }
    None
}
