//! Commands and statistics shared by live capture and offline replay.
mod archive;
pub(crate) mod batch;
mod checks;
mod csv;
mod live;
mod play;
mod replay;

pub use checks::{check, check_space, snapshot};
pub use live::{CaptureOptions, run as live};
pub use play::{PlayOptions, run as play};
pub use replay::{ReplayOptions, run as replay};

pub(crate) const MAX_ATTEMPTS: u32 = 10;

use crate::recording::Sample;

#[derive(Default)]
struct KeyStats {
    focused: usize,
    down: usize,
    presses: usize,
    releases: usize,
}

impl KeyStats {
    fn observe(&mut self, sample: &Sample) {
        self.focused += usize::from(sample.space.is_some());
        self.down += usize::from(sample.space == Some(true));
        for change in &sample.changes {
            if change.down {
                self.presses += 1;
            } else {
                self.releases += 1;
            }
        }
    }

    fn report(self, legacy: bool) {
        if self.focused == 0 && self.presses + self.releases == 0 {
            println!("No Space observations for these frames.");
            return;
        }
        println!(
            "Space detected in {} of {} focused frames",
            self.down, self.focused
        );
        if !legacy {
            println!(
                "Space transitions: {} presses, {} releases",
                self.presses, self.releases
            );
        }
        if self.down + self.presses + self.releases == 0 {
            println!("No confirmed Space events. Key timing is unavailable for this clip.");
        }
    }
}

fn p99(mut values: Vec<u64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    values[(values.len() * 99).div_ceil(100) - 1] as f64 / 1000.0
}

#[cfg(test)]
#[path = "../../tests/unit/session/stats.rs"]
mod tests;
