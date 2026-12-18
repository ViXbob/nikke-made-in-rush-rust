//! Dry-run trace. The only consumer of manual key edges is the scorer.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::{Result, ensure};

use crate::control::{Action, Controller, Decision, State};
use crate::physics::{self, Frame, Press};
use crate::recording::{self, Sample};
use crate::session::{csv, p99};
use crate::vision::{Scene, Size};

pub(super) struct Decisions {
    policy: Controller,
    csv: BufWriter<File>,
    frames: Vec<Frame>,
    manual: Vec<Press>,
    manual_down: bool,
    presses: Vec<(Press, Action)>,
    simple: Vec<(usize, f64)>,
    releases: usize,
    suspended: usize,
    held: bool,
    control_us: Vec<u64>,
}

impl Decisions {
    pub fn open(path: &Path, size: Size) -> Result<Self> {
        ensure!(
            size == physics::REFERENCE,
            "decisions require the calibrated 960 x 740 layout"
        );
        let mut csv = BufWriter::new(recording::create_output(path)?);
        writeln!(
            csv,
            "frame,observed_us,state,action,reason,down,speed_px_s,anchor_x,landing_x,clear,rush,shield,magnet_visible,{}",
            csv::PLAN
        )?;
        Ok(Self {
            policy: Controller::default(),
            csv,
            frames: Vec::new(),
            manual: Vec::new(),
            manual_down: false,
            presses: Vec::new(),
            simple: Vec::new(),
            releases: 0,
            suspended: 0,
            held: false,
            control_us: Vec::new(),
        })
    }

    pub fn observe(&mut self, scene: &Scene, sample: &Sample) -> Result<Decision> {
        let i = self.frames.len();
        let start = Instant::now();
        let d = self.policy.step(
            scene,
            sample.timestamp_us,
            sample.observed_us,
            sample.space.is_some(),
        );
        self.control_us.push(start.elapsed().as_micros() as u64);
        if d.action.press() {
            ensure!(!self.held, "duplicate press at frame {i}");
            self.presses.push((
                Press {
                    index: i,
                    time: d.frame.t,
                    release: None,
                },
                d.action,
            ));
            if d.action == Action::Jump
                && d.landing.is_some_and(|(_, clear)| clear)
                && let Some((duration, _)) =
                    d.frame.motion.speed.and_then(|v| physics::landing(v, None))
            {
                self.simple.push((i, d.frame.t + duration));
            }
        } else if d.action == Action::Release {
            ensure!(self.held, "duplicate release at frame {i}");
            self.presses.last_mut().unwrap().0.release = Some(d.frame.t);
            self.releases += 1;
        } else {
            ensure!(self.held == d.action.down(), "unbalanced hold at frame {i}");
        }
        self.held = d.action.down();
        if matches!(d.state, State::Suspended | State::GameOver) {
            ensure!(!self.held, "unsafe hold at frame {i}");
            self.suspended += 1;
        }
        self.frames.push(d.frame);
        for change in &sample.changes {
            let time = change.at_us as f64 * 1e-6;
            if change.down {
                self.manual.push(Press {
                    index: i,
                    time,
                    release: None,
                });
            } else if self.manual_down {
                self.manual.last_mut().unwrap().release = Some(time);
            }
            self.manual_down = change.down;
        }
        // Losing focus ends observation, without fabricating a release.
        self.manual_down &= sample.space.is_some();
        let (x, clear) = d.landing.unzip();
        let field = |v: Option<i32>| v.map(|x| x.to_string()).unwrap_or_default();
        write!(
            self.csv,
            "{i},{},{:?},{:?},{},{},{},{},{},{},{},{},{},",
            sample.observed_us,
            d.state,
            d.action,
            d.reason,
            self.held,
            field(d.frame.motion.speed.map(|v| v.round() as i32)),
            field(d.anchor),
            field(x),
            clear.map(|c| c.to_string()).unwrap_or_default(),
            d.rush,
            d.shield,
            d.magnet_visible
        )?;
        csv::write_plan(&mut self.csv, &d)?;
        writeln!(self.csv)?;
        Ok(d)
    }

    // Look ahead only after decisions are frozen. Test the terrain at
    // predicted contact, independent of the recorded player's foot pose.
    fn check_landings(&self) {
        let mut supported = 0;
        let mut missing = 0;
        for &(start, deadline) in &self.simple {
            let future = &self.frames[start..];
            let i = future.partition_point(|f| f.t < deadline);
            match future.get(i) {
                Some(f) if f.active && f.t - deadline <= 0.050 => {
                    if f.support.is_some() && f.laser_top.is_none() && !f.obstacle {
                        supported += 1;
                    } else {
                        println!(
                            "No clear platform at predicted contact for jump at frame {start}"
                        );
                    }
                }
                _ => missing += 1,
            }
        }
        println!(
            "Clear jump proposals: {supported}/{} with visible floor and no laser or obstacle at predicted contact, {missing} unobserved",
            self.simple.len()
        );
    }

    pub fn finish(mut self) -> Result<()> {
        self.csv.flush()?;
        println!(
            "Controller p99: {:.3} ms",
            p99(std::mem::take(&mut self.control_us))
        );
        println!(
            "Decision preview: {} frames, {} suspended or game over, {} presses, {} releases, held at end: {}",
            self.frames.len(),
            self.suspended,
            self.presses.len(),
            self.releases,
            self.held
        );
        if !self.frames.iter().any(|f| f.active) {
            println!(
                "No focused gameplay. Decision replay requires a recording with focus information."
            );
        }
        self.check_landings();
        let manual = physics::label(&self.frames, &self.manual);
        let mut comparable = 0;
        let mut releases = 0;
        for action in [Action::Jump, Action::Grapple, Action::Transfer] {
            let mut times: Vec<_> = manual
                .iter()
                .filter(|t| match action {
                    Action::Jump => t.action == physics::Action::Jump,
                    Action::Grapple => t.action == physics::Action::Grapple && !t.chain,
                    Action::Transfer => t.action == physics::Action::Grapple && t.chain,
                    _ => false,
                })
                .collect();
            let total = times.len();
            let mut count = 0;
            let mut errors = Vec::new();
            for &(press, _) in self.presses.iter().filter(|p| p.1 == action) {
                count += 1;
                if let Some((j, delta)) = times
                    .iter()
                    .enumerate()
                    .map(|(j, t)| (j, (press.time - t.down).abs()))
                    .filter(|&(_, dt)| dt <= 0.100)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                {
                    let trial = times.swap_remove(j);
                    if let (Some(up), Some(hold)) = (press.release, trial.hold) {
                        comparable += 1;
                        releases += usize::from((up - trial.down - hold).abs() <= 0.100);
                    }
                    errors.push(delta);
                }
            }
            errors.sort_by(f64::total_cmp);
            let median = if errors.is_empty() {
                "--".into()
            } else {
                let half = errors.len() / 2;
                let seconds = (errors[(errors.len() - 1) / 2] + errors[half]) / 2.;
                format!("{:.1} ms", seconds * 1000.)
            };
            println!(
                "{action:?}: {count} proposed, {total} classified manual, {} within 100 ms, median absolute difference {median}",
                errors.len()
            );
        }
        println!("Releases within 100 ms on matched presses: {releases}/{comparable}");
        let unknown = manual
            .iter()
            .filter(|p| p.action == physics::Action::Unconfirmed)
            .count();
        println!(
            "{unknown} unconfirmed manual presses excluded. Timing agreement cannot measure alternate outcomes."
        );
        Ok(())
    }
}
