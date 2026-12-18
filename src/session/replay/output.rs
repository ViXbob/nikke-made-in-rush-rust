//! CSV files and per-frame diagnostics for the replay command.
use std::fs::File;
use std::io::{BufWriter, Write};

use anyhow::Result;

use super::ReplayOptions;
use crate::recording::Sample;
use crate::session::csv;
use crate::tracking::Tracker;
use crate::vision::{Scene, kind};

pub(super) struct FrameOutput {
    objects: Option<BufWriter<File>>,
    csv: Option<BufWriter<File>>,
    verbose: bool,
    legacy: bool,
}

impl FrameOutput {
    pub(super) fn open(options: &ReplayOptions, legacy: bool) -> Result<Self> {
        let objects = options
            .detections
            .as_deref()
            .map(csv::objects)
            .transpose()?;
        let header = concat!(
            "frame,capture_us,observed_us,space,left,right,y,support,match,space_events_us,",
            "metres,gold,silver,hp_pct,rush_pct,fragments,scroll_px_s,objects,overflow,total_score"
        );
        let csv = options
            .csv
            .as_deref()
            .map(|path| csv::create(path, header))
            .transpose()?;
        Ok(Self {
            objects,
            csv,
            verbose: options.step || options.frame.is_some(),
            legacy,
        })
    }

    pub(super) fn write(
        &mut self,
        index: usize,
        sample: &Sample,
        scene: &Scene,
        tracker: &Tracker,
        matches: bool,
    ) -> Result<()> {
        if let Some(out) = &mut self.objects {
            csv::write_objects(out, index, sample.timestamp_us, tracker)?;
        }
        if self.csv.is_none() && !self.verbose {
            return Ok(());
        }
        let edge = scene.edge;
        let key = match sample.space {
            None => "",
            Some(true) => "down",
            Some(false) if self.legacy => "not_detected",
            Some(false) => "up",
        };
        let events = sample
            .changes
            .iter()
            .map(|event| format!("{}@{}", if event.down { "down" } else { "up" }, event.at_us))
            .collect::<Vec<_>>()
            .join("|");
        if let Some(out) = self.csv.as_mut() {
            let val = |n: i32| if n < 0 { String::new() } else { n.to_string() };
            writeln!(
                out,
                "{index},{},{},{key},{},{},{},{},{matches},{events},{},{},{},{},{},{},{},{},{},{}",
                sample.timestamp_us,
                sample.observed_us,
                edge.left,
                edge.right,
                edge.y,
                edge.support,
                val(scene.metres),
                val(scene.gold),
                val(scene.silver),
                val(scene.hp),
                val(scene.rush),
                val(scene.fragments),
                tracker.scroll.map(|v| v.to_string()).unwrap_or_default(),
                scene.objects().len(),
                scene.overflow,
                val(scene.total_score)
            )?;
        }
        if self.verbose {
            if scene.total_score >= 0 {
                println!("Total score {}", scene.total_score);
            }
            let reading = |n: i32| {
                if n < 0 {
                    "--".to_owned()
                } else {
                    n.to_string()
                }
            };
            let gauge = if scene.rush >= 0 {
                format!("Rush {}%", scene.rush)
            } else if scene.hp >= 0 {
                format!("HP {}%", scene.hp)
            } else {
                "HUD unavailable".to_owned()
            };
            println!(
                "Distance {} m, gold {}, silver {}, {gauge}, fragments {}. {} objects.",
                reading(scene.metres),
                reading(scene.gold),
                reading(scene.silver),
                reading(scene.fragments),
                scene.objects().len()
            );
            for mark in scene.objects() {
                println!(
                    "{} {:?} {}..{} q{}",
                    kind::name(mark.kind),
                    mark.center(),
                    mark.left,
                    mark.right,
                    mark.quality
                );
            }
            println!(
                "frame {index} @ {} us, Space {}, events=[{events}], {edge:?}, matches={matches}",
                sample.timestamp_us,
                if key.is_empty() { "unobserved" } else { key }
            );
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<()> {
        for mut out in [self.csv, self.objects].into_iter().flatten() {
            out.flush()?;
        }
        Ok(())
    }
}
