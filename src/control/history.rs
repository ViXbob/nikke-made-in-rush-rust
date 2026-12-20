//! Short-lived evidence for the controller. Raw detections and scroll
//! measurements never include predictions, even on a repeated image.
use crate::physics::{Frame, ROOT_X};
use crate::vision::{Mark, Scene, kind::*};

#[cfg(test)]
#[path = "../../tests/unit/control/history.rs"]
mod tests;

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
struct Heights {
    samples: [Option<(f64, i32)>; 2],
}

impl Heights {
    // Estimate the next position from two measured heights. A prediction
    // cannot refresh its own age or become a velocity sample.
    fn observe(&mut self, t: f64, y: Option<i32>, repeat: bool) {
        if let Some(y) = y
            && !(repeat && self.samples[1].is_some_and(|p| p.1 == y))
        {
            self.samples = [self.samples[1], Some((t, y))];
        }
    }

    fn predict(&self, t: f64) -> Option<i32> {
        let [Some((a, first)), Some((b, last))] = self.samples else {
            return None;
        };
        let (dt, age) = (b - a, t - b);
        if !(0.004..=0.080).contains(&dt) || !(0.0..=0.070).contains(&age) {
            return None;
        }
        let speed = (f64::from(last - first) / dt).clamp(-1500., 1500.);
        Some(last + (age * speed).round() as i32)
    }

    // A bad single observation must disagree with both the last real
    // position and its extrapolation. Give a dropped tick extra travel.
    fn outlier(&self, t: f64, measured: Option<i32>, predicted: Option<i32>) -> bool {
        let (Some(y), Some(expected), Some((last, prev))) = (measured, predicted, self.samples[1])
        else {
            return false;
        };
        y.abs_diff(expected) > 85 && f64::from(y.abs_diff(prev)) > 45. + 2000. * (t - last)
    }
}

#[derive(Default)]
pub(super) struct Estimate {
    pub feet: Option<i32>,
    pub healing: Option<i32>,
    pub recently_shielded: bool,
}

#[cfg_attr(test, derive(Clone))]
struct Hazard {
    mark: Mark,
    seen: f64,
    confirmed: bool,
    misses: u8,
}

#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct History {
    feet: Heights,
    healing: Heights,
    shield: Option<f64>,
    hazards: Vec<Hazard>,
}

impl History {
    pub fn reset_pose(&mut self) {
        self.feet = Heights::default();
    }

    pub fn observe(&mut self, frame: &mut Frame, shield: bool) -> Estimate {
        let t = frame.t;
        let repeat = frame.motion.step == Some(0);
        let estimate = Estimate {
            feet: self.feet.predict(t),
            healing: self.healing.predict(t),
            recently_shielded: shield || self.shield.is_some_and(|last| t - last <= 0.050),
        };
        if shield {
            self.shield = Some(t);
        }
        let feet = frame.face.and(frame.feet).map(|p| p.1);
        if self.feet.outlier(t, feet, estimate.feet) {
            frame.face = None;
            frame.feet = None;
        } else {
            self.feet.observe(t, feet, repeat);
        }
        if self.healing.outlier(t, frame.healing_y, estimate.healing) {
            frame.healing_y = None;
        } else {
            self.healing.observe(t, frame.healing_y, repeat);
        }
        estimate
    }

    // Carry only a previously moving, fully visible hazard across up to
    // two misses. Current terrain must still support it. Never extrapolate
    // landing surfaces, consumed pickups, hook contacts or a shot target.
    pub fn hazards(&mut self, scene: &Scene, frame: Frame) -> Option<Scene> {
        let step = frame.motion.step.unwrap_or_else(|| {
            self.hazards.clear();
            0
        });
        let mut supplemented = None;
        let mut fresh = Vec::new();
        for &mark in scene.objects().iter().filter(|m| {
            (m.kind == OBSTACLE || (m.kind == LASER && m.right - m.left >= 50))
                && m.left > ROOT_X
                && m.right < 746
        }) {
            let matched = self.hazards.iter().position(|h| {
                h.mark.kind == mark.kind
                    && h.mark.top.abs_diff(mark.top) <= 3
                    && (h.mark.left - step).abs_diff(mark.left) <= 5
                    && (h.mark.right - step).abs_diff(mark.right) <= 5
            });
            let confirmed = matched.is_some_and(|i| {
                let old = self.hazards.swap_remove(i);
                frame.t - old.seen <= 0.055
                    && (old.confirmed || (step >= 4 && old.mark.left - mark.left >= 4))
            });
            fresh.push(Hazard {
                mark,
                seen: frame.t,
                confirmed,
                misses: 0,
            });
        }
        for mut h in self.hazards.drain(..) {
            if !h.confirmed || h.misses >= 2 || frame.t - h.seen > 0.050 {
                continue;
            }
            let m = &mut h.mark;
            m.left -= step;
            m.right -= step;
            let overlaps = |other: &Mark| other.left < m.right - 8 && other.right > m.left + 8;
            if m.left <= ROOT_X + 30
                || !scene
                    .objects()
                    .iter()
                    .any(|p| p.kind == FLOOR && p.left <= m.left && p.right >= m.right)
                || scene
                    .objects()
                    .iter()
                    .any(|p| matches!(p.kind, GAP | OBSTACLE | LASER) && overlaps(p))
            {
                continue;
            }
            h.misses += 1;
            if step > 0
                && frame
                    .motion
                    .speed
                    .is_some_and(|s| (400.0..=1150.0).contains(&s))
            {
                supplemented
                    .get_or_insert_with(|| scene.clone())
                    .add_prediction(*m);
            }
            fresh.push(h);
        }
        self.hazards = fresh;
        supplemented
    }
}
