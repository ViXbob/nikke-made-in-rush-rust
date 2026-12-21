//! Supplemental Rush-only runner evidence on the original normalized
//! pixels. It does not change CUDA detections, contact, or the pose fed
//! to ordinary jumps and grapples.
use crate::{
    physics::REFERENCE,
    vision::{Scene, kind::*},
};

pub(crate) fn candidate(scene: &Scene) -> bool {
    scene.rush >= 95
        && scene.fragments == 4
        && scene.find(PLAYER).is_none()
        && scene.find(HOOK).is_none()
        && scene
            .objects()
            .iter()
            .any(|m| m.kind == FLOOR && m.quality > 0 && m.left <= 220 && m.right >= 740)
}

/// Match the warm face band during the entry flash. Dark costume and
/// hem support are required separately to reject coins and the floor.
pub(crate) fn measured(rgba: &[u8]) -> bool {
    if rgba.len() != REFERENCE.bytes() {
        return false;
    }
    let rgb = |x: usize, y: usize| {
        let i = 4 * (y * REFERENCE.width as usize + x);
        [
            i32::from(rgba[i]),
            i32::from(rgba[i + 1]),
            i32::from(rgba[i + 2]),
        ]
    };
    let mut rows = [(0usize, 0usize, 0usize); 53];
    for (i, row) in rows.iter_mut().enumerate() {
        let y = 512 + i;
        for x in 258..344 {
            let [r, g, b] = rgb(x, y);
            let normal = (236..=249).contains(&r)
                && (210..=224).contains(&g)
                && (190..=207).contains(&b)
                && g > b + 9;
            let warm = r >= 236
                && (208..=230).contains(&g)
                && (182..=210).contains(&b)
                && r >= g + 16
                && g > b + 12;
            if normal || warm {
                row.0 += 1;
                row.1 += x;
                row.2 += y;
            }
        }
    }
    let mut best = (0, 0, 0);
    for i in 0..rows.len() {
        let band = rows[i.saturating_sub(12)..(i + 13).min(rows.len())]
            .iter()
            .fold((0, 0, 0), |(n, x, y), r| (n + r.0, x + r.1, y + r.2));
        if band.0 > best.0 {
            best = band;
        }
    }
    let (n, sx, sy) = best;
    if !(24..=235).contains(&n) {
        return false;
    }
    let (x, y) = (sx / n, sy / n);
    if !(287..=317).contains(&x) || !(532..=552).contains(&y) {
        return false;
    }
    let dark = |x, y| rgb(x, y).iter().all(|&v| v <= 85);
    let mut ink = 0;
    let mut span = 0;
    for j in y - 3..y + 26 {
        let pixels = (x - 28..x + 20).filter(|&u| dark(u, j)).count();
        ink += pixels;
        span += usize::from(pixels > 0);
    }
    let hem: usize = (562..581)
        .map(|j| (245..315).filter(|&u| dark(u, j)).count())
        .sum();
    ink >= 500 && span >= 22 && hem >= 320
}

#[cfg(test)]
#[path = "../tests/unit/rush_pose.rs"]
mod tests;
