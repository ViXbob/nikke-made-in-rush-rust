//! Pooled fit from the original calibration. Regression replays use the
//! shipped coefficients. The fitter is tested on known synthetic flights.
use super::Model;
use std::ops::RangeInclusive;

// Outward-rounded observed ranges among flights ending on a visible floor.
pub(super) const JUMP_SPEED: RangeInclusive<f64> = 508.0..=878.0;
pub(super) const SWING_SPEED: RangeInclusive<f64> = 584.0..=977.0;
pub(super) const HOOK: RangeInclusive<f64> = 359.0..=523.0;
// Cross-validated p95 time error plus p95 callback interval, rounded up.
pub(super) const JUMP_MARGIN: f64 = 3. / 60.;
pub(super) const SWING_MARGIN: f64 = 4. / 60.;
pub(super) const CALIBRATED: Model = Model {
    floor_y: 591.000000,
    delay: 0.020247,
    jump_time: 0.502830,
    gravity: 5196.384497,
    swing_tail: 0.640328,
    swing_x: 138.448894,
    swing: [
        [489.962963, 1.259259],
        [513.542333, 1.162866],
        [519.375446, 1.084891],
        [512.665306, 1.003495],
        [493.297685, 0.927288],
        [461.081845, 0.877074],
        [416.416517, 0.723044],
        [372.895019, 0.173272],
        [329.967660, 0.388442],
        [282.876334, -0.031778],
        [280.733514, -0.187988],
        [302.054991, -0.045506],
        [304.759528, -0.218685],
        [350.766033, -0.363957],
        [432.398862, -0.195164],
        [481.592563, -0.112274],
        [589.000000, 0.000000],
    ],
};
