//! Offline-only geometry labels. A logged Transfer identifies a dispatch,
//! never an action for the controller or evidence of an attachment.
use super::{Attempt, Decision, Edge, Path, quantile, recovery, transfer};
use crate::{
    control::{STALE_US, fresh},
    physics::{
        launch::{self, Fit, Pose},
        projectile,
    },
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Write};

pub(super) const METHOD: &str = "outbound-transfer-v2";

#[derive(Default)]
pub(super) struct Samples {
    sessions: BTreeSet<u32>,
    runs: usize,
    dispatches: usize,
    poses: Vec<f64>,
    rays: Vec<Ray>,
}

struct Ray {
    id: (u32, u32, usize),
    face: f64,
    feet: f64,
    descent: f64,
    pair: transfer::Pair,
    tail: (i32, i32),
}

struct Label {
    id: (u32, u32, usize),
    pose: Pose,
    first: f64,
    rise: f64,
    steps: f64,
}

impl Ray {
    fn label(&self, geometry: &transfer::Geometry) -> Option<Label> {
        let (lag, skipped) = geometry.estimate(&self.pair)?;
        // A later slot can label lag but cannot label the first center.
        if skipped || lag > 2 {
            return None;
        }
        let first = f64::from(self.pair.a.y);
        let steps = (f64::from(self.tail.0 - self.pair.a.x) / geometry.hook_dx).round();
        let rise = (first - f64::from(self.tail.1)) / steps;
        (steps > 0. && rise > 0.).then_some(Label {
            id: self.id,
            pose: Pose {
                face: self.face,
                feet: self.feet,
                descent: self.descent,
                lag,
            },
            first,
            rise,
            steps,
        })
    }
}

impl Samples {
    pub fn observe(&mut self, run: &Attempt, ds: &[Decision]) {
        self.sessions.insert(run.id.session);
        self.runs += 1;
        for &i in &run.transfers {
            if ds[i].rush {
                continue;
            }
            self.dispatches += 1;
            let Some(Edge::Down(at)) = run.edges[i] else {
                continue;
            };
            let f = ds[i].frame;
            let Some((_, face)) = f.face else { continue };
            if !f.active || !run.armed[i] || !run.inputs[i].focus {
                continue;
            }
            self.poses.push(f64::from(face));
            let Some((_, feet)) = f.feet else { continue };
            let Some(end) = (i + 1..ds.len()).find(|&j| run.edges[j].is_some()) else {
                continue;
            };
            if !matches!(run.edges[end], Some(Edge::Up(_))) {
                continue;
            }
            let stages = recovery::stages(run, ds, i, end, at);
            let Some(first) = stages.outbound else {
                continue;
            };
            let stop = stages.settling.unwrap_or(end);
            let Some(pair) = transfer::pair(run, ds, i, stop, first) else {
                continue;
            };
            let mut earlier = None;
            let mut last = pair.target;
            for j in (0..i).rev() {
                let prev = ds[j].frame;
                if !prev.active || run.inputs[i].observed - run.inputs[j].observed > STALE_US {
                    break;
                }
                let Some(x) = recovery::lamp(&run.inputs[j].scene) else {
                    break;
                };
                if x == last {
                    continue;
                }
                let Some((_, y)) = prev.face else { break };
                if x < last || y >= face {
                    break;
                }
                let ticks = (f64::from(x - pair.target) * 60. / pair.speed)
                    .round()
                    .max(1.);
                let rate = f64::from(face - y) / ticks;
                if earlier.replace(rate).is_some() {
                    break;
                }
                last = x;
            }
            let Some(descent) = earlier.filter(|v| (5.0..=25.).contains(v)) else {
                continue;
            };
            let mut tail = (pair.b.x, pair.b.y);
            for (j, d) in ds.iter().enumerate().take(stop).skip(first + 1) {
                let v = &run.inputs[j];
                if !v.focus
                    || !run.armed[j]
                    || d.rush
                    || !d.frame.active
                    || !fresh(v.capture, v.observed)
                    || v.observed - run.inputs[i].observed > STALE_US
                {
                    break;
                }
                let Some((x, y)) = recovery::hook(&v.scene) else {
                    continue;
                };
                if x > tail.0 && y < tail.1 {
                    tail = (x, y);
                }
            }
            self.rays.push(Ray {
                id: (run.id.session, run.id.run, i),
                face: face.into(),
                feet: feet.into(),
                descent,
                pair,
                tail,
            });
        }
    }

    pub fn fit(&self, geometry: &transfer::Geometry, dir: &Path) -> Result<(Fit, Value)> {
        let labels: Vec<_> = self.rays.iter().filter_map(|r| r.label(geometry)).collect();
        ensure!(
            !labels.is_empty() && self.sessions.len() > 1,
            "missing measured launches"
        );
        let span = |v: &[f64]| [quantile(v, 0.), quantile(v, 1.)];
        let model = |omit: Option<u32>| -> Result<Fit> {
            let selected = labels.iter().filter(|l| Some(l.id.0) != omit);
            let [offset_coeff, rise_coeff] =
                launch::coefficients(selected.clone().map(|l| (l.pose, l.first, l.rise)))?;
            let range = |f: fn(&Label) -> f64| span(&selected.clone().map(f).collect::<Vec<_>>());
            let faces = selected.clone().map(|l| l.pose.face).collect::<Vec<_>>();
            Ok(Fit {
                through: *self.sessions.last().unwrap(),
                attempts: self.runs as u32,
                face: span(&self.poses),
                height: range(|l| l.first),
                descent: range(|l| l.pose.descent),
                rise: range(|l| l.rise),
                offset_coeff,
                rise_coeff,
                cuts: [quantile(&faces, 1. / 3.), quantile(&faces, 2. / 3.)],
                error: [0.; 3],
                samples: selected.count() as u32,
            })
        };
        let mut fit = model(None)?;
        let mut log =
            std::io::BufWriter::new(crate::recording::create_output(&dir.join("launch.csv"))?);
        writeln!(
            log,
            "session,run,frame,face,feet,descent,lag,first,rise,steps,old_first,old_rise,held_out_first,held_out_rise,fit_first,fit_rise"
        )?;
        let mut errors: [Vec<f64>; 3] = Default::default();
        let mut old = vec![];
        let mut held_out = vec![];
        for &s in &self.sessions {
            let fold = model(Some(s))?;
            for l in labels.iter().filter(|l| l.id.0 == s) {
                let p = l.pose;
                let (ref_y, ref_rise) = projectile::baseline(p);
                let (y, rise) = fold.predict(p);
                let (fy, fr) = fit.predict(p);
                writeln!(
                    log,
                    "{s},{},{},{},{},{},{},{},{},{},{ref_y},{ref_rise},{y},{rise},{fy},{fr}",
                    l.id.1, l.id.2, p.face, p.feet, p.descent, p.lag, l.first, l.rise, l.steps
                )?;
                let max_error = |a: f64, b: f64| {
                    (a - l.first)
                        .abs()
                        .max((a - l.first - l.steps * (b - l.rise)).abs())
                };
                old.push(max_error(ref_y, ref_rise));
                held_out.push(max_error(y, rise));
                errors[fit.phase(p.face)].push(max_error(y, rise));
            }
        }
        log.flush()?;
        ensure!(errors.iter().all(|v| !v.is_empty()), "missing launch phase");
        fit.error = errors.each_ref().map(|v| quantile(v, 0.95));
        ensure!(fit.valid(), "invalid fitted launch geometry");
        Ok((
            fit,
            json!({"method":METHOD,"runs":self.runs,"sessions":self.sessions,
            "dispatches":self.dispatches,"visible_faces":self.poses.len(),"outbound_pairs":self.rays.len(),
            "fit":fit,"phase_samples":errors.map(|v|v.len()),
            "endpoint_error_p95":{"reference":quantile(&old,0.95),"leave_session_out":quantile(&held_out,0.95)}}),
        ))
    }
}
