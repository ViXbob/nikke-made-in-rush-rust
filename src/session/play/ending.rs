//! Evidence for restarting a completed attempt. Zero alone also appears
//! during a fall. This never controls an in-flight action or key release.
use crate::control::STALE_US;
use serde::Serialize;

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Ending {
    last_us: Option<u64>,
    last_positive: Option<i32>,
    last_full_pose_us: Option<u64>,
    zero_since_us: Option<u64>,
    first_metres: Option<i32>,
    last_metres: Option<i32>,
}

impl Ending {
    pub fn observe(&mut self, now: u64, hp: Option<i32>, metres: i32, pose: bool) {
        if self
            .last_us
            .is_some_and(|t| !(1..=STALE_US).contains(&now.saturating_sub(t)))
            || hp.is_none()
        {
            *self = Self::default();
        }
        self.last_us = Some(now);
        if pose {
            self.last_full_pose_us = Some(now);
        }
        match hp {
            Some(0) => {
                self.zero_since_us.get_or_insert(now);
                if metres >= 0 {
                    self.first_metres.get_or_insert(metres);
                    self.last_metres = Some(metres);
                }
            }
            Some(v) if v > 0 => {
                self.last_positive = Some(v);
                self.zero_since_us = None;
                self.first_metres = None;
                self.last_metres = None;
            }
            _ => *self = Self::default(),
        }
    }

    pub fn depleted(self) -> bool {
        // Live-28..36: natural exhaustion showed 2.12–2.31 s at zero
        // with further travel. The fall animation can show a short
        // empty gauge but no travel. Reject missing or stale evidence.
        let Some(now) = self.last_us else {
            return false;
        };
        self.last_positive == Some(1)
            && self
                .zero_since_us
                .is_some_and(|t| now.saturating_sub(t) >= 2_000_000)
            && self
                .first_metres
                .zip(self.last_metres)
                .is_some_and(|(a, b)| b > a)
            && self
                .last_full_pose_us
                .is_some_and(|t| now.saturating_sub(t) <= STALE_US)
    }
}
#[cfg(test)]
#[path = "../../../tests/unit/session/ending.rs"]
mod tests;
