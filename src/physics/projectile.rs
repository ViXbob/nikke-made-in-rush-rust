//! Screen-space outward hook model for descending transfers. The time
//! origin is the observation. The first visible sample includes response
//! latency, so do not add the jump input delay or the old settling delay.
use super::ROOT_X;
use super::launch::{Fit, Pose};
use crate::vision::{Scene, kind::ANCHOR};

pub(crate) mod probability;
pub mod shot;
pub(crate) mod transfer;

/// Associate a *measured* old lamp with a new box. A lamp that moved
/// against the scroll, or multiple compatible boxes, cannot determine
/// projectile progress. With a partial observation test every feasible
/// advance rather than assigning a zero shift.
pub(crate) fn lamp(
    scene: &Scene,
    before: i32,
    speed: f64,
    step: Option<i32>,
    elapsed: f64,
    scroll_error: f64,
    noise: f64,
) -> Option<i32> {
    if !speed.is_finite() || speed <= 0. || !elapsed.is_finite() || elapsed <= 0. {
        return None;
    }
    let mut found = None;
    for m in scene.objects().iter().filter(|m| m.kind == ANCHOR) {
        let x = m.center().0;
        let distance = before - x;
        // Only a corroborated scroll step can support a long lamp
        // displacement. A coin-grid alias or elapsed time alone cannot.
        let corroborated = step.is_some_and(|s| s > 55 && s.abs_diff(distance) <= 2)
            && (3. / 60.0..=0.100).contains(&elapsed)
            && (f64::from(distance) - speed * elapsed).abs() <= speed / 60. + scroll_error;
        if !(1..=55).contains(&distance) && !corroborated {
            continue;
        }
        let ticks = (f64::from(distance) * 60. / speed).round().max(1.);
        // The one-tick allowance covers presentation phase. A large
        // apparent shift without matching scroll is often a coin alias.
        if step.is_none() && ticks > (elapsed * 60.).ceil() + 1. {
            continue;
        }
        let tolerance = scroll_error * ticks.sqrt() + noise;
        if (f64::from(distance) - speed * ticks / 60.).abs() > tolerance
            || step.is_some_and(|s| f64::from(s.abs_diff(distance)) > tolerance)
        {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(x);
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Hit {
    #[default]
    Miss,
    Marginal,
    Core,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Intercept {
    pub hit: Hit,
    // The segment can cross the inner rectangle between two samples.
    // Keep that evidence separate from contact on an actual tick.
    pub swept_inner: bool,
    /// An out-of-sample pose cannot establish that a shot would miss.
    pub unsupported: bool,
    pub ticks: f64,
    pub separation: f64,
    /// Signed clearance from the early and late edges of the swept
    /// envelope. Positive values lie outside. None means time ran out.
    pub excess: Option<[f64; 2]>,
    pub height_error: f64,
    pub steps_to_lamp: f64,
    pub center_error: [f64; 2],
    pub edge: Option<transfer::Contact>,
}

// Relative to the measured chandelier marker, including the extent of
// the hook exactly once. These are empirical envelopes, not hitboxes.
const CORE: [f64; 4] = [-55., 0., -85., -18.];
const OUTER: [f64; 4] = [-73., 18., -100., 32.];

fn segment(p: [f64; 2], v: [f64; 2], rect: [f64; 4], end: f64) -> Option<(f64, f64)> {
    let (mut enter, mut leave) = (0.0_f64, end);
    for axis in 0..2 {
        let low = rect[2 * axis] - p[axis];
        let high = rect[2 * axis + 1] - p[axis];
        if v[axis] == 0. {
            if low > 0. || high < 0. {
                return None;
            }
        } else {
            let a = low / v[axis];
            let b = high / v[axis];
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
    }
    (enter <= leave).then_some((enter, leave))
}

// Joint medians of first outward height relative to the observed face
// and vertical travel per tick. Pool the sparse extremes. The origin
// snaps horizontally into the grapple pose regardless of sprite rotation.
fn launch(y: f64) -> (f64, f64, f64) {
    const FIT: [(f64, f64, f64, f64); 7] = [
        (320., -52., -81., 30.),
        (340., -57., -81., 29.5),
        (360., -60., -92., 27.7),
        (375., -62., -105., 26.),
        (385., -60., -106., 24.75),
        (397., -58., -106., 23.),
        (410., -50., -93., 22.),
    ];
    for pair in FIT.windows(2) {
        let [(a, h, p, v), (b, j, q, w)] = [pair[0], pair[1]];
        if y <= b {
            let t = ((y - a) / (b - a)).max(0.);
            return (h + t * (j - h), p + t * (q - p), v + t * (w - v));
        }
    }
    (-50., -93., 22.)
}

pub(crate) fn baseline(p: Pose) -> (f64, f64) {
    let shift = (p.lag - 1) as f64 * p.descent;
    legacy(p.face + shift, p.feet + shift)
}

fn legacy(face: f64, feet: f64) -> (f64, f64) {
    let (dy, offset, rise) = launch(face);
    let y = face + dy + 0.25 * (feet + offset - face - dy).clamp(-16., 16.);
    (y, rise)
}

struct Ray {
    y: f64,
    rise: f64,
    seen: bool,
    fitted: bool,
    sampled: bool,
}

pub(crate) fn calibrated(
    lamp: (i32, i32),
    speed: f64,
    pose: Pose,
    first: f64,
    available: f64,
    model: crate::model::Profile,
    fit: Fit,
) -> Intercept {
    shifted(lamp, speed, pose, [first, available], model, fit, 0.)
}

/// Re-evaluate the whole path at a signed multiple of the observed
/// trajectory residual, including its possible time of interception.
pub(crate) fn shifted(
    lamp: (i32, i32),
    speed: f64,
    pose: Pose,
    [first, available]: [f64; 2],
    model: crate::model::Profile,
    fit: Fit,
    residual: f64,
) -> Intercept {
    let (y, rise) = fit.predict(pose);
    let margin = fit.error[fit.phase(pose.face)];
    let y = y + residual * margin;
    let [top, bottom] = fit.height;
    let ray = Ray {
        y,
        rise,
        seen: (top - margin..=bottom + margin).contains(&y),
        fitted: (fit.face[0]..=fit.face[1]).contains(&pose.face) && pose.lag <= 2,
        sampled: (top..=bottom).contains(&y),
    };
    let mut path = intersect(lamp, speed, ray, first, available, Some(model));
    path.height_error = (y - y.clamp(top, bottom)).abs() / margin.max(1.);
    // At the lamp's X, the hook may have cleared the top even when
    // the earlier swept path grazed the outer rectangle. Normalize
    // both vertical tails by the measured launch error for this pose.
    let center = y - f64::from(lamp.1) - rise * path.steps_to_lamp;
    path.center_error =
        [CORE[2] - center, center - CORE[3]].map(|error| error.max(0.) / margin.max(1.));
    path
}

/// Simulate a straight outward segment, terminated before any snap to a
/// settled hook. The slab solution is the union of consecutive tick sweeps.
#[cfg(test)]
pub(crate) fn intercept(
    lamp: (i32, i32),
    speed: f64,
    face: f64,
    feet: f64,
    first: f64,
    available: f64,
) -> Intercept {
    project(lamp, speed, face, feet, first, available, None)
}
pub(crate) fn project(
    lamp: (i32, i32),
    speed: f64,
    face: f64,
    feet: f64,
    first: f64,
    available: f64,
    learned: Option<(u32, crate::model::Profile)>,
) -> Intercept {
    if !face.is_finite() || !feet.is_finite() {
        return Intercept::default();
    }
    let (y, rise) = legacy(face, feet);
    let rise = learned.map_or(rise, |(schema, p)| {
        // launch() already conditions the slope on face height. In v6
        // hook_dy describes the mix of observed transfer poses. Adding
        // its shift again biases every trajectory as visibility changes.
        // Preserve the original centering only for pinned older policies.
        if schema >= 6 {
            rise
        } else {
            rise + p.hook_dy - 28.
        }
    });
    let upper_error = learned
        .and_then(|(_, p)| p.measured)
        .map_or(0., |fit| fit.outward_error[1]);
    let ray = Ray {
        y,
        rise,
        seen: (260. - upper_error..=375.).contains(&y),
        fitted: (311.0..=413.).contains(&face),
        sampled: y >= 260.,
    };
    intersect(lamp, speed, ray, first, available, learned.map(|(_, p)| p))
}

fn intersect(
    lamp: (i32, i32),
    speed: f64,
    ray: Ray,
    first: f64,
    available: f64,
    profile: Option<crate::model::Profile>,
) -> Intercept {
    let Ray {
        y,
        rise: vy,
        seen,
        fitted,
        sampled,
    } = ray;
    let step = speed / 60.;
    let (offset, vx) = profile.map_or((76., 38.), |p| (p.launch_dx, p.hook_dx));
    let origin = [
        f64::from(ROOT_X - lamp.0) + offset + step * first,
        y - f64::from(lamp.1),
    ];
    let travel = [vx + step, -vy];
    let end = (available - first).min(7.);
    let mut result = Intercept::default();
    if end < 0.
        || !end.is_finite()
        || !y.is_finite()
        || !vy.is_finite()
        || !first.is_finite()
        || first < 1.
        || !available.is_finite()
        || !speed.is_finite()
        || speed <= 0.
    {
        return result;
    }
    // Minimum L-infinity separation from the outer box. On this
    // monotonically rightward, rising path its minimum is at an endpoint
    // or where the horizontal and vertical excesses are equal.
    let [x, relative_y] = origin;
    let [l, r, t, b] = OUTER;
    let [dx, vy] = travel;
    // The two diagonal constraints follow from eliminating time between
    // x + dx*t and y + vy*t at the top-left and bottom-right corners.
    // The remaining constraints clip the segment to its available time.
    let high = ((-vy * (l - x) + dx * (t - relative_y)) / (dx - vy))
        .max(t - relative_y)
        .max(l - x - dx * end);
    let low = ((-vy * (x - r) + dx * (relative_y - b)) / (dx - vy))
        .max(x - r)
        .max(relative_y + vy * end - b);
    result.excess = Some([high, low]);
    result.steps_to_lamp = -x / dx;
    result.separation = [
        0.,
        end,
        (l - x - t + relative_y) / (dx - vy),
        (r - x + b - relative_y) / (dx + vy),
    ]
    .into_iter()
    .map(|s| {
        let u = s.clamp(0., end);
        let (a, bottom) = (x + u * dx, relative_y + u * vy);
        (l - a).max(a - r).max(t - bottom).max(bottom - b).max(0.)
    })
    .fold(f64::INFINITY, f64::min);
    // Residuals can extend marginal support but never grant core credit.
    result.unsupported = !seen || !fitted;
    if seen && let Some((at, _)) = segment(origin, travel, OUTER, end) {
        result.hit = Hit::Marginal;
        result.ticks = first + at;
        // A swept-only crossing has less support than a measured tick
        // inside the inner region.
        if let Some((a, b)) = segment(origin, travel, CORE, end) {
            result.swept_inner = true;
            if sampled && a.ceil() <= b && fitted {
                result.hit = Hit::Core;
            }
        }
    }
    result
}

#[cfg(test)]
#[path = "../../tests/unit/physics/projectile.rs"]
mod tests;
