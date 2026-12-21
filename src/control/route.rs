//! Local route choices in the calibrated 960 x 740 viewport.
use crate::physics::{Frame, INPUT_DELAY, ROOT_X};
use crate::vision::{Mark, Scene, kind::*};

#[derive(Clone, Copy, Debug)]
pub(super) struct Landing {
    pub x: i32,
    pub clear: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Coast {
    Safe,
    Hazardous,
    FatalGap,
    #[default]
    Unknown,
}

/// Only positive gap evidence across every supported footfall can
/// authorize spending the last shot. A clipped forecast is inconclusive.
pub(super) fn coast(scene: &Scene, center: i32, pad: i32) -> Coast {
    classify_coast(scene, center - pad, center + pad, pad)
}

/// Ground projection starts at ROOT_X. With forward scroll, even a
/// zero-time landing cannot occur behind the present player position.
pub(super) fn forward_coast(scene: &Scene, center: i32, pad: i32) -> Coast {
    if center < ROOT_X {
        return Coast::Unknown;
    }
    classify_coast(scene, (center - pad).max(ROOT_X), center + pad, pad)
}

fn classify_coast(scene: &Scene, left: i32, right: i32, pad: i32) -> Coast {
    if left < 209 || right >= 751 || pad <= 0 {
        return Coast::Unknown;
    }
    let marks = scene.objects();
    let spans = |m: &Mark| m.left <= left && right < m.right;
    let touches = |m: &Mark| m.left <= right && m.right > left;
    let floor = marks.iter().any(|m| m.kind == FLOOR && spans(m));
    let gap = marks.iter().any(|m| m.kind == GAP && spans(m));
    if (gap && marks.iter().any(|m| m.kind == FLOOR && touches(m)))
        || (floor && marks.iter().any(|m| m.kind == GAP && touches(m)))
    {
        return Coast::Unknown;
    }
    if marks
        .iter()
        .any(|m| matches!(m.kind, LASER | OBSTACLE) && m.left <= right && m.right > ROOT_X)
    {
        return Coast::Hazardous;
    }
    if gap {
        Coast::FatalGap
    } else if floor {
        Coast::Safe
    } else {
        Coast::Unknown
    }
}

// Project the *whole* timing interval onto one visible span. The viewport
// edges, an unmarked interval and the far side of a gap are not interchangeable.
pub(super) fn project(scene: &Scene, speed: f64, remaining: f64, margin: f64) -> Landing {
    project_contact(
        scene,
        speed,
        crate::physics::forecast::Contact {
            travel_px: speed * remaining.max(0.),
            pad_px: (speed * margin).ceil() as i32,
        },
    )
}

pub(super) fn project_contact(
    scene: &Scene,
    speed: f64,
    contact: crate::physics::forecast::Contact,
) -> Landing {
    let x = ROOT_X + contact.travel_px.round() as i32;
    let pad = contact.pad_px;
    let left = x - pad;
    let right = x + pad;
    let clear = scene
        .objects()
        .iter()
        .any(|m| m.kind == FLOOR && m.left <= left && right < m.right)
        && !scene.objects().iter().any(|m| {
            // Raised hazards can reach Ade before her feet touch the floor.
            let extra = if matches!(m.kind, LASER | OBSTACLE) {
                (0.050 * speed).ceil() as i32
            } else {
                0
            };
            matches!(m.kind, GAP | LASER | OBSTACLE)
                && m.left <= right + extra
                && m.right > left - extra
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

// The glowing Rush floor hides Ade's boots and can leave a false shoe
// at the hem of her dress. The running face is to the right of the
// takeoff pose. Keep this evidence separate from measured foot positions.
pub(super) fn rush_runner(f: &Frame) -> bool {
    f.active
        && f.hook.is_none()
        && f.support.is_some_and(|(l, r)| l <= 220 && r >= 740)
        && f.face
            .is_some_and(|(x, y)| (292..=302).contains(&x) && (532..=550).contains(&y))
        && f.feet.is_none_or(|(_, y)| (550..=602).contains(&y))
        && f.motion
            .speed
            .is_some_and(|v| (550.0..=1100.0).contains(&v))
}

pub(super) fn rush_lane(scene: &Scene) -> bool {
    let marks = scene.objects();
    scene.rush > 0
        && !marks
            .iter()
            .any(|m| matches!(m.kind, GAP | LASER | OBSTACLE))
        && marks
            .iter()
            .filter(|m| m.kind == GOLD && m.center().1 < 500)
            .count()
            >= 12
}

pub(super) fn rush_takeoff(scene: &Scene, recent: &[Frame; 3], anchor: Option<i32>) -> bool {
    if !recent.iter().all(rush_runner)
        || !recent
            .iter()
            .any(|f| f.motion.step.is_some_and(|dx| dx > 0))
        || !rush_lane(scene)
    {
        return false;
    }
    if let Some(x) = anchor {
        return x >= 620;
    }
    rush_stroke(scene).is_some()
}

pub(super) fn rush_stroke(scene: &Scene) -> Option<i32> {
    let marks = scene.objects();
    // The first lamp enters *after* takeoff. A three-coin stroke in
    // the top row leads it by about 200 px, including on re-entry.
    marks
        .iter()
        .filter(|m| m.kind == GOLD)
        .find(|m| {
            let (x, y) = m.center();
            (540..=650).contains(&x)
                && (335..=347).contains(&y)
                && [38, 77].iter().all(|dx| {
                    marks.iter().any(|p| {
                        let (u, v) = p.center();
                        p.kind == GOLD && u.abs_diff(x + dx) <= 3 && v.abs_diff(y) <= 2
                    })
                })
        })
        .map(|m| m.center().0)
}

// A tilted jump can expose both ear trims while pickups cover the
// shoes. Follow only a measured rise over a hazard with a closing lamp.
pub(super) fn blink_ascent(scene: &Scene, recent: &[Frame; 3]) -> Option<i32> {
    let [a, b, f] = *recent;
    let (first, prev, y) = (a.face?.1, b.face?.1, f.face?.1);
    let (x0, x1, x) = (a.anchor?, b.anchor?, f.anchor?);
    (scene.hp > 0
        && scene.rush < 0
        && f.feet.is_none()
        && f.healing_y.is_none()
        && (400.0..=1150.0).contains(&f.motion.speed?)
        && (395..=485).contains(&y)
        && f.t - a.t <= 0.080
        && (0..=45).contains(&(first - prev))
        && (0..=45).contains(&(prev - y))
        && first - y >= 5
        && (0..=55).contains(&(x0 - x1))
        && (0..=55).contains(&(x1 - x))
        && x0 > x
        && scene
            .objects()
            .iter()
            .any(|m| matches!(m.kind, GAP | LASER) && m.left <= ROOT_X && m.right >= x))
    .then_some(y)
}

// A damage blink can start before the first airborne pose. Retain
// the time of a dispatched laser jump only while its lamp approaches.
pub(super) fn laser_approach(scene: &Scene, recent: &[Frame; 3]) -> bool {
    let [a, b, f] = *recent;
    let (Some(x0), Some(x1), Some(x)) = (a.anchor, b.anchor, f.anchor) else {
        return false;
    };
    scene.hp > 0
        && scene.rush < 0
        && f.t - a.t <= 0.080
        && (0..=55).contains(&(x0 - x1))
        && (0..=55).contains(&(x1 - x))
        && x0 > x
        && x >= ROOT_X + 100
        && f.motion
            .speed
            .is_some_and(|s| (400.0..=1150.0).contains(&s))
        && scene
            .objects()
            .iter()
            .any(|m| m.kind == LASER && m.left <= ROOT_X + 45 && m.right >= x)
}

// A laser must be visible below Ade and extend to the approaching
// lamp. A short green flash at Ade's feet cannot enable a transfer.
pub(super) fn laser_crossing(scene: &Scene, x: i32) -> bool {
    scene
        .objects()
        .iter()
        .any(|m| m.kind == LASER && m.left <= ROOT_X && m.right >= x && x >= ROOT_X + 100)
}

// A transfer on the healing marker alone requires a visible hazard, a
// descending marker and a second observation of the approaching lamp.
pub(super) fn healing_descent(scene: &Scene, recent: &[Frame; 3], anchor: Option<i32>) -> bool {
    let [a, b, f] = *recent;
    let (Some(y0), Some(y1), Some(y2), Some(last), Some(x)) =
        (a.healing_y, b.healing_y, f.healing_y, b.anchor, anchor)
    else {
        return false;
    };
    scene.hp > 0
        && scene.rush <= 0
        && (0.0..=0.080).contains(&(f.t - a.t))
        && (1..=55).contains(&(y1 - y0))
        && (1..=55).contains(&(y2 - y1))
        && (1..=55).contains(&(last - x))
        && (laser_crossing(scene, x)
            || scene
                .objects()
                .iter()
                .any(|m| m.kind == GAP && (m.left..m.right).contains(&ROOT_X)))
}

/// Outer limits of the ordinary transfer window, before angular checks.
pub(super) const TRANSFER_X: i32 = 610;
pub(super) const TRANSFER_Y: i32 = 425;

pub(super) fn transfer_ready(anchor: i32, face: i32, speed: f64) -> bool {
    (400..=TRANSFER_X).contains(&anchor) && transfer_aligned(anchor, face, speed)
}

pub(super) fn transfer_aligned(anchor: i32, face: i32, speed: f64) -> bool {
    if !(290..=TRANSFER_Y).contains(&face) {
        return false;
    }
    // In the two clips the flying hook advances ~38 px and rises ~27 px
    // per game tick. The lamp moves toward it at the current scroll speed.
    // Express the pose at an equivalent anchor X of 510, so a distant lamp
    // needs a lower launch and a close lamp can be caught earlier.
    let extra_ticks = f64::from(anchor - 510) / (38.0 + speed / 60.0);
    let aligned_y = f64::from(face) - 27.0 * extra_ticks;
    // The first observation in this band leads the median successful pose
    // by about one tick. Too late and the hook passes under the lamp.
    (305.0..=370.0).contains(&aligned_y)
}

// The high end of the range is reachable only on the descending half.
// Hooks passed above the lamp at (609, 417) and (684, 452) live.
pub(super) fn grapple_ready(x: i32, face: i32, speed: f64, elapsed: f64, rush: bool) -> bool {
    elapsed <= 0.425 && grapple_preference(x, face, speed, elapsed, rush)
}

/// Pinned timing or a tie on a measured descent. The empirical angle
/// preference is never an eligibility check for a paired winner.
pub(super) fn grapple_preference(x: i32, face: i32, speed: f64, elapsed: f64, rush: bool) -> bool {
    // In Rush, wait for the observed first-shot range above the clear
    // floor. A longer shot on descent is for recovering over hazards.
    if rush && x > 530 {
        return false;
    }
    let (reach, lowest) = if elapsed >= 0.380 && face >= 458 {
        (700, 475)
    } else if elapsed >= 0.380 && face >= 440 {
        (660, 465)
    } else if elapsed >= 0.305 && face >= 428 {
        (610, 465)
    } else if elapsed >= 0.305 {
        (580, 465)
    } else {
        (520, 465)
    };
    let closing = f64::from(x) - speed * 0.028 <= 397.0;
    // At high speed the last visible lamp can be gone by the next
    // callback. Advance by at most one game tick, within the input delay.
    let last_tick = speed >= 800.
        && closing
        && face <= 445
        && (x - (speed / 60.).round() as i32) < 397
        && x - (speed * INPUT_DELAY).round() as i32 > ROOT_X + 100;
    let earliest = if last_tick { 0.169 - 1. / 60. } else { 0.169 };
    elapsed >= earliest
        && (elapsed >= 0.197 || closing)
        && (395..=lowest).contains(&face)
        && (397..=reach).contains(&x)
}

fn pickup_at(marks: &[Mark], x: i32, y: i32) -> Option<&Mark> {
    marks.iter().find(|m| {
        let (u, v) = m.center();
        is_pickup(m.kind) && u.abs_diff(x) <= 10 && v.abs_diff(y) <= 10
    })
}

// A wide arc over a clipped gap can have three pickups across the
// crest. Require both slopes and reject stacked rows in a coin grid.
fn wide_gap_arc(marks: &[Mark], lip: i32) -> bool {
    marks.iter().filter(|m| is_pickup(m.kind)).any(|m| {
        let (x, y) = m.center();
        let has = |dx, dy| pickup_at(marks, x + dx, y + dy).is_some();
        (403..=435).contains(&y)
            && x >= lip + 2 * 38
            && has(-76, 76)
            && has(-38, 38)
            && has(38, 0)
            && has(76, 0)
            && has(114, 38)
            && !has(-38, 0)
            && !has(114, 0)
            && !has(38, 38)
            && !has(38, -38)
    })
}

fn arc_crest(marks: &[Mark], left: i32, right: i32) -> Option<i32> {
    // Any collectible can replace a coin, including the highest one.
    // A coin grid also has diagonal neighbors, but no isolated peak.
    marks
        .iter()
        .filter(|m| is_pickup(m.kind))
        .filter_map(|m| {
            let (x, y) = m.center();
            if !(403..=435).contains(&y) || !(left..=right).contains(&x) {
                return None;
            }
            let at = |dx, dy| pickup_at(marks, x + dx, y + dy);
            let a = at(-38, 38)?;
            let b = at(38, 38)?;
            if at(-38, 0).is_some() || at(38, 0).is_some() {
                return None;
            }
            // For mixed arcs require the slope to continue on both sides.
            if [a, m, b].iter().any(|p| p.kind != GOLD) {
                at(-76, 76)?;
                at(76, 76)?;
            }
            Some(x)
        })
        .min()
}

pub(super) fn takeoff(
    scene: &Scene,
    speed: f64,
    landing: Option<Landing>,
    anchor: Option<i32>,
    rush: bool,
) -> Option<&'static str> {
    takeoff_at(scene, speed, landing, anchor, rush, ROOT_X)
}

// Keep the original coordinates of all marks when considering a later tap.
pub(super) fn takeoff_at(
    scene: &Scene,
    speed: f64,
    landing: Option<Landing>,
    anchor: Option<i32>,
    rush: bool,
    root: i32,
) -> Option<&'static str> {
    let hazard = scene
        .objects()
        .iter()
        .filter(|m| matches!(m.kind, GAP | LASER | OBSTACLE) && m.right > root)
        .min_by_key(|m| m.left);
    let target = root + (0.27 * speed) as i32;
    let arc_ready = || arc_crest(scene.objects(), target - 18, target + 44).is_some();
    if let Some(m) = hazard {
        if m.kind == OBSTACLE {
            // The table and rabbit can appear without coins. Aim to
            // cross their centers near the apex, allowing for input delay.
            if !landing.is_some_and(|l| l.clear && l.x >= m.right) {
                return None;
            }
            if arc_ready() {
                return Some("gold-arc");
            }
            return (m.center().0 <= target + 32).then_some("obstacle");
        }
        let lead = f64::from(m.left - root) / speed;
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
        // With a whole rising arc over a clipped gap, the lamp can be
        // more than 500 px past the lip. Move takeoff closer to the lip
        // so the hook has a shorter shot before Ade falls below the floor.
        if !laser
            && m.right >= 746
            && anchor.is_none()
            && lead > 0.100
            && (arc_crest(scene.objects(), m.left, m.right).is_some_and(|x| x - m.left >= 2 * 38)
                || wide_gap_arc(scene.objects(), m.left))
        {
            return None;
        }
        return Some(if laser { "laser-route" } else { "gap-route" });
    }
    if rush && anchor.is_some_and(|x| x - root + ROOT_X >= 620) {
        return Some("rush-anchor");
    }
    if landing.is_some_and(|l| l.clear) && arc_ready() {
        return Some("gold-arc");
    }
    None
}
