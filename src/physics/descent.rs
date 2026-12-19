//! Short, independently scored time-to-floor estimate. It cannot
//! provide a trajectory for a high-speed attached swing.
use super::{Frame, ROOT_X};
use crate::control::learning::Forecast;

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
