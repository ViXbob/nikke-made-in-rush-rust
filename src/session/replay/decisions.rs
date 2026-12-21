//! Dry-run trace. The only consumer of manual key edges is the scorer.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::{Result, ensure};

use crate::control::{Action, Controller, Decision, Policy, State, learning::Player};
use crate::physics::{self, Frame, Press};
use crate::recording::{self, Sample};
use crate::session::{csv, p99};
use crate::vision::{Scene, Size};

pub(super) struct Decisions {
    policy: Player,
    learned_trace: Option<BufWriter<File>>,
    shadow: Option<Controller>,
    trace: Option<BufWriter<File>>,
    focus: Option<Vec<(u64, u64, bool)>>,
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
    collection_count: usize,
    coin_points: f64,
    prop_value: f64,
}

impl Decisions {
    pub fn open(path: &Path, size: Size, options: &super::ReplayOptions) -> Result<Self> {
        ensure!(
            size == physics::REFERENCE,
            "decisions require the calibrated 960 x 740 layout"
        );
        let focus = options.focus_log.as_deref().map(read_focus).transpose()?;
        let loaded = options.learning.load()?.zip(options.learning.mode());
        let learned_trace = options
            .learning_log
            .as_deref()
            .map(|path| csv::create(path, csv::LEARNING))
            .transpose()?;
        let trace = options
            .diagnostics
            .as_deref()
            .map(|p| csv::create(p, csv::DIAGNOSTICS))
            .transpose()?;
        let mut policy = Policy::predictive(options.phase55);
        policy.shadow = trace.is_some() && !options.phase55;
        let shadow = (trace.is_some()
            && (options.phase55
                || (loaded.is_some()
                    && options.learning.mode() != Some(crate::model::Mode::Shadow))))
        .then(|| {
            if loaded.is_some() {
                return Controller::new(Policy::predictive(true));
            }
            Controller::new(Policy {
                shadow: true,
                ..Policy::default()
            })
        });
        let mut csv = BufWriter::new(recording::create_output(path)?);
        writeln!(
            csv,
            "frame,observed_us,state,action,reason,down,speed_px_s,anchor_x,landing_x,clear,rush,shield,magnet_visible,{}",
            csv::PLAN
        )?;
        Ok(Self {
            policy: Player::new(policy, loaded),
            learned_trace,
            trace,
            shadow,
            focus,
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
            collection_count: 0,
            coin_points: 0.,
            prop_value: 0.,
        })
    }

    pub fn needs_rush_face(&self) -> bool {
        self.policy.needs_rush_face()
    }

    pub fn observe(&mut self, scene: &Scene, sample: &Sample, pixels: &[u8]) -> Result<Decision> {
        let i = self.frames.len();
        let focused = if let Some(log) = &self.focus {
            let Some(&(capture, observed, focus)) = log.get(i) else {
                anyhow::bail!("missing focus row {i}")
            };
            ensure!(
                (capture, observed) == (sample.timestamp_us, sample.observed_us),
                "recording and focus clocks differ at frame {i}"
            );
            focus
        } else {
            sample.space.is_some()
        };
        let start = Instant::now();
        let face = self.needs_rush_face()
            && crate::rush_pose::candidate(scene)
            && crate::rush_pose::measured(pixels);
        let (mut d, candidate) = self.policy.step_with_face(
            scene,
            sample.timestamp_us,
            sample.observed_us,
            focused,
            face,
        );
        d.timing_us[1] = start.elapsed().as_micros() as u64;
        self.control_us.push(d.timing_us[1]);
        if let Some(log) = &mut self.learned_trace {
            csv::write_learning(
                log,
                i,
                sample.timestamp_us,
                sample.observed_us,
                candidate.as_ref().unwrap_or(&d),
                scene,
            )?;
        }
        if let Some(log) = &mut self.trace {
            let prior = self
                .shadow
                .as_mut()
                .map(|p| p.step(scene, sample.timestamp_us, sample.observed_us, focused));
            csv::write_diagnostics(
                log,
                i,
                sample.timestamp_us,
                sample.observed_us,
                &d,
                candidate.as_ref().or(prior.as_ref()),
            )?;
        }
        if d.action == Action::Collect
            && let Some(r) = d.comparison.collection
        {
            self.collection_count += 1;
            self.coin_points += r.coins;
            self.prop_value += r.props;
        }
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
        if let Some(log) = &mut self.learned_trace {
            log.flush()?;
        }
        if let Some(log) = &mut self.trace {
            log.flush()?;
        }
        if let Some(log) = &self.focus {
            ensure!(log.len() == self.frames.len(), "extra focus rows");
        }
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
        if self.collection_count > 0 {
            println!(
                "Pickup forecast: {} casts, {:.1} estimated coin points, {:.1} prop value (score equivalent)",
                self.collection_count, self.coin_points, self.prop_value
            );
        }
        if !self.frames.iter().any(|f| f.active) {
            println!(
                "No focused gameplay. Decision replay requires a recording with focus information."
            );
        }
        self.check_landings();
        if self.focus.is_some() {
            return Ok(());
        }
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

// Read only identity, time and focus. Live archives intentionally omit Space.
fn read_focus(path: &Path) -> Result<Vec<(u64, u64, bool)>> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    ensure!(
        lines
            .next()
            .is_some_and(|s| s.starts_with("frame,capture_us,observed_us,processed_us,focused,")),
        "invalid live focus header"
    );
    lines
        .enumerate()
        .map(|(i, row)| {
            let mut parts = row.split(',');
            let mut field = || {
                parts
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing focus column on frame {i}"))
            };
            ensure!(
                field()?.parse::<usize>()? == i,
                "unexpected frame index {i}"
            );
            let c = field()?.parse()?;
            let t = field()?.parse()?;
            field()?;
            Ok((c, t, field()?.parse()?))
        })
        .collect()
}
