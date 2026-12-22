//! Raw, independent observations for an already settled shot. The next
//! forward target is a different track, especially at the left clip edge.
use super::{ANCHOR, Frame, HOOK, Scene};
use crate::physics::Prediction;
use crate::vision::Mark;

const EDGE: i32 = 209;
const TRACE: f64 = 0.080;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Visibility {
    #[default]
    Missing,
    Measured,
    Clipped,
    /// Unchanged measured component. Its support clock is still running.
    Repeated,
    Exited,
    Contradiction,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Support {
    pub observed: bool,
    pub hook: Visibility,
    pub hook_age: f64,
    pub feet_age: f64,
    pub cross_age: f64,
    pub previous_cross: Option<(f64, i32)>,
    pub first_cross: Option<(f64, i32)>,
    pub projected: Option<(i32, i32)>,
    pub overlap: bool,
    pub rising: bool,
    pub aligned: bool,
    pub distinct: bool,
    pub height_error: Option<f64>,
    pub motion_error: Option<f64>,
}

#[derive(Clone, Copy)]
struct Contact {
    lamp: i32,
    mark: Mark,
    // Bounds in lamp coordinates, frozen at the last unclipped sample.
    left: i32,
    right: i32,
    t: f64,
}

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Attachment {
    pub(super) recovery: Option<crate::model::Recovery>,
    pub(super) contact_bounds: Option<(f64, f64, f64)>,
    last: Option<Contact>,
    times: [Option<f64>; 3],
    exited: bool,
    feet: Option<(f64, (i32, i32))>,
    crosses: [Option<(f64, i32)>; 3],
    offset: Option<(f64, f64)>,
}

fn measured(scene: &Scene, f: Frame) -> Option<Mark> {
    scene
        .objects()
        .iter()
        .copied()
        .find(|m| m.kind == HOOK && Some(m.center()) == f.hook)
}

impl Attachment {
    fn hook(&mut self, scene: &Scene, f: Frame, out: &mut Support, repeat: bool) -> Visibility {
        let mark = measured(scene, f);
        let Some(prev) = self.last else {
            if let Some(hook) = mark
                && let Some(x) = f.anchor
                && hook.left > EDGE
                && self.contact_bounds.map_or_else(
                    || hook.center().0.abs_diff(x) <= 75 && hook.center().1.abs_diff(288) <= 2,
                    |(reach, row, slack)| {
                        f64::from(hook.center().0.abs_diff(x)) <= reach
                            && (f64::from(hook.center().1) - row).abs() <= slack
                    },
                )
            {
                self.last = Some(Contact {
                    lamp: x,
                    mark: hook,
                    left: hook.left - x,
                    right: hook.right - x,
                    t: f.t,
                });
                self.times[2] = Some(f.t);
                out.hook_age = 0.;
            }
            return Visibility::Missing;
        };
        out.hook_age = f.t - prev.t;
        if self.exited && mark.is_none() {
            return Visibility::Exited;
        }
        if out.hook_age > TRACE {
            self.last = None;
            self.times = [None; 3];
            return Visibility::Missing;
        }
        let mut lamps = scene
            .objects()
            .iter()
            .filter(|m| m.kind == ANCHOR)
            .map(|m| m.center())
            .filter(|&(x, y)| (0..=55).contains(&(prev.lamp - x)) && y.abs_diff(287) <= 5);
        let lamp = lamps.next().map(|p| p.0);
        if lamps.next().is_some() {
            return Visibility::Missing;
        }
        // A measured world displacement may explain the disappearance
        // of both components once. It cannot establish a new contact.
        let Some(x) = lamp.or_else(|| {
            f.motion
                .step
                .filter(|dx| (1..=55).contains(dx))
                .map(|dx| prev.lamp - dx)
        }) else {
            return Visibility::Missing;
        };
        let left = (x + prev.left).max(EDGE);
        let right = x + prev.right;
        out.projected = Some((left, right));
        let tracked = self.times[0].is_some_and(|t| prev.t - t <= TRACE);
        let Some(h) = mark else {
            if tracked && x < prev.lamp && right - left <= 22 && prev.lamp + prev.left <= EDGE + 20
            {
                self.exited = true;
                return Visibility::Exited;
            }
            return Visibility::Missing;
        };
        if lamp.is_none() || self.exited {
            return Visibility::Missing;
        }
        let clipped = left == EDGE;
        if h.center().1.abs_diff(288) > 2
            || h.left.abs_diff(left) > 5
            || h.right.abs_diff(right) > if clipped { 9 } else { 5 }
        {
            return Visibility::Contradiction;
        }
        // Clipping can compress a full step into a few pixels of
        // centroid movement. Once the measured component is tracked,
        // a duplicate must not have to prove that movement again.
        // Return before rotating times or touching the last real contact.
        if repeat && tracked && x == prev.lamp && h == prev.mark && out.hook_age > 0. {
            return Visibility::Repeated;
        }
        if x == prev.lamp || (h.left, h.right) == (prev.mark.left, prev.mark.right) {
            return Visibility::Missing;
        }
        let (l, r) = if clipped {
            (prev.left, prev.right)
        } else {
            (h.left - x, h.right - x)
        };
        self.last = Some(Contact {
            lamp: x,
            mark: h,
            left: l,
            right: r,
            t: f.t,
        });
        self.times.rotate_left(1);
        self.times[2] = Some(f.t);
        out.hook_age = 0.;
        if !self.times[0].is_some_and(|t| f.t - t <= TRACE) {
            Visibility::Missing
        } else if clipped {
            Visibility::Clipped
        } else {
            Visibility::Measured
        }
    }

    pub(super) fn observe(
        &mut self,
        scene: &Scene,
        f: Frame,
        fit: Option<(f64, Prediction)>,
        repeat: bool,
    ) -> Support {
        let mut out = Support {
            observed: true,
            hook_age: f64::INFINITY,
            ..Support::default()
        };
        out.hook = self.hook(scene, f, &mut out, repeat);
        if let Some(feet) = f.feet
            && self.feet.is_none_or(|(_, p)| p != feet)
        {
            self.feet = Some((f.t, feet));
        }
        out.feet_age = self.feet.map_or(f64::INFINITY, |(t, _)| f.t - t);
        let last = self.crosses[2];
        if let Some(y) = f.healing_y
            && last.is_none_or(|(_, prev)| prev != y)
        {
            let descending = usize::from(last.is_some_and(|(_, prev)| y > prev));
            if last.is_some_and(|(t, p)| {
                let dt = f.t - t;
                let allowed = self.recovery.map_or(55., |r| {
                    // Directional speeds account for multiple ticks. Pixel
                    // uncertainty and a single game tick cover callback jitter.
                    r.cross_speed[descending] * (dt + 1. / 60.)
                });
                !(0.0..=TRACE).contains(&dt) || f64::from(p.abs_diff(y)) > allowed
            }) {
                self.crosses = [None; 3];
                self.offset = None;
            }
            self.crosses.rotate_left(1);
            self.crosses[2] = Some((f.t, y));
            out.distinct = true;
            if let Some((_, foot)) = f.feet
                && f.face.is_some()
                && self.recovery.map_or_else(
                    || foot.abs_diff(y) <= 30,
                    |r| {
                        let matches = |i: usize| {
                            (f64::from(foot - y) - r.cross_offset[i]).abs() <= r.cross_spread[i]
                        };
                        matches(descending) || (last.is_none() && matches(1 - descending))
                    },
                )
            {
                let delta = f64::from(foot - y);
                self.offset = Some((
                    f.t,
                    self.offset.map_or(delta, |(_, d)| 0.75 * d + 0.25 * delta),
                ));
            }
        }
        out.previous_cross = self.crosses[1];
        out.first_cross = self.crosses[0];
        out.cross_age = self.crosses[2].map_or(f64::INFINITY, |(t, _)| f.t - t);
        out.overlap = self.offset.is_some_and(|(t, _)| f.t - t <= TRACE);
        if let [Some((a, u)), Some((_, v)), Some((b, y))] = self.crosses
            && b - a <= TRACE
            && out.cross_age <= 1. / 60.
            && f.healing_y == Some(y)
        {
            out.rising = u > v && v > y && u - y >= 5;
            // A measured cross is noisy during rotation. Compare both the
            // height and its change with the original, unshifted swing.
            out.aligned = fit.is_some_and(|(origin, p)| {
                let expected = p.feet_y(b - origin);
                let prior = p.feet_y(a - origin);
                let phase = usize::from(expected > prior);
                let base = self.recovery.map_or(21., |r| r.cross_offset[phase]);
                let aligned = f64::from(y) + self.offset.map_or(base, |(_, k)| k);
                out.height_error = Some(aligned - expected);
                out.motion_error = Some(f64::from(y - u) - (expected - prior));
                b - origin < p.seconds
                    && (aligned - expected).abs() <= 80.
                    && (f64::from(y - u) - (expected - prior)).abs() <= 45.
                    && (out.rising || (expected - prior >= -10. && y.abs_diff(v) <= 15))
            });
        }
        out
    }
}
