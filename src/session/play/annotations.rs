//! Live observations and optional clips. The full archive has its own CPU worker.
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use super::damage::{ClipOptions, Clips};
use super::restart::Button;
use crate::control::{Decision, fresh};
use crate::model::batch::Audit;
use crate::physics::REFERENCE;
use crate::recording::Packet;
use crate::session::{archive::Archive, csv};
use crate::space::Change;
use crate::tracking::Tracker;
use crate::vision::{Scene, kind};

pub(super) struct Session {
    dir: PathBuf,
    runs: BufWriter<File>,
}

pub(super) struct Stop {
    pub reason: &'static str,
    pub last_key: Option<Change>,
}

impl Session {
    pub fn create(path: Option<PathBuf>) -> Result<Self> {
        let dir = match path {
            Some(path) => path,
            None => {
                let ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
                PathBuf::from(format!("recordings/play-{ms}-{}", std::process::id()))
            }
        };
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(&dir)
            .with_context(|| format!("need a new data directory at {}", dir.display()))?;
        // A replay can use a different policy snapshot. Record the
        // actual detector independently of the selected model.
        fs::write(
            dir.join("detector.id"),
            crate::model::detector().to_string(),
        )?;
        let runs = csv::create(
            &dir.join("runs.csv"),
            "attempt,stop_reason,key_down,last_key_us,verified_score",
        )?;
        println!("Live annotations in {}", dir.display());
        Ok(Self { dir, runs })
    }

    pub fn attempt(&self, attempt: u32) -> PathBuf {
        self.dir.join(format!("run-{attempt:02}"))
    }

    pub fn finish(&mut self, attempt: u32, stop: &Stop, score: Option<i32>) -> Result<()> {
        writeln!(
            self.runs,
            "{attempt},{},{},{},{}",
            stop.reason,
            stop.last_key.is_some_and(|k| k.down),
            field(stop.last_key.map(|k| k.at_us)),
            field(score)
        )?;
        self.runs.flush()?;
        Ok(())
    }
}

pub(super) struct Frame {
    pub capture_us: u64,
    pub observed_us: u64,
    pub processed_us: u64,
    pub focused: bool,
    pub starting: bool,
    pub clicked: Option<Button>,
    pub armed: bool,
    pub last_key: Option<Change>,
    pub decision: Decision,
    pub learning: Option<Decision>,
    pub scene: Scene,
    pub packet: Option<Packet>,
}

const HEADER: &str = concat!(
    "frame,capture_us,observed_us,processed_us,focused,starting,click,armed,key_down,last_key_us,",
    "state,action,reason,proposed_down,speed_px_s,anchor_x,landing_x,clear,rush,shield,magnet_visible,",
    "face_x,face_y,feet_x,feet_y,hook_x,hook_y,grounded,left,right,y,support,",
    "metres,gold,silver,hp_pct,rush_pct,fragments,total_score,training_restart,menu,",
    "scroll_px_s,visible_gold,visible_silver"
);

const FLIGHT: &str = concat!(
    "frame,capture_us,observed_us,launch_us,shot_us,shot_lamp,latched_us,fit_us,release_by_us,released_us,",
    "state,action,reason,armed,key_down,last_key_us,hook_view,projected_left,projected_right,",
    "hook_age_ms,feet_age_ms,cross_age_ms,overlap,rising,aligned,distinct,height_error,motion_error,",
    "target_id,target_samples,coast,margin_px,gap_choice,fire,selected,contact_ticks,miss_px,",
    "now_core,now_possible,now_unknown,wait_core,wait_possible,wait_unknown,delay_ticks"
);

fn field(value: Option<impl ToString>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

impl Frame {
    // Additional Phase 5.5 evidence is written by the worker, after
    // dispatch. Existing annotations and diagnostics keep their schemas.
    fn write_flight(&self, out: &mut impl Write, index: usize) -> Result<()> {
        let d = self.decision;
        let f = d.flight;
        let e = d.evidence;
        let h = e.support;
        let g = d.comparison.gap;
        let us = |t: Option<f64>| field(t.map(|v| (v * 1e6).round() as u64));
        let age =
            |t: f64| field((h.observed && t.is_finite()).then(|| format!("{:.2}", t * 1000.)));
        let (left, right) = h.projected.unzip();
        write!(
            out,
            "{index},{},{},{},{},{},{},{},{},{},",
            self.capture_us,
            self.observed_us,
            us(f.launch),
            us(f.shot.map(|p| p.0)),
            field(f.shot.and_then(|p| p.1)),
            us(f.latched),
            us(f.fit),
            us(f.release_by),
            us(f.released)
        )?;
        write!(
            out,
            "{:?},{:?},{},{},{},{},{:?},{},{},",
            d.state,
            d.action,
            d.reason,
            self.armed,
            self.last_key.is_some_and(|k| k.down),
            field(self.last_key.map(|k| k.at_us)),
            h.hook,
            field(left),
            field(right)
        )?;
        write!(
            out,
            "{},{},{},{},{},{},{},{},{},",
            age(h.hook_age),
            age(h.feet_age),
            age(h.cross_age),
            h.overlap,
            h.rising,
            h.aligned,
            h.distinct,
            field(h.height_error),
            field(h.motion_error)
        )?;
        write!(
            out,
            "{},{},{:?},{},{},{},{},{:.3},{:.2},",
            field(e.target),
            e.target_samples,
            g.coast,
            g.margin,
            g.reason,
            g.fire,
            g.selected,
            g.contact,
            g.miss
        )?;
        writeln!(
            out,
            "{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{}",
            g.now.core,
            g.now.possible,
            g.now.unknown,
            g.wait.core,
            g.wait.possible,
            g.wait.unknown,
            g.delay
        )?;
        Ok(())
    }

    pub fn submit(self, sender: &SyncSender<Self>) -> Result<()> {
        match sender.try_send(self) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                bail!("live annotation queue full, the final frame could not be saved")
            }
            Err(TrySendError::Disconnected(_)) => bail!("live annotation writer stopped"),
        }
    }

    fn write(&self, out: &mut impl Write, index: usize, tracker: &Tracker) -> Result<()> {
        let d = self.decision;
        let pose = d.frame;
        let s = &self.scene;
        let hud = |n: i32| field((n >= 0).then_some(n));
        let count = |kind| s.objects().iter().filter(|m| m.kind == kind).count();
        let (x, clear) = d.landing.unzip();
        write!(
            out,
            "{index},{},{},{},{},{},{},{},{},{},",
            self.capture_us,
            self.observed_us,
            self.processed_us,
            self.focused,
            self.starting,
            self.clicked.map(|b| format!("{b:?}")).unwrap_or_default(),
            self.armed,
            self.last_key.is_some_and(|k| k.down),
            field(self.last_key.map(|k| k.at_us))
        )?;
        write!(
            out,
            "{:?},{:?},{},{},{},{},{},{},{},{},{},",
            d.state,
            d.action,
            d.reason,
            d.action.down(),
            field(pose.motion.speed.map(|v| v.round() as i32)),
            field(d.anchor),
            field(x),
            field(clear),
            d.rush,
            d.shield,
            d.magnet_visible
        )?;
        for point in [pose.face, pose.feet, pose.hook] {
            let (x, y) = point.unzip();
            write!(out, "{},{},", field(x), field(y))?;
        }
        write!(
            out,
            "{},{},{},{},{},",
            pose.grounded(),
            s.edge.left,
            s.edge.right,
            s.edge.y,
            s.edge.support
        )?;
        write!(
            out,
            "{},{},{},{},{},{},{},{},{},",
            hud(s.metres),
            hud(s.gold),
            hud(s.silver),
            hud(s.hp),
            hud(s.rush),
            hud(s.fragments),
            hud(s.total_score),
            s.training_restart,
            s.menu
        )?;
        write!(
            out,
            "{},{},{},",
            field(tracker.scroll),
            count(kind::GOLD),
            count(kind::SILVER),
        )?;
        csv::write_plan(out, &d)?;
        writeln!(out, ",{},{}", s.objects().len(), s.overflow)?;
        Ok(())
    }
}

pub(super) struct Writer {
    annotations: JoinHandle<Result<Audit>>,
    archive: Option<Archive>,
}

impl Writer {
    pub fn start(
        dir: &Path,
        options: ClipOptions,
        save_frames: bool,
    ) -> Result<(SyncSender<Frame>, Self)> {
        let mut frames = csv::create(
            &dir.join("frames.csv"),
            &format!("{HEADER},{},objects,overflow", csv::PLAN),
        )?;
        let mut objects = csv::objects(&dir.join("objects.csv"))?;
        let trace_path = dir.join("diagnostics.csv");
        let flight_path = dir.join("flight.csv");
        let learn_path = dir.join("learning.csv");
        let mut clips = options
            .enabled()
            .then(|| Clips::new(dir, options))
            .transpose()?;
        // Bound the backlog to one second when each frame contains pixels.
        // A disk stall must never delay a key release.
        let (tx, rx) = mpsc::sync_channel::<Frame>(if save_frames || clips.is_some() {
            60
        } else {
            240
        });
        let (images, archive) = save_frames
            .then(|| Archive::start::<Arc<Packet>>(dir.join("frames.rush")))
            .transpose()?
            .unzip();
        let annotations = thread::Builder::new()
            .name("annotations".into())
            .spawn(move || {
                let mut tracker = Tracker::default();
                let mut trace = None;
                let mut flight = None;
                let mut learn = None;
                let mut audit = Audit::default();
                let mut count = 0;
                let mut marks = 0;
                for mut frame in rx {
                    let packet = frame.packet.take().map(Arc::new);
                    // Backpressure here preserves CSV indices. Only this worker
                    // can wait for compression, never the capture callback.
                    if let Some(images) = &images {
                        let image = packet.as_ref().context("missing live frame pixels")?;
                        images
                            .send(Arc::clone(image))
                            .map_err(|_| anyhow::anyhow!("recording worker stopped"))?;
                    }
                    tracker.update(&frame.scene, REFERENCE, frame.capture_us);
                    csv::write_objects(&mut objects, count, frame.capture_us, &tracker)?;
                    frame.write(&mut frames, count, &tracker)?;
                    if count == 0 && frame.decision.evidence.policy.tracking {
                        trace = Some(csv::create(&trace_path, csv::DIAGNOSTICS)?);
                        flight = Some(csv::create(&flight_path, FLIGHT)?);
                    }
                    if let Some(d) = frame.learning {
                        if count == 0 {
                            learn = Some(csv::create(&learn_path, csv::LEARNING)?);
                        }
                        if let Some(log) = &mut learn {
                            csv::write_learning(
                                log,
                                count,
                                frame.capture_us,
                                frame.observed_us,
                                &d,
                                &frame.scene,
                            )?;
                        }
                        audit.push(count, frame.capture_us, frame.observed_us, &d)?;
                        audit.tape.push(
                            &frame.scene,
                            frame.capture_us,
                            frame.observed_us,
                            frame.focused,
                            d.rush_face,
                        );
                    }
                    if let Some(log) = &mut flight {
                        frame.write_flight(log, count)?;
                    }
                    if let Some(log) = &mut trace {
                        csv::write_diagnostics(
                            log,
                            count,
                            frame.capture_us,
                            frame.observed_us,
                            &frame.decision,
                            None,
                        )?;
                    }
                    if let Some(clips) = &mut clips {
                        let gameplay = frame.focused
                            && !frame.starting
                            && frame.scene.fragments >= 0
                            && frame.scene.total_score < 0
                            && fresh(frame.capture_us, frame.processed_us);
                        clips.observe(count, &frame.scene, packet.filter(|_| gameplay))?;
                    }
                    count += 1;
                    marks += tracker.tracks.len();
                    if count % 60 == 0 {
                        objects.flush()?;
                        frames.flush()?;
                    }
                }
                objects.flush()?;
                frames.flush()?;
                if let Some(mut log) = trace {
                    log.flush()?;
                }
                if let Some(mut log) = flight {
                    log.flush()?;
                }
                if let Some(clips) = clips {
                    clips.finish()?;
                }
                if let Some(mut log) = learn {
                    log.flush()?;
                }
                println!("Saved {count} annotated frames and {marks} objects.");
                Ok(audit)
            })?;
        Ok((
            tx,
            Self {
                annotations,
                archive,
            },
        ))
    }

    pub fn finish(self) -> Result<Audit> {
        // Drain both queues even if one writer failed. Report the original
        // archive error before a secondary channel-disconnected error.
        let result = self.annotations.join();
        if let Some(archive) = self.archive {
            archive.finish()?;
        }
        result.map_err(|_| anyhow::anyhow!("live annotation writer panicked"))?
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/session/annotations.rs"]
mod tests;
