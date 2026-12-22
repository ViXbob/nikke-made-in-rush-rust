//! Pickup credit at the next distinct opportunity and its continuation. A repeat
//! spends observation time without scrolling. A missed branch contributes
//! zero and its probability is never redistributed to surviving branches.
mod stopping;
use crate::control::learning::Forecast;
use crate::physics::collection::{Cast, HOLD, Reward, TICKS};

const TICK: f64 = 1. / 60.;
const RECOVERY: usize = 4;

/// A displaced cast cannot be verified from the old pickup HUD. Only
/// change timing for a prop still clear of the body after the longest
/// priced callback recovery plus one complete cast.
pub(super) fn can_retime(
    scene: &crate::vision::Scene,
    r: Reward,
    m: &Forecast,
    speed: f64,
) -> bool {
    use crate::{physics::ROOT_X, vision::kind::*};
    if r.props < r.coins.max(m.profile.gold) {
        return false;
    }
    let near = m.profile.pickup_radius + speed * (HOLD + RECOVERY as f64 * TICK);
    // Include only credited types. A distant, unrelated power-up cannot
    // authorize delaying a nearer item of the same or another paid type.
    let mut found = false;
    for item in scene.objects() {
        let value = match item.kind {
            CHOCOLATE => r.heal,
            FRAGMENT => r.fragment,
            SHIELD => r.shield,
            MAGNET => r.magnet,
            _ => continue,
        };
        if item.quality > 0 && value > 0. {
            found = true;
            if f64::from(item.center().0 - ROOT_X) <= near {
                return false;
            }
        }
    }
    found
}

// Observed callback latency quintile midpoints, in microseconds. Rows
// separate immediate and repeated observations, columns one vs multiple
// world advances. See the live-34..38 fit in docs/phase-6.0/README.md.
const LATENCY: [[[u32; 5]; 2]; 2] = [
    [
        [12782, 14673, 16526, 18316, 20949],
        [17979, 19169, 22844, 24270, 26776],
    ],
    [
        [22815, 27138, 29398, 30625, 31339],
        [29623, 31415, 32995, 34098, 35201],
    ],
];
// Near a turning point a one-pixel drop often reverses before the
// controller can fire. Use only the current and preceding face samples.
fn usable(drop_px: Option<i32>) -> [f64; 2] {
    match drop_px {
        Some(1) => [25. / 103., 7. / 16.],
        Some(2..) => [652. / 698., 75. / 84.],
        _ => [677. / 801., 82. / 100.],
    }
}

/// The swing margin already includes a callback allowance. Price only
/// complete outbound ticks and require support for all response delays.
pub(super) fn horizon(earliest: f64, adaptive: bool) -> Option<usize> {
    if earliest >= HOLD {
        return Some(TICKS);
    }
    let ticks = (earliest / TICK).floor() as usize;
    (adaptive && ticks >= 3).then_some(ticks)
}

pub(super) struct Window {
    pub earliest: f64,
    pub motion: Option<crate::physics::collection::trajectory::Motion>,
    pub adaptive: bool,
    pub recent_heal: bool,
    pub drop_px: Option<i32>,
}

impl Window {
    pub(super) fn compare(
        &self,
        scene: &crate::vision::Scene,
        m: &Forecast,
        cast: Cast,
        r: &mut Reward,
        weighted: bool,
    ) {
        let timing = m.transfer.expect("collection timing");
        let value = |step: usize, ticks| {
            let delay = step as f64 * TICK;
            Cast {
                ticks,
                response: timing.future[usize::from(step > 1)],
                ..cast
            }
            .reward(scene, m.profile, delay)
            .total()
        };
        // A prop may move into the early, more reliable part of the sweep
        // even as the final tick expires. Price exactly the surviving ticks.
        // Keep the historical full-sweep comparison for coin-only casts.
        let conditional = m
            .profile
            .collection
            .is_some_and(|s| s.conditional.is_some());
        let prop = conditional && r.props > 0.;
        let short = self.adaptive && (cast.ticks < TICKS || prop);
        // A short cast remains available now. Avoid repeatedly betting
        // a prop on a future cast shorter than the fitted outward interval.
        let future_ticks = |time| {
            horizon(time, short)
                .filter(|&ticks| !prop || ticks >= crate::physics::collection::OUTWARD)
        };
        let next = if !short {
            (self.earliest >= HOLD + TICK).then_some(TICKS)
        } else {
            future_ticks(self.earliest - TICK)
        };
        r.wait_one = next.map_or(0., |ticks| value(1, ticks));
        if !weighted {
            r.wait = r.wait_one;
            r.wait_expected = r.wait_one;
            r.wait_probability = f64::from(next.is_some());
            return;
        }
        if m.schema >= crate::model::STOPPING && conditional {
            stopping::compare(self, scene, m, cast, r, future_ticks);
            return;
        }
        let available = if self.recent_heal {
            // Following HP recovery, landmark loss can precede the marker.
            [35. / 52.; 2]
        } else {
            usable(self.drop_px)
        };
        for step in 1..=RECOVERY {
            let delay = step as f64 * TICK;
            let projected_face = cast.face + cast.curve.feet_y(cast.elapsed + delay)
                - cast.curve.feet_y(cast.elapsed);
            if !super::launch_height(m.schema, projected_face) {
                continue;
            }
            // Separate observation time from world displacement. Cost a
            // skipped step even when callbacks were very close together.
            let mut mass = [0.; TICKS + 1];
            // Temporary pose loss is not always terminal. The measured
            // median return was four ticks. Count only recoveries within
            // the 80 ms pose window, with a fresh horizon at that time.
            if step == RECOVERY
                && !self.recent_heal
                && let Some(ticks) = future_ticks(self.earliest - delay)
            {
                mass[ticks] = (1. - m.cadence[0]) * (1. - available[0]) * (111. / 124.)
                    + m.cadence[0] * (1. - m.after_repeat[0]) * (1. - available[1]) * (10. / 18.);
            }
            if step <= 3 {
                for (repeat, weight) in [m.cadence[step], m.cadence[0] * m.after_repeat[step]]
                    .into_iter()
                    .enumerate()
                {
                    let samples = LATENCY[repeat][usize::from(step > 1)];
                    for us in samples {
                        let cost = delay.max(f64::from(us) * 1e-6);
                        if let Some(ticks) = future_ticks(self.earliest - cost) {
                            mass[ticks] += weight * available[repeat] / samples.len() as f64;
                        }
                    }
                }
            }
            for (ticks, prob) in mass.into_iter().enumerate().filter(|(_, x)| *x > 0.) {
                let future = if step == 1 && next == Some(ticks) {
                    r.wait_one
                } else {
                    value(step, ticks)
                };
                if future >= m.profile.gold {
                    r.wait_probability += prob;
                    r.wait_expected += prob * future;
                }
            }
        }
        // Waiting must improve on SHOT under both the ordinary next
        // tick and the uncertain observation schedule. A profitable
        // skip alone must not postpone an already favorable press.
        r.wait = r.wait_one.min(r.wait_expected);
    }
}
