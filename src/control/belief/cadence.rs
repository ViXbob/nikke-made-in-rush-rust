//! Forecast the next callback from consecutive measurements of world
//! progress. A repeat is a timing observation, never a new pose.
use super::{Frame, normalize};

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Cadence {
    // Rows conditioned on a repeat, a single tick, or a longer step.
    counts: [[f64; 4]; 3],
    previous: Option<usize>,
}

impl Cadence {
    pub fn observe(&mut self, f: Frame, dx: Option<i32>, sigma: f64, dt: f64) -> Option<u8> {
        let decay = (-dt.max(0.) / 0.8).exp();
        for count in self.counts.iter_mut().flatten() {
            *count *= decay;
        }
        let prev = self.previous.take();
        let speed = f.motion.speed.filter(|v| (400.0..=1150.0).contains(v))?;
        let ticks = |x: i32| (f64::from(x) * 60. / speed).round().clamp(0., 3.) as usize;
        let step = f.motion.step.map(ticks);
        let lamp = dx.map(ticks);
        // Do not train through an unknown or conflicting measurement.
        if step.zip(lamp).is_some_and(|(a, b)| a != b) {
            return None;
        }
        let next = lamp.or(step)?;
        if let Some(row) = prev
            && dt > 0.
            && dt <= 0.080
        {
            self.counts[row][next] += if lamp.is_some() {
                1.
            } else {
                1. / (1. + sigma)
            };
        }
        self.previous = Some(next.min(2));
        Some(next as u8)
    }

    pub fn weights(&self, fast: bool) -> [f64; 4] {
        // Adjacent same-lamp pairs from live-23 through live-25.
        // Pool long steps. Fall back to the marginal without a predecessor.
        let (prior, history) = if let Some(row) = self.previous {
            let transitions = if fast {
                [
                    [1., 198., 70., 0.],
                    [159., 1722., 201., 1.],
                    [227., 98., 0., 0.],
                ]
            } else {
                [
                    [7., 739., 792., 35.],
                    [576., 5721., 685., 23.],
                    [928., 543., 2., 0.],
                ]
            };
            (transitions[row], self.counts[row])
        } else {
            let marginal = if fast {
                [502., 2306., 327., 1.]
            } else {
                [1629., 7498., 1577., 64.]
            };
            (
                marginal,
                std::array::from_fn(|i| self.counts.iter().map(|row| row[i]).sum()),
            )
        };
        let p = normalize(prior);
        normalize(std::array::from_fn(|i| 3. * p[i] + history[i]))
    }
}
