//! Causal state for the opt-in planner. Timestamps are in observation
//! seconds. Repeated measurements cannot renew an estimate or a latch.
mod attachment;
mod cadence;
pub(super) use attachment::Visibility;
mod motion;
mod objects;

use super::{Action, Flight, Policy, next_anchor};
use crate::physics::{self, Frame};
use crate::vision::{Scene, kind::*};
use objects::{Objects, missed};

#[cfg(test)]
#[path = "../../tests/unit/control/belief.rs"]
mod tests;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Hook {
    #[default]
    Idle,
    Flying,
    Settling,
    Confirmed,
    Gone,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Estimate {
    pub(super) motion: Option<motion::Motion>,
    pub learned: Option<super::learning::Forecast>,
    pub support: attachment::Support,
    pub policy: Policy,
    pub progress: Option<u8>,
    pub last_repeat: Option<f64>,
    pub cadence: [f64; 4],
    pub sigma: f64,
    pub modes: [f64; 4],
    pub descending: bool,
    pub height: Option<f64>,
    pub age: f64,
    pub spread: f64,
    pub hook: Hook,
    pub latch: bool,
    pub exit: bool,
    pub hp: Option<i32>,
    pub blink: bool,
    pub recent_heal: bool,
    pub rush_exit: bool,
    pub matches: usize,
    pub missing: usize,
    pub target: Option<u32>,
    pub target_samples: u8,
    pub ambiguous: bool,
    pub projectile: bool,
}

// A scalar position/velocity filter with a symmetric 2x2 covariance.
// For Ade the coordinates are residuals about the current fitted curve.
#[derive(Default, Clone, Copy)]
struct Axis {
    t: f64,
    x: f64,
    v: f64,
    xx: f64,
    xv: f64,
    vv: f64,
}

impl Axis {
    fn at(self, t: f64, process: f64) -> Self {
        let dt = (t - self.t).max(0.);
        Self {
            t,
            x: self.x + self.v * dt,
            v: self.v,
            xx: self.xx + dt * (2. * self.xv + dt * self.vv) + process * dt,
            xv: self.xv + dt * self.vv,
            vv: self.vv + dt * process * 3600.,
        }
    }

    fn measure(&mut self, t: f64, x: f64, noise: f64, process: f64) {
        if self.xx == 0. || t - self.t > 0.1 || t <= self.t {
            *self = Self {
                t,
                x,
                xx: noise,
                vv: 1_000_000.,
                ..Self::default()
            };
            return;
        }
        let p = self.at(t, process);
        let residual = x - p.x;
        let innovation = p.xx + noise;
        if residual.abs() > 5. * innovation.sqrt() + 24. {
            *self = Self {
                t,
                x,
                xx: noise,
                vv: 1_000_000.,
                ..Self::default()
            };
            return;
        }
        let k = p.xx / innovation;
        let gain = p.xv / innovation;
        *self = Self {
            t,
            x: p.x + k * residual,
            v: p.v + gain * residual,
            xx: (1. - k) * p.xx,
            xv: (1. - k) * p.xv,
            vv: (p.vv - gain * p.xv).max(1.),
        };
    }
}

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Belief {
    motion: motion::Tracker,
    attachment: attachment::Attachment,
    objects: Objects,
    previous: Option<Frame>,
    last_repeat: Option<f64>,
    distinct: Option<Frame>,
    hooks: [Frame; 3],
    // Last jointly measured outbound hook and lamp. Kept separately
    // from the three consecutive contacts needed for a latch.
    outbound: Option<Frame>,
    // The measured body at the press, before a flash hides it.
    origin: Option<Frame>,
    horizontal: Axis,
    vertical: Axis,
    pose: Axis,
    curve: u8,
    cross_offset: Option<f64>,
    hp: Option<(i32, f64)>,
    damage_until: f64,
    healing_until: f64,
    last_rush: Option<f64>,
    shielded_contact: bool,
    modes: [f64; 4],
    existence: f64,
    cadence: cadence::Cadence,
    target: Option<u32>,
    target_samples: u8,
    hook: Hook,
}

fn normalize(p: [f64; 4]) -> [f64; 4] {
    let s = p.iter().sum::<f64>();
    if s > 0. { p.map(|v| v / s) } else { [0.25; 4] }
}

// Distinct observations can be two ticks apart on both sides of a
// latch. Enforce the speed bound per leg and verify relative motion
// against the same lamp for spans outside the ordinary fit.
fn settled(series: &[Frame; 3]) -> bool {
    if physics::attached(series) {
        return true;
    }
    let [a, _, f] = *series;
    if !a.hook_in_range() || f.t - a.t > 0.080 {
        return false;
    }
    series
        .windows(2)
        .all(|pair| follows_lamp(pair[0], pair[1], 2))
}

// The row alone cannot identify the lamp. The first row sample can
// still be approaching contact (live-38/3, 11226). Allow one measured
// outbound step there only when both following contacts are visible.
// The final leg must move left and preserve the lamp-relative offset.
fn supported_contact(
    series: &[Frame; 3],
    profile: &crate::model::Profile,
    start: Option<f64>,
    rush: bool,
) -> bool {
    let [a, b, c] = *series;
    if start.is_some_and(|t| a.t < t)
        || !(a.t < b.t && b.t < c.t)
        || b.hook.zip(c.hook).is_none_or(|(u, v)| u.0 <= v.0)
    {
        return false;
    }
    let reach = profile.hook_offset + profile.hook_drift;
    let snap = b.anchor.is_some() && c.anchor.is_some();
    let mut previous = None;
    let mut measured = 0;
    for (i, f) in series.iter().enumerate() {
        let Some(((x, _), lamp)) = f.hook.zip(f.anchor) else {
            continue;
        };
        let offset = f64::from(lamp - x);
        let approach = if i == 0 && snap { profile.hook_dx } else { 0. };
        if !(-reach..=reach + approach).contains(&offset) {
            return false;
        }
        if let Some((j, before, delta, allowance)) = previous {
            let shift = before - lamp;
            let drift = profile.hook_drift * (i - j) as f64;
            if !(1..=55 * (i - j) as i32).contains(&shift)
                || !(-drift..=drift + allowance).contains(&(delta - offset))
            {
                return false;
            }
        }
        previous = Some((i, lamp, offset, approach));
        measured += 1;
    }
    // Rush wipes can hide the lamp after the initial contact. An
    // unobserved lamp or a predicted hook cannot supply the witness.
    measured >= if rush { 1 } else { 2 }
}

// In Rush the hook center can sit a few pixels above the normal row
// until after it leaves acquisition range. Prefer ordinary confirmation
// whenever either prior contact already qualified.
fn rush_settled(series: &[Frame; 3], start: f64) -> bool {
    let [a, b, f] = *series;
    a.t >= start
        && f.t - start <= 0.210
        && f.t - a.t <= 0.080
        && a.hook.is_some_and(|(x, y)| x >= 330 && y < 286)
        && !b.hook_in_range()
        && b.hook.is_some_and(|(_, y)| y <= 290)
        && f.hook.is_some_and(|(x, y)| x < 330 && y.abs_diff(288) <= 2)
        && follows_lamp(a, b, 4)
        && follows_lamp(b, f, 4)
}

pub(super) fn follows_lamp(p: Frame, q: Frame, tolerance: u32) -> bool {
    let (Some((x, y)), Some((u, v)), Some(l), Some(m)) = (p.hook, q.hook, p.anchor, q.anchor)
    else {
        return false;
    };
    p.active
        && q.active
        && p.t < q.t
        && (4..=55).contains(&(x - u))
        && (4..=55).contains(&(l - m))
        && (x - u).abs_diff(l - m) <= 5
        && x.abs_diff(l) <= 75
        && u.abs_diff(m) <= 75
        && y.abs_diff(288) <= tolerance
        && v.abs_diff(288) <= tolerance
}

impl Belief {
    fn health(&mut self, scene: &Scene, t: f64, repeat: bool) -> Option<i32> {
        if scene.hp >= 0 && scene.rush < 0 && !repeat {
            if let Some((prev, seen)) = self.hp
                && t - seen <= 0.080
                && scene.hp > 0
            {
                if prev - scene.hp >= 5 {
                    self.damage_until = t + 2.;
                    self.healing_until = 0.;
                } else if prev > 0 && (5..=11).contains(&(scene.hp - prev)) {
                    self.healing_until = t + 0.20;
                }
            }
            self.hp = Some((scene.hp, t));
        } else if scene.rush >= 0 {
            self.healing_until = 0.;
        }
        let (hp, seen) = self.hp?;
        let age = t - seen;
        // Do not restore full health when the HUD is missing. Past a
        // brief dropout report uncertainty instead of a stale reading.
        (age <= 0.25).then_some((hp - (age * 2.).ceil() as i32).max(0))
    }

    // Test the first observation of a dispatched projectile against its
    // measured origin. Horizontal travel estimates the number of game
    // ticks already spent in flight. The response includes a partial tick.
    fn outbound_start(&self, f: Frame, flight: &Flight, x: i32, y: i32) -> bool {
        let Some((action, start)) = flight.held else {
            return false;
        };
        let Some(m) = flight.evidence.learned else {
            return false;
        };
        let Some(lamp) = f.anchor else { return false };
        let age = f.t - start;
        let launch = self.origin.unwrap_or(f);
        let Some(face) = launch.face.map(|v| v.1).or(launch.healing_y) else {
            return false;
        };
        let p = m.profile;
        let ticks = (f64::from(x - physics::ROOT_X) - p.launch_dx) / p.hook_dx;
        let recovery = p.recovery.filter(|_| m.schema >= 7);
        // Horizontal motion is quantized in game ticks. Within the
        // measured x residual, a one-pixel change in the center should
        // not manufacture a fractional tick of vertical travel.
        let ticks = if recovery.is_some()
            && ((ticks - ticks.round()) * p.hook_dx).abs() <= p.scroll_error
        {
            ticks.round()
        } else {
            ticks
        };
        let rise = recovery
            .filter(|_| action == Action::Grapple)
            .map_or(p.hook_dy, |r| r.initial_rise);
        let first_limit = recovery.map_or(0.100, |r| {
            ((r.first_us[usize::from(action == Action::Transfer)] + f64::from(m.interval_us))
                * 1e-6)
                .min(0.135)
        });
        let vertical_error = f64::from(y - face) - p.launch_dy + ticks * rise;
        // Each measured hook center is rounded to a pixel. Propagate the
        // half-pixel x and y intervals through the off-grid rise estimate.
        let off_grid = recovery.is_some() && ticks != ticks.round();
        let quantization = if off_grid {
            // Two vertical centers (face and hook) and one horizontal center.
            1. + 0.5 * rise / p.hook_dx
        } else {
            0.
        };
        // The transfer fit describes a shallower throw than the initial
        // grapple. Pool the latter's angle uncertainty at launch scale.
        let step_error = if action == Action::Grapple {
            p.launch_spread
        } else {
            p.measured.map_or(0., |fit| fit.outward_error[1])
        };
        matches!(action, Action::Grapple | Action::Transfer)
            && flight.swing.is_none()
            && !flight.evidence.ambiguous
            && flight
                .shot
                .is_none_or(|(at, id)| at == start && id.is_some() && id == flight.evidence.target)
            && launch.anchor.is_none_or(|before| lamp <= before)
            && (0.0..=first_limit).contains(&age)
            && (physics::ROOT_X..lamp).contains(&x)
            && y < face
            && ticks >= -p.launch_spread / p.hook_dx
            && ticks <= age * 60. + 1.
            // Travel residuals were measured on whole game steps. A
            // fractional first sighting still has one step of uncertainty.
            && vertical_error.abs() <= p.launch_spread + (if off_grid {ticks.ceil()}else{ticks}).max(0.) * step_error + quantization
    }

    fn observe_hook(
        &mut self,
        scene: &Scene,
        f: &mut Frame,
        flight: &Flight,
        apply: bool,
    ) -> (bool, bool, bool) {
        let shot = flight
            .held
            .filter(|(a, _)| matches!(a, Action::Grapple | Action::Transfer));
        let age = shot.map(|(_, t)| f.t - t);
        let prior = self.hooks[2];
        let tracked = flight
            .evidence
            .learned
            .filter(|p| p.profile.motion.is_some());
        let modern = tracked.filter(|m| m.schema >= 6);
        let recovery = modern.and_then(|m| m.profile.recovery.map(|r| (m, r)));
        let index = usize::from(matches!(shot, Some((Action::Transfer, _))));
        let ascent = recovery.map_or(0.100, |(m, r)| {
            ((r.settling_us[index] + f64::from(m.interval_us)) * 1e-6).min(0.135)
        });
        let interval = recovery.map_or(0.055, |(m, r)| {
            ((r.progress_us[index] + f64::from(m.repeat_us)) * 1e-6)
                .min(super::STALE_US as f64 * 1e-6)
        });
        // A planning-only mark has zero quality. The live observer sees
        // raw scenes, but replay callers must not inject a predicted
        // lamp or hook into the measured contact sequence either.
        let physical = |m: &crate::vision::Mark| modern.is_none() || m.quality > 0;
        let measured_lamp = |x: &i32| {
            modern.is_none()
                || scene
                    .objects()
                    .iter()
                    .any(|m| m.kind == ANCHOR && physical(m) && m.center().0 == *x)
        };
        f.anchor = f.anchor.filter(measured_lamp);
        self.origin = shot.and_then(|(_, start)| {
            self.origin
                .filter(|o| o.t == start)
                .or_else(|| self.previous.filter(|o| o.t == start))
        });
        let multi = scene
            .objects()
            .iter()
            .filter(|m| m.kind == ANCHOR && physical(m))
            .nth(1)
            .is_some();
        let previous = self.outbound.filter(|a| {
            tracked.is_some()
                && shot.is_some_and(|(_, t)| a.t >= t)
                && f.t > a.t
                && f.t - a.t <= interval
                && age.is_some_and(|v| v <= ascent)
        });
        let partial = (prior.hook.is_none() || prior.anchor.is_none()) && previous.is_some();
        let last = previous
            .filter(|p| partial || p.t == prior.t)
            .unwrap_or(prior);
        let matched = tracked.and_then(|m| {
            f.anchor?;
            physics::projectile::lamp(
                scene,
                last.anchor?,
                f.motion.speed?,
                if partial || f.t - last.t > 1. / 60. {
                    None
                } else {
                    f.motion.step
                },
                f.t - last.t,
                m.profile.scroll_error,
                m.noise,
            )
            .filter(measured_lamp)
        });
        let resolve = tracked.is_some() && (multi || partial);
        let current = if resolve { matched } else { f.anchor };
        let mut best = None;
        let mut projectile = false;
        let mut tie = false;
        let row_slack = if scene.rush > 0 { 4 } else { 2 };
        for m in scene
            .objects()
            .iter()
            .filter(|m| m.kind == HOOK && physical(m))
        {
            let (x, y) = m.center();
            let mut cost = 0;
            let mut rising = false;
            // The calibrated row belongs only to contact. Outgoing marks
            // anywhere else require launch geometry or motion support.
            let contact = y.abs_diff(288) <= row_slack;
            if let Some((u, v)) = last.hook {
                let elapsed = f.t - last.t;
                rising = age.is_some_and(|a| a <= ascent)
                    && elapsed <= interval
                    && (1..=80).contains(&(x - u))
                    && (1..=55).contains(&(v - y))
                    && f.anchor.is_some_and(|lamp| x < lamp)
                    && ((x - u) * 27 - (v - y) * 38).abs() <= 500;
                let px = self.horizontal.at(f.t, 1800.);
                let py = self.vertical.at(f.t, 1000.);
                cost = (f64::from(x) - px.x).abs() as i32 + (f64::from(y) - py.x).abs() as i32;
                // Outbound motion advances with the playfield. After a
                // duplicate the last distinct sample may be several
                // callbacks old even though only one game step elapsed.
                let calibrated = flight
                    .evidence
                    .learned
                    .is_some_and(|m| m.profile.measured.is_some());
                let supported = if x > u
                    && y < v
                    && let Some(m) = flight.evidence.learned
                    && let Some(fit) = m.profile.measured
                    && let Some((before, lamp)) = last.anchor.zip(current)
                    && before > lamp
                    && !flight.evidence.ambiguous
                    && (!multi || matched.is_some())
                    && let Some(speed) = f.motion.speed.filter(|v| *v > 0.)
                {
                    let p = m.profile;
                    let shift = f64::from(before - lamp);
                    let ticks = (shift * 60. / speed).round().max(1.);
                    let dx = (f64::from(x - u) - p.hook_dx * ticks).abs();
                    let grapple = recovery.filter(|_| index == 0).map(|(_, r)| r);
                    let dy = (f64::from(v - y)
                        - grapple.map_or(p.hook_dy, |r| r.initial_rise) * ticks)
                        .abs();
                    let consistent = (shift - speed * ticks / 60.).abs()
                        <= p.scroll_error * ticks.sqrt() + m.noise;
                    cost = (dx + dy).round() as i32;
                    let rise_error =
                        if modern.is_some() && matches!(shot, Some((Action::Grapple, _))) {
                            grapple.map_or(p.launch_spread, |r| r.rise_error)
                        } else {
                            fit.outward_error[1]
                        };
                    let plausible = consistent
                        && dx <= fit.outward_error[0] * ticks + p.scroll_error
                        && dy <= rise_error * ticks;
                    rising = plausible
                        && age.is_some_and(|age| age <= ascent)
                        && x > u
                        && y < v
                        && x < lamp
                        && last.t >= shot.map_or(f.t, |(_, t)| t);
                    plausible
                } else {
                    !calibrated && cost <= 100
                };
                // A repeat may keep an observed shot alive for its original
                // deadline. It must never count as another rising sample.
                let repeated = !partial
                    && (x, y) == (u, v)
                    && self.hook == Hook::Flying
                    && age.is_some_and(|a| a <= ascent)
                    && elapsed <= 0.05
                    && f.anchor == last.anchor
                    && f.healing_y == last.healing_y;
                if resolve && !supported {
                    rising = false;
                }
                if let Some(measurement) = modern {
                    let p = measurement.profile;
                    let same = flight.shot.is_none_or(|(start, id)| {
                        id.is_some() && id == flight.evidence.target && last.t >= start
                    });
                    let coherent = rising && supported && flight.swing.is_none() && same;
                    let duplicate = repeated
                        && measurement.recent(elapsed)
                        && !flight.evidence.ambiguous
                        && same;
                    // A measured ascending leg with a briefly obscured lamp
                    // can be retained for association only. Do not label it
                    // a projectile advance or use it to confirm contact.
                    let (rise, spread) = recovery.filter(|_| index == 0).map_or(
                        (p.hook_dy, p.measured.map_or(0., |fit| fit.outward_error[1])),
                        |(_, r)| (r.initial_rise, r.rise_error),
                    );
                    let partial_leg = f.anchor.is_none()
                        && scene.find(ANCHOR).is_none()
                        && !partial
                        && same
                        && last.anchor.is_some_and(|l| x < l)
                        && self.hook == Hook::Flying
                        && age.is_some_and(|a| a <= ascent)
                        && elapsed > 0.
                        && elapsed <= interval
                        && (f64::from(x - u) - p.hook_dx).abs() <= p.scroll_error
                        && (f64::from(v - y) - rise).abs() <= spread;
                    if !contact && !coherent && !duplicate && !partial_leg {
                        continue;
                    }
                    rising = coherent || duplicate;
                } else if y < 238 && !repeated && (!rising || !supported) {
                    continue;
                }
            } else if let Some(measurement) = modern {
                // A rising launch can begin on the settling row while
                // still far in front of the lamp (live-30/4, 4445).
                // Use the same measured launch test as any other row.
                let p = measurement.profile;
                let approaching = f
                    .anchor
                    .is_some_and(|lamp| f64::from(lamp - x) > p.hook_offset + p.hook_drift);
                if !contact || approaching {
                    rising = !multi && self.outbound_start(*f, flight, x, y);
                    if !contact && !rising {
                        continue;
                    }
                }
            } else if y < 238 {
                continue;
            }
            if x >= 330 && y.abs_diff(288) <= 2 && f.anchor.is_some_and(|u| u.abs_diff(x) <= 75) {
                cost /= 2;
            }
            if modern.is_some() && best.is_some_and(|(score, _)| score == cost) {
                tie = true;
            }
            if best.is_none_or(|(score, _)| cost < score) {
                tie = false;
                best = Some((cost, (x, y)));
                projectile = rising;
            }
        }
        if tie {
            best = None;
            projectile = false;
        }
        if apply {
            f.hook = best.map(|(_, p)| p);
        } else if modern.is_some() {
            f.hook = f.hook.filter(|p| best.is_some_and(|(_, h)| h == *p));
        }
        let measured = if resolve && multi && last.anchor.is_none() {
            next_anchor(scene).filter(measured_lamp)
        } else {
            current
        };
        if tracked.is_some() {
            self.outbound = if shot.is_none() || flight.swing.is_some() {
                None
            } else if f.hook.is_none() || f.hook == last.hook || f.anchor.is_none() {
                previous
            } else {
                measured.map(|x| Frame {
                    anchor: Some(x),
                    ..*f
                })
            };
        }
        let mut exit = false;
        let mut latch = false;
        if let Some((x, y)) = f.hook {
            if prior.hook != f.hook {
                self.horizontal.measure(f.t, x.into(), 4., 1800.);
                self.vertical.measure(f.t, y.into(), 4., 1000.);
                // An outbound dropout can span the snap to a lamp
                // already behind the forward acquisition range. Keep
                // its unique raw measurement for settlement only. The
                // next distinct pairs still have to follow that lamp.
                let anchor =
                    if modern.is_some() && partial && !multi && y.abs_diff(288) <= row_slack {
                        f.anchor
                    } else {
                        measured
                    };
                self.hooks.rotate_left(1);
                self.hooks[2] = Frame { anchor, ..*f };
                latch = settled(&self.hooks)
                    || (scene.rush > 0
                        && flight.swing.is_none()
                        && shot.is_some_and(|(_, start)| rush_settled(&self.hooks, start)));
                if latch
                    && multi
                    && let Some(m) = tracked
                {
                    // A crossing with the wrong lamp must not promote
                    // the independent hook-only settlement heuristic.
                    latch = matched.is_some_and(|lamp| {
                        f64::from(x.abs_diff(lamp)) <= m.profile.hook_offset + m.profile.hook_drift
                    });
                }
                if latch
                    && flight.swing.is_none()
                    && let Some(m) = modern
                {
                    latch = supported_contact(
                        &self.hooks,
                        &m.profile,
                        shot.map(|(_, start)| start),
                        scene.rush > 0,
                    );
                }
                self.hook =
                    if latch || (flight.swing.is_some() && physics::tracking_hook(&self.hooks)) {
                        Hook::Confirmed
                    } else if y.abs_diff(288) <= 2 && !(modern.is_some() && projectile) {
                        Hook::Settling
                    } else {
                        Hook::Flying
                    };
            } else if modern.is_none() && f.t - last.t <= 0.050 && age.is_some_and(|a| a <= ascent)
            {
                projectile = self.hook == Hook::Flying;
            }
        } else {
            if let (Some((x, y)), Some(lamp), Some(next)) = (last.hook, last.anchor, f.anchor) {
                let dx = lamp - next;
                // Component is about 28 px wide. Projecting its center
                // outside the viewport leaves too few columns to detect.
                exit = flight.swing.is_some()
                    && physics::tracking_hook(&self.hooks)
                    && f.t - last.t <= 0.065
                    && (1..=55).contains(&dx)
                    && y.abs_diff(288) <= 2
                    && x.abs_diff(lamp) <= 75
                    && x - dx <= 210;
            }
            self.hook = if shot.is_some() && age.is_some_and(|v| v <= 0.060) {
                Hook::Flying
            } else if last.hook.is_some() || flight.swing.is_some() {
                Hook::Gone
            } else {
                Hook::Idle
            };
            self.hooks = [Frame::default(); 3];
            self.horizontal = Axis::default();
            self.vertical = Axis::default();
        }
        (latch, exit, projectile)
    }

    fn curve(f: Frame, flight: &Flight) -> (u8, f64) {
        if let Some(s) = &flight.swing
            && let Some((p, _)) = s.prediction
        {
            return (2, p.feet_y(f.t - s.fit_time));
        }
        if flight.evidence.policy.continuity
            && let Some((start, p)) = flight.incoming
            && f.t - start < p.seconds
        {
            return (2, p.feet_y(f.t - start));
        }
        if let Some(t) = flight.launch
            && let Some((p, _)) = f.motion.speed.and_then(|v| physics::trajectory(v, None))
        {
            return (1, p.feet_y(f.t - t));
        }
        (0, 0.)
    }

    fn observe_pose(
        &mut self,
        f: Frame,
        flight: &Flight,
        blink: bool,
        repeat: bool,
        latched: bool,
        motion: Option<motion::Motion>,
    ) -> (Option<f64>, f64, f64, bool) {
        let (curve, model) = Self::curve(f, flight);
        if self.curve != curve {
            self.pose = Axis::default();
            self.curve = curve;
        }
        // Choose one height. The crosses, face and feet move together.
        let feet = f
            .feet
            .filter(|_| motion.is_none_or(|m| m.reliable_feet))
            .map(|p| f64::from(p.1));
        let cross = f.healing_y.map(f64::from);
        if !repeat
            && let (Some(a), Some(b)) = (feet, cross)
            && (a - b).abs() <= 65.
        {
            self.cross_offset = Some(
                self.cross_offset
                    .map_or(a - b, |k| k * 0.75 + (a - b) * 0.25),
            );
        } else if cross.is_none() {
            self.cross_offset = None;
        }
        let measurement = feet
            .or_else(|| f.face.map(|p| f64::from(p.1 + 35)))
            .or_else(|| cross.map(|c| c + self.cross_offset.unwrap_or(21.)));
        if !repeat {
            if let Some(y) = measurement {
                let variance = if feet.is_some() {
                    36.
                } else if f.face.is_some() {
                    144.
                } else {
                    625.
                };
                self.pose.measure(f.t, y - model, variance, 2200.);
                self.existence = 0.995;
            } else {
                self.existence = missed(
                    self.existence,
                    if blink || f.hook.is_some() {
                        0.20
                    } else {
                        0.92
                    },
                );
            }
        }
        let age = if self.pose.xx > 0. {
            (f.t - self.pose.t).max(0.)
        } else {
            1.
        };
        let p = self.pose.at(f.t, 2200.);
        let y = (age <= 0.080 && self.existence > 0.2).then_some(p.x + model);
        let descending = self.distinct.is_some_and(|d| match (d.face, f.face) {
            (Some((_, a)), Some((_, b))) => b > a,
            _ => d.healing_y.zip(f.healing_y).is_some_and(|(a, b)| b > a),
        });
        if !repeat {
            // State order is ground, jump, swing, released flight.
            // The control state sets transition priors, never a latch.
            let mut prior = self.modes.map(|v| v * 0.7 + 0.01);
            let mode = if flight.swing.is_some() && flight.held.is_none() {
                3
            } else if latched || flight.swing.is_some() {
                2
            } else if flight.launch.is_some() || flight.airborne {
                1
            } else {
                0
            };
            prior[mode] += 0.30;
            // Retained support is a consequence of the history. Feeding
            // it back as new contact would inflate the next posterior.
            let supported = motion.map_or_else(|| f.grounded(), |m| m.measured());
            if supported {
                prior[0] += 0.75;
            }
            let likelihood = if latched {
                [0., 0.02, 1., 0.01]
            } else if supported {
                [1., 0.08, 0.01, 0.08]
            } else if motion.map_or_else(
                || measurement.is_some() && f.feet.is_none_or(|p| p.1 < 565),
                |m| m.ascent || feet.is_some_and(|y| y < 565.),
            ) {
                [0.01, 1., 1., 1.]
            } else {
                [1.; 4]
            };
            self.modes = normalize(std::array::from_fn(|i| prior[i] * likelihood[i]));
        }
        (y, age, p.xx.sqrt(), descending)
    }

    pub fn observe(
        &mut self,
        scene: &Scene,
        frame: &mut Frame,
        flight: &Flight,
        sigma: f64,
        policy: Policy,
        estimate_motion: bool,
    ) -> Estimate {
        let dt = self.previous.map_or(0., |p| frame.t - p.t);
        let target = next_anchor(scene);
        let step = frame.motion.step;
        let world = self.objects.observe(scene, frame.t, step, sigma, target);
        let progress = self.cadence.observe(*frame, world.dx, sigma, dt);
        let repeat = self.previous.is_some_and(|p| {
            p.hook == frame.hook
                && p.face == frame.face
                && p.feet == frame.feet
                && p.healing_y == frame.healing_y
                && p.anchor == frame.anchor
                && p.support == frame.support
                && (progress == Some(0) || step == Some(0))
        });
        if repeat {
            self.last_repeat = Some(frame.t);
        }
        if scene.rush > 0 {
            self.last_rush = Some(frame.t);
        }
        let hp = self.health(scene, frame.t, repeat);
        // A shield can be spent on a laser without an HP change. The
        // ensuing invulnerability blink also hides the running pose.
        let shield = scene.find(BUBBLE).is_some();
        if self.shielded_contact && !shield && dt <= 0.05 && !repeat && scene.rush < 0 {
            self.damage_until = frame.t + 2.;
        }
        self.shielded_contact = shield
            && frame.grounded()
            && scene.objects().iter().any(|m| {
                matches!(m.kind, LASER | OBSTACLE)
                    && m.left < physics::ROOT_X + 60
                    && m.right > physics::ROOT_X - 60
            });
        let blink = frame.t < self.damage_until;
        let (latch, exit, projectile) = self.observe_hook(scene, frame, flight, policy.tracking);
        let support = if policy.continuity
            && flight
                .held
                .is_some_and(|(action, _)| matches!(action, Action::Grapple | Action::Transfer))
            && (latch || flight.swing.is_some())
        {
            let fit = flight
                .swing
                .as_ref()
                .and_then(|s| s.prediction.map(|(p, _)| (s.fit_time, p)));
            self.attachment.recovery = flight.evidence.learned.and_then(|m| m.profile.recovery);
            self.attachment.contact_bounds = flight.evidence.learned.and_then(|m| {
                m.profile.measured.map(|_| {
                    (
                        m.profile.hook_offset + m.profile.hook_drift,
                        m.profile.hook_row,
                        m.profile.row_error,
                    )
                })
            });
            // This is evidence about a previously confirmed swing only.
            // Neither a predicted step nor a stationary anchor is enough.
            let held_repeat = repeat
                && step == Some(0)
                && flight.swing.is_some()
                && self.hook == Hook::Confirmed
                && flight.evidence.learned.is_some_and(|m| m.schema >= 6);
            self.attachment.observe(scene, *frame, fit, held_repeat)
        } else {
            self.attachment = attachment::Attachment::default();
            Default::default()
        };
        let mut motion =
            estimate_motion.then(|| self.motion.observe(*frame, self.distinct, flight, repeat));
        let (height, age, spread, descending) =
            self.observe_pose(*frame, flight, blink, repeat, latch, motion);
        // Only a high-confidence ground mode can keep an approach alive
        // on indirect evidence. Never manufacture a landing from it.
        if let Some(estimate) = &mut motion
            && estimate.retained()
            && self.modes[0] < 0.9
        {
            estimate.contact = motion::Contact::Unknown;
        }
        let switched = self.target.zip(world.lamp).is_some_and(|(a, b)| a != b);
        self.target_samples = if world.lamp.is_none() || world.alternate.is_some() {
            0
        } else if switched || self.target.is_none() {
            1
        } else if world.dx.is_some_and(|dx| dx > 0) {
            self.target_samples.saturating_add(1)
        } else {
            self.target_samples
        };
        self.target = world.lamp;
        self.previous = Some(*frame);
        if !repeat {
            self.distinct = Some(*frame);
        }
        Estimate {
            motion,
            learned: None,
            support,
            policy,
            progress,
            last_repeat: self.last_repeat,
            cadence: self
                .cadence
                .weights(frame.motion.speed.is_some_and(|v| v >= 800.)),
            sigma: sigma.max(world.uncertainty),
            modes: self.modes,
            descending,
            height,
            age,
            spread,
            hook: self.hook,
            latch,
            exit,
            hp,
            blink,
            recent_heal: frame.t < self.healing_until,
            rush_exit: scene.rush == 0 && self.last_rush.is_some_and(|t| frame.t - t <= 0.5),
            matches: world.matches,
            missing: world.missing,
            target: world.lamp,
            target_samples: self.target_samples,
            ambiguous: world.alternate.is_some() || switched,
            projectile,
        }
    }
}
