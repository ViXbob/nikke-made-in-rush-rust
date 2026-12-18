//! Rolling window on the annotation worker. Clip indices are offsets
//! into the corresponding run's frames.csv, even across dropped captures.
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;

use crate::control::STALE_US;
use crate::recording::{Packet, Recorder, create_output};
use crate::session::csv;

const BEFORE_US: u64 = 600_000;
const AFTER_US: u64 = 1_500_000;
const MAX_HISTORY: usize = 38;
const MAX_HITS: usize = 12;

#[derive(Args, Clone, Copy, Default)]
pub(super) struct ClipOptions {
    /// Save local gameplay clips around sudden HP drops alongside the CSVs.
    #[arg(long, conflicts_with = "no_data")]
    pub damage_clips: bool,
    /// Save local gameplay clips around sudden HP gains alongside the CSVs.
    #[arg(long, conflicts_with = "no_data")]
    pub healing_clips: bool,
}

impl ClipOptions {
    pub fn enabled(self) -> bool {
        self.damage_clips || self.healing_clips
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
    history: VecDeque<Packet>,
    previous: [i32; 2],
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

    fn reset(&mut self) -> Result<()> {
        self.history.clear();
        self.previous = [-1; 2];
        self.close()
    }

    pub fn observe(&mut self, frame: usize, hp: i32, packet: Option<Packet>) -> Result<()> {
        let Some(packet) = packet else {
            return self.reset();
        };
        let now = packet.sample.timestamp_us;
        if let Some(last) = self.history.back() {
            let dt = now.saturating_sub(last.sample.timestamp_us);
            if dt == 0 || dt > STALE_US {
                self.reset()?;
            }
        }
        if self.active.as_ref().is_some_and(|clip| now > clip.until) {
            self.close()?;
        }
        while self.history.len() >= MAX_HISTORY
            || self
                .history
                .front()
                .is_some_and(|p| now.saturating_sub(p.sample.timestamp_us) > BEFORE_US)
        {
            self.history.pop_front();
        }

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
                for p in &self.history {
                    writer.append(p)?;
                }
                self.active = Some(Clip {
                    writer,
                    file,
                    start: frame - self.history.len(),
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
        self.history.push_back(packet);
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.close()?;
        self.index.flush()?;
        println!("Saved clips for {} HP changes.", self.hits);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/session/damage.rs"]
mod tests;
