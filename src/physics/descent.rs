//! Short, independently scored time-to-floor estimate. It cannot
//! provide a trajectory for a high-speed attached swing.
use super::{Frame, ROOT_X};
use crate::control::learning::Forecast;

/// Descent can be observed after a missed apex. Only distinct, ordered
/// positions on a measured lamp supply displacement. Observation time
/// controls freshness even when presentation skips a game tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Measured {
    pub dy: f64,
    pub uncertainty: f64,
    pub curve: bool,
}

/// Forecast inputs, never measurements for a latch or ground contact.
/// The conditional face-to-feet and cross-to-face intervals are from
/// descending, non-Rush healing tracks in live-23..42.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Partial {
    pub face: i32,
    pub feet: i32,
    pub rate: f64,
    pub face_error: f64,
    pub feet_error: f64,
}

impl Partial {
    pub fn alternates(self) -> impl Iterator<Item = Option<Self>> {
        let offsets = |width: f64| {
            [-1., 0., 1.]
                .into_iter()
                .filter(move |side| width > 0. || *side == 0.)
                .map(move |side| (width * side) as i32)
        };
        offsets(self.face_error).flat_map(move |dy| {
            offsets(self.feet_error).filter_map(move |dh| {
                if (dy, dh) == (0, 0) {
                    return None;
                }
                let face = self.face + dy;
                let feet = if self.feet_error > 0. {
                    self.feet + dy + dh
                } else {
                    self.feet
                };
                Some((face < feet).then_some(Self { face, feet, ..self }))
            })
        })
    }

    pub fn healing(f: Frame, rate: f64) -> Option<Self> {
        let cross = f.healing_y?;
        let face = f.face.map_or(cross - 16, |(_, y)| y);
        let feet = f.feet.map_or(face + 27, |(_, y)| y);
        (face < feet && rate.is_finite() && rate > 0.).then_some(Self {
            face,
            feet,
            rate,
            face_error: if f.face.is_none() { 16. } else { 0. },
            feet_error: if f.feet.is_none() { 17. } else { 0. },
        })
    }
}

pub(crate) fn measure(
    samples: &[Frame; 3],
    m: Forecast,
    spread: f64,
    fit: Option<(super::Prediction, f64)>,
) -> Option<Measured> {
    let [a, b, f] = *samples;
    let profile = m.profile;
    let r = profile.recovery?;
    let (x, y) = f.face?;
    let y1 = b.face?.1;
    let dx = b.anchor? - f.anchor?;
    let dy = y - y1;
    let dt = f.t - b.t;
    let age = 3. * f64::from(m.interval_us) * 1e-6;
    let error = spread.max(1.) + m.noise;
    // Association uncertainty can exceed an entire tick after a repeat.
    // Resolve the tick only within the tighter of half a tick and the
    // measured scroll residual. Otherwise two phases remain plausible.
    let tolerance = (r.lamp_error + m.noise).min(profile.scroll_error + m.noise);
    // Across 489 confirmed training transfers with visible faces the
    // launch X interval was 266..307. The 488 advancing adjacent pairs
    // moved by at most 13 px laterally and 21 px per tick vertically.
    // Report wider observations only within their own uncertainty.
    let pose_x = 266.0 - error..=307.0 + error;
    if !(dt > 0. && dt <= age && m.speed > 0. && m.speed.is_finite())
        || !b.active
        || !f.active
        || f.hook.is_some()
        || b.hook.is_some()
        || f.grounded()
        || dx <= 0
        || dy <= 0
        || !pose_x.contains(&f64::from(x))
        || f64::from(x.abs_diff(b.face?.0)) > 13. + error
        || f.feet?.1 <= b.feet?.1
    {
        return None;
    }
    let leg = |travel: i32, seconds: f64, step: Option<i32>| {
        let ticks = (f64::from(travel) * 60. / m.speed).round();
        let bound = (tolerance * ticks.sqrt()).min(m.speed / 120.);
        (travel > 0
            && ticks >= 1.
            && ticks <= (seconds * 60.).ceil() + 1.
            && (f64::from(travel) - ticks * m.speed / 60.).abs() <= bound
            && step.is_none_or(|world| world > 0 && f64::from(world.abs_diff(travel)) <= bound))
        .then_some(ticks)
    };
    let steps = leg(dx, dt, f.motion.step)?;
    let last = f64::from(dy) / steps;
    // A short pair alone cannot identify the phase. Require positive
    // fitted descent over the same interval and movement above noise.
    let curve =
        fit.is_some_and(|(p, t)| t >= dt && t < p.seconds && p.feet_y(t) > p.feet_y(t - dt));
    let (rate, uncertainty) = if a.active && a.t < b.t && f.t - a.t <= age {
        let first = y1 - a.face?.1;
        if first <= 0 || a.hook.is_some() || a.feet?.1 >= f.feet?.1 {
            return None;
        }
        let n = leg(a.anchor? - b.anchor?, b.t - a.t, b.motion.step)?;
        let rate = f64::from(first + dy) / (n + steps);
        let err = (last - rate).abs() + error / (n + steps);
        (rate, err)
    } else if curve {
        (last, error / steps)
    } else {
        return None;
    };
    // Reject evidence that straddles zero or contradicts the trajectory.
    if rate <= uncertainty || rate > 21. + uncertainty || (!curve && fit.is_some()) {
        return None;
    }
    Some(Measured {
        dy: rate,
        uncertainty,
        curve,
    })
}

pub(crate) fn landing(samples: &[Frame; 3], m: Forecast) -> Option<(i32, i32, f64)> {
    let [a, b, f] = *samples;
    let p = m.profile;
    let y = f.feet?.1;
    if !m.fast_supported
        || !(356..580).contains(&y)
        || m.speed <= 0.
        || m.speed > p.max_descent_speed
        || b.feet?.1 >= y
        || a.feet?.1 > b.feet?.1
        || !(a.t < b.t && b.t < f.t)
        || f.t - a.t > p.settle_us * 1e-6
        || f.face.is_none()
    {
        return None;
    }
    let travel = a.anchor? - f.anchor?;
    if travel <= 0 || a.anchor? <= b.anchor? || b.anchor? <= f.anchor? {
        return None;
    }
    let steps = (f64::from(travel) * 60. / m.speed).round().max(1.);
    let rate = f64::from(y - a.feet?.1) / steps;
    let ticks = p.fall_ticks[crate::model::descent_bin(y)];
    // A local velocity pointing away from the landing, or incompatible
    // measured travel, cannot supply a fatal-coast classification.
    if rate <= 0.
        || (f64::from(travel) - m.speed / 60. * steps).abs()
            > p.scroll_error * steps.sqrt() + m.noise
    {
        return None;
    }
    let delta = (f64::from(591 - y) / rate - ticks).abs().min(p.fall_error);
    let margin = (m.speed / 60. * (p.fall_error + delta) + m.noise + p.hazard_margin).ceil() as i32;
    Some((
        ROOT_X + (m.speed / 60. * ticks).round() as i32,
        margin,
        ticks / 60.,
    ))
}

/// Distinct poses between release and the next press, training sessions
/// live-23..40 and manual 1..4. Use median increments at the center and
/// the observed lower/upper shoe increments for shared sensitivity runs.
/// One world step may span several callbacks. Repeats add no motion.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Released {
    pub face: f64,
    pub feet: f64,
    pub dy: f64,
}

pub(crate) fn released(
    phase: usize,
    face: f64,
    feet: f64,
    steps: usize,
    residual: f64,
) -> Released {
    // The tucked/extended shoe animations separate even at the same face Y.
    let slot = if residual < 0. {
        0
    } else if residual > 0. {
        2
    } else {
        1
    };
    let mut y = face;
    let mut shoe = feet;
    let mut dy = 0.;
    for i in 0..steps {
        let index = (phase + i).min(2);
        dy = [[14., 14., 14.], [13., 14., 14.], [14., 14., 14.]][index][slot];
        shoe += [[10., 12., 25.], [1., 9., 10.], [-2., -1., 1.]][index][slot];
        y += dy;
    }
    Released {
        face: y,
        feet: shoe,
        dy,
    }
}

/// First step from the earlier release phase, then continue along the
/// late swing. Quantiles from 404 distinct pre-press transitions.
pub(crate) fn early_release(face: f64, feet: f64, steps: usize, residual: f64) -> Released {
    if steps == 0 {
        return Released { face, feet, dy: 0. };
    }
    let (dy, shoe) = if residual < 0. {
        (16., 15.)
    } else if residual > 0. {
        (17., 30.)
    } else {
        (16., 20.)
    };
    if steps == 1 {
        return Released {
            face: face + dy,
            feet: feet + shoe,
            dy,
        };
    }
    released(0, face + dy, feet + shoe, steps - 1, residual)
}

#[cfg(test)]
#[path = "../../tests/unit/physics/descent.rs"]
mod tests;
