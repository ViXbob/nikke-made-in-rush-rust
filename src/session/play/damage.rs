//! Rolling window on the annotation worker. Clip indices are offsets
//! into the corresponding run's frames.csv, even across dropped captures.
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use clap::Args;

use crate::control::STALE_US;
use crate::control::gauge::Gauge;
use crate::recording::{Packet, Recorder, create_output};
use crate::session::csv;
use crate::vision::Scene;

const BEFORE_US: u64 = 600_000;
const AFTER_US: u64 = 1_500_000;
const MAX_HISTORY: usize = 38;
const ENDING_US: u64 = 2_000_000;
const MAX_ENDING: usize = 122;
const MAX_HITS: usize = 12;

#[derive(Args, Clone, Copy, Default)]
pub(super) struct ClipOptions {
    /// Save local gameplay clips around sudden HP drops alongside the CSVs.
    #[arg(long, conflicts_with = "no_data")]
    pub damage_clips: bool,
    /// Save local gameplay clips around sudden HP gains alongside the CSVs.
    #[arg(long, conflicts_with = "no_data")]
    pub healing_clips: bool,
    /// Save the last two seconds of continuous gameplay even without an HP change.
    #[arg(long, conflicts_with = "no_data")]
    pub ending_clip: bool,
}

impl ClipOptions {
    pub fn enabled(self) -> bool {
        self.damage_clips || self.healing_clips || self.ending_clip
    }
}

struct Clip {
    writer: Recorder<BufWriter<File>>,
    file: String,
    start: usize,
    end: usize,
    until: u64,
    hits: Vec<(usize, i32, i32)>,
}

pub(super) struct Clips {
    options: ClipOptions,
    dir: PathBuf,
    index: BufWriter<File>,
    history: VecDeque<(usize, Arc<Packet>)>,
    previous: [i32; 2],
    gauge: Gauge,
    active: Option<Clip>,
    hits: usize,
}

impl Clips {
    pub fn new(dir: &Path, options: ClipOptions) -> Result<Self> {
        Ok(Self {
            options,
            dir: dir.to_owned(),
            index: csv::create(
                &dir.join("clips.csv"),
                "file,start_frame,end_frame,hit_frame,hit_in_clip,hp_before,hp_after",
            )?,
            history: VecDeque::new(),
            previous: [-1; 2],
            gauge: Gauge::default(),
            active: None,
            hits: 0,
        })
    }

    fn close(&mut self) -> Result<()> {
        if let Some(clip) = self.active.take() {
            clip.writer.finish()?;
            for (hit, before, after) in clip.hits {
                writeln!(
                    self.index,
                    "{},{},{},{hit},{},{before},{after}",
                    clip.file,
                    clip.start,
                    clip.end,
                    hit - clip.start
                )?;
            }
            self.index.flush()?;
        }
        Ok(())
    }

    pub fn observe(
        &mut self,
        frame: usize,
        scene: &Scene,
        packet: Option<Arc<Packet>>,
    ) -> Result<()> {
        let Some(packet) = packet else {
            // A result screen can be the last callback. Preserve only
            // preceding gameplay and never bridge a break on resumption.
            if !self.options.ending_clip {
                self.history.clear();
            }
            self.previous = [-1; 2];
            self.gauge = Gauge::default();
            return self.close();
        };
        let now = packet.sample.timestamp_us;
        if let Some((index, last)) = self.history.back() {
            let dt = now.saturating_sub(last.sample.timestamp_us);
            if index + 1 != frame || dt == 0 || dt > STALE_US {
                self.history.clear();
                self.previous = [-1; 2];
                self.gauge = Gauge::default();
                self.close()?;
            }
        }
        if self.active.as_ref().is_some_and(|clip| now > clip.until) {
            self.close()?;
        }
        let (limit, duration) = if self.options.ending_clip {
            (MAX_ENDING, ENDING_US)
        } else {
            (MAX_HISTORY, BEFORE_US)
        };
        while self.history.len() >= limit
            || self
                .history
                .front()
                .is_some_and(|(_, p)| now.saturating_sub(p.sample.timestamp_us) > duration)
        {
            self.history.pop_front();
        }

        let hp = self.gauge.observe(scene).unwrap_or(-1);
        // Normal drain is one point at a time. Two similar readings
        // exclude the sweeping gauge at startup and after a Rush wipe.
        let [older, before] = self.previous;
        self.previous = [before, hp];
        let damaged = self.options.damage_clips && before - hp >= 5;
        let healed = self.options.healing_clips && hp - before >= 5;
        let stable = older >= 0 && before >= 0 && older.abs_diff(before) <= 1;
        if self.hits < MAX_HITS && stable && hp >= 0 && (damaged || healed) {
            if self.active.is_none() {
                let event = if damaged { "damage" } else { "healing" };
                let file = format!("{event}-{frame:06}.rush");
                let out = BufWriter::new(create_output(&self.dir.join(&file))?);
                let mut writer = Recorder::new(out, packet.format)?;
                let mut start = frame;
                for (i, p) in &self.history {
                    if frame - i >= MAX_HISTORY || now - p.sample.timestamp_us > BEFORE_US {
                        continue;
                    }
                    start = start.min(*i);
                    writer.append(p)?;
                }
                self.active = Some(Clip {
                    writer,
                    file,
                    start,
                    end: frame,
                    until: now,
                    hits: Vec::new(),
                });
            }
            let clip = self.active.as_mut().unwrap();
            clip.hits.push((frame, before, hp));
            clip.until = now + AFTER_US;
            self.hits += 1;
        }
        if let Some(clip) = &mut self.active {
            clip.writer.append(&packet)?;
            clip.end = frame;
        }
        self.history.push_back((frame, packet));
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.close()?;
        self.index.flush()?;
        println!("Saved clips for {} HP changes.", self.hits);
        if self.options.ending_clip
            && let Some((start, first)) = self.history.front()
        {
            let path = self.dir.join(format!("ending-{start:06}.rush"));
            let out = BufWriter::new(create_output(&path)?);
            let mut writer = Recorder::new(out, first.format)?;
            for (_, p) in &self.history {
                writer.append(p)?;
            }
            writer.finish()?;
            println!(
                "Saved {} final gameplay frames to {}",
                self.history.len(),
                path.display()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/session/damage.rs"]
mod tests;
