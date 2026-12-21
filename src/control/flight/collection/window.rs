//! Expected pickup credit at the next distinct opportunity. A repeat
//! spends observation time without scrolling. A missed branch contributes
//! zero and its probability is never redistributed to surviving branches.
use crate::control::learning::Forecast;
use crate::physics::collection::{Cast, HOLD, Reward, TICKS};

const TICK: f64 = 1. / 60.;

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
        // A shortened shot is a fallback. When a full sweep is available,
        // value waiting for another full sweep. A partial reach can still
        // be priced on a later callback if the full window was lost.
        let short = self.adaptive && cast.ticks < TICKS;
        let next = if !short {
            (self.earliest >= HOLD + TICK).then_some(TICKS)
        } else {
            horizon(self.earliest - TICK, true)
        };
        r.wait_one = next.map_or(0., |ticks| value(1, ticks));
        if !weighted {
            r.wait = r.wait_one;
            r.wait_expected = r.wait_one;
            r.wait_probability = f64::from(next.is_some());
            return;
        }
        let available = if self.recent_heal {
            // Following HP recovery, landmark loss can precede the marker.
            [35. / 52.; 2]
        } else {
            usable(self.drop_px)
        };
        for step in 1..=4 {
            let delay = step as f64 * TICK;
            let projected_face = cast.face + cast.curve.feet_y(cast.elapsed + delay)
                - cast.curve.feet_y(cast.elapsed);
            if !(250. ..=420.).contains(&projected_face) {
                continue;
            }
            // Separate observation time from world displacement. Cost a
            // skipped step even when callbacks were very close together.
            let mut mass = [0.; TICKS + 1];
            // Temporary pose loss is not always terminal. The measured
            // median return was four ticks. Count only recoveries within
            // the 80 ms pose window, with a fresh horizon at that time.
            if step == 4
                && !self.recent_heal
                && let Some(ticks) = horizon(self.earliest - delay, short)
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
                        if let Some(ticks) = horizon(self.earliest - cost, short) {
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
