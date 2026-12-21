//! Full-archive regression. Both controllers consume the same CUDA
//! detections and the recorded focus flag. Actions are checked after stepping.
use super::*;
use crate::recording::Replay;
use crate::session::batch::{BatchReplay, DEFAULT_BATCH};
use crate::vision::cache;
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

#[path = "live/expectations.rs"]
mod expectations;
#[path = "phase55.rs"]
mod phase55;
#[path = "transfer.rs"]
mod transfer;

use expectations::RUNS;

#[test]
fn manifest_covers_every_retained_attempt() {
    let mut ids = RUNS.iter().map(|&(session, run, _, _)| (session, run));
    for (session, count) in [
        (23, 5),
        (24, 1),
        (25, 5),
        (26, 5),
        (27, 5),
        (28, 3),
        (29, 5),
        (30, 5),
        (31, 5),
        (32, 5),
    ] {
        for run in 1..=count {
            assert_eq!(ids.next(), Some((session, run)));
        }
    }
    assert!(ids.next().is_none());
    assert_eq!(RUNS.len(), 44);
    assert_eq!(RUNS.iter().map(|r| r.2).sum::<usize>(), 375_651);
}

struct Trace {
    predictive: bool,
    controller: Controller,
    pressed: Option<u64>,
}

impl Trace {
    fn new(predictive: bool) -> Self {
        Self {
            predictive,
            controller: Controller::new(Policy::predictive(predictive)),
            pressed: None,
        }
    }

    fn check(&mut self, d: &Decision, now: u64, expected: Action, last: bool) -> Result<()> {
        ensure!(
            d.action == expected,
            "expected {expected:?}, got {:?} ({})",
            d.action,
            d.reason
        );
        ensure!(
            (d.reason == "stationary") == last,
            "unexpected stationary boundary"
        );
        ensure!(
            self.pressed.is_some() == matches!(d.action, Action::Hold | Action::Release),
            "unbalanced {:?} at {now}",
            d.action
        );
        if d.action.press() {
            self.pressed = Some(now);
            ensure!(
                d.frame.motion.speed.is_some(),
                "press without measured speed"
            );
            if d.action != Action::Jump {
                ensure!(d.anchor.is_some(), "shot without a target");
            }
        }
        if let Some(start) = self.pressed {
            ensure!(
                now - start <= 920_000,
                "hold exceeded 820 ms plus the stale-frame limit"
            );
        }
        if d.action == Action::Release {
            self.pressed = None;
        }
        ensure!(
            d.action.down() == self.controller.flight.held.is_some(),
            "flight/key mismatch"
        );
        if last || matches!(d.state, State::GameOver | State::Suspended) {
            ensure!(self.pressed.is_none(), "held key on stop");
        }
        Ok(())
    }
}

fn recorded_action(s: &str) -> Result<Action> {
    Ok(match s {
        "Jump" => Action::Jump,
        "Grapple" => Action::Grapple,
        "Transfer" => Action::Transfer,
        "Hold" => Action::Hold,
        "Release" => Action::Release,
        "Wait" => Action::Wait,
        _ => anyhow::bail!("unrecognized recorded action {s}"),
    })
}

fn replay_session(session: usize) -> Result<()> {
    let fresh = match std::env::var("RUSH_REPLAY_MODE").as_deref() {
        Ok("auto") | Err(std::env::VarError::NotPresent) => false,
        Ok("fresh") => true,
        _ => anyhow::bail!("RUSH_REPLAY_MODE must be auto or fresh"),
    };
    let mut cases = transfer::Cases::default();
    let mut attempts = 0;
    for &(_, run, frames, objects) in RUNS.iter().filter(|r| r.0 == session) {
        let name = format!("recordings/live-{session:02}/run-{run:02}");
        let dir = Path::new(&name);
        let archive = dir.join("frames.rush");
        let mut video = Replay::open(&archive).with_context(|| name.clone())?;
        ensure!(
            video.format.size == physics::REFERENCE,
            "{name} wrong analysis size"
        );
        let csv = fs::read_to_string(dir.join("frames.csv")).with_context(|| name.clone())?;
        let mut review = crate::calibration::detector::Review::new(
            crate::model::ORIGINAL_COUNTERS,
            blake3::hash(csv.as_bytes()).to_hex().as_str(),
        )?;
        let cache = cache::Cache::new(&archive, session, run, frames, objects)?;
        let data = if fresh { None } else { cache.load() };
        let mut cached = data.as_deref();
        let mut encoded = Vec::new();
        let source = if cached.is_some() {
            "cached scenes"
        } else {
            "fresh CUDA"
        };
        eprintln!("{name} · {frames} frames · {source}");
        let mut batches = cached
            .is_none()
            .then(|| BatchReplay::new(physics::REFERENCE, DEFAULT_BATCH))
            .transpose()?;
        let mut lines = csv.lines();
        let header: Vec<_> = lines
            .next()
            .context("missing frames.csv header")?
            .split(',')
            .collect();
        let column = |key: &str| {
            header
                .iter()
                .position(|&h| h == key)
                .with_context(|| format!("{name} missing column {key}"))
        };
        let (index, captured, observed, focus) = (
            column("frame")?,
            column("capture_us")?,
            column("observed_us")?,
            column("focused")?,
        );
        let (action, reason, boxes) = (column("action")?, column("reason")?, column("objects")?);
        let mut coins = crate::calibration::coins::CoinAudit::new(dir)?;
        let (gold, silver) = (column("gold")?, column("silver")?);
        let hud = [
            column("hp_pct")?,
            column("rush_pct")?,
            column("fragments")?,
            column("metres")?,
            column("total_score")?,
        ];
        let mut classic = Trace::new(false);
        let mut predictive = Trace::new(true);
        let mut learned = learning::Player::new(
            Policy::predictive(true),
            Some((
                std::sync::Arc::new(crate::model::ModelSnapshot::builtin()?),
                crate::model::Mode::Online,
            )),
        );
        let mut down = None;
        let mut deadline = None;
        let mut detected = 0;
        let mut prior = None;
        let mut row = Vec::with_capacity(header.len());
        for i in 0..frames {
            row.clear();
            row.extend(
                lines
                    .next()
                    .with_context(|| format!("{name} missing CSV row {i}"))?
                    .split(','),
            );
            ensure!(row.len() == header.len(), "{name} malformed row {i}");
            let (t, o, s) = if let Some(bytes) = &mut cached {
                cache::decode(bytes).with_context(|| format!("{name} bad cached frame {i}"))?
            } else {
                let (sample, scene, _) = batches
                    .as_mut()
                    .unwrap()
                    .next(&mut video)
                    .with_context(|| format!("{name} decode batch at frame {i}"))?
                    .with_context(|| format!("{name} missing image {i}"))?;
                let (t, o) = (sample.timestamp_us, sample.observed_us);
                cache::encode(&mut encoded, t, o, &scene);
                (t, o, scene)
            };
            ensure!(
                (i, t, o)
                    == (
                        row[index].parse()?,
                        row[captured].parse()?,
                        row[observed].parse()?
                    ),
                "{name} clocks or index at frame {i}"
            );
            ensure!(
                prior.is_none_or(|(a, b)| t > a && o > b),
                "{name} nonmonotone frame {i}"
            );
            prior = Some((t, o));
            let focused = row[focus].parse::<bool>()?;
            ensure!(s.overflow == 0, "{name} detection overflow at frame {i}");
            detected += s.objects().len();
            coins.observe(i, t, o, [row[gold], row[silver]], [s.gold, s.silver])?;
            // Older builds predate the current hook search and low-HP reader.
            // Keep current per-run counts for all, plus frame-level checks
            // where the original HUD and object count are directly comparable.
            if session >= 28 {
                review.count(i, row[boxes].parse()?, &s)?;
                for (col, actual) in
                    hud.into_iter()
                        .zip([s.hp, s.rush, s.fragments, s.metres, s.total_score])
                {
                    // The original reader lost a 1 as these two cards
                    // faded. Check the independently reviewed scores and
                    // the button state on all six recovered observations.
                    let expected = match (header[col], session, run, i) {
                        ("total_score", 28, 2, 9..=10) => {
                            assert!(row[col].is_empty());
                            assert_eq!(s.training_restart, 0);
                            483_215
                        }
                        ("total_score", 32, 3, 6..=9) => {
                            assert!(row[col].is_empty());
                            assert_eq!(s.training_restart, i32::from(i == 6));
                            265_130
                        }
                        _ if row[col].is_empty() => -1,
                        _ => row[col].parse::<i32>()?,
                    };
                    ensure!(
                        expected == actual,
                        "{name} {} at frame {i}: {actual} vs {expected}",
                        header[col]
                    );
                }
            }
            let a = classic.controller.step(&s, t, o, focused);
            let b = predictive.controller.step(&s, t, o, focused);
            let (proposed, _) = learned.step(&s, t, o, focused);
            // These two Phase 5.5 transfers lack a confirmed latch. On
            // 25/2 the recorded hook misses. On 29/4 the unshot recording
            // supplies the later pose, so also check the replacement press.
            if matches!((session, run, i), (25, 2, 8191) | (29, 4, 6178)) {
                assert_eq!(b.action, Action::Transfer);
                assert_eq!(proposed.action, Action::Wait);
                assert_eq!(proposed.comparison.rank.choice, "risk-wait");
                let pair = proposed.comparison.gap.risk.expect("priced transfer");
                assert!(pair.wait.upper < pair.now.lower);
            } else if b.action.press() {
                ensure!(
                    proposed.action == b.action,
                    "{name} displaced {:?} at {i}",
                    b.action
                );
            }
            if proposed.action.press() {
                ensure!(down.replace(o).is_none(), "{name} duplicate press at {i}");
            }
            if proposed.action == Action::Release {
                let start = down.take().context("release without a press")?;
                ensure!(o - start <= 920_000, "{name} unbounded hold at {i}");
            }
            ensure!(
                proposed.action.down() == down.is_some(),
                "{name} unbalanced at {i}"
            );
            ensure!(
                (proposed.reason == "stationary") == (i + 1 == frames),
                "{name} changed stop at {i}"
            );
            match (session, run, i) {
                (29, 4, 6180) => assert_eq!(proposed.action, Action::Transfer),
                // No visible marker at the edge. The earlier paired
                // residual must not veto an independently supported bridge.
                (26, 4, 5055..=5073) => assert_eq!(proposed.action, Action::Hold),
                (26, 4, 5074) => assert_eq!(proposed.action, Action::Release),
                (31, 4, 6444) => assert_eq!(
                    (proposed.action, proposed.evidence.latch),
                    (Action::Hold, false)
                ),
                (31, 4, 6445) => assert!(proposed.evidence.latch),
                (32, 4, 6342..=6358) | (32, 1, 3801) => assert_eq!(proposed.action, Action::Hold),
                (32, 4, 6359) => assert_eq!(proposed.action, Action::Release),
                (32, 1, 8960) | (32, 2, 6566) => assert_eq!(proposed.action, Action::Transfer),
                _ => {}
            }
            if (session, run) == (32, 4) && (6342..=6386).contains(&i) {
                assert_eq!(
                    (a.action, a.reason, a.deadline),
                    (b.action, b.reason, b.deadline),
                    "swing handoff at {i}"
                );
            }
            let original = recorded_action(row[action])?;
            for (trace, d) in [(&mut classic, &a), (&mut predictive, &b)] {
                let expected = expectations::action(session, run, trace.predictive, i, original);
                trace
                    .check(d, o, expected, i + 1 == frames)
                    .with_context(|| {
                        format!(
                            "{name} frame {i} Phase {}",
                            if trace.predictive { "5.5" } else { "5" }
                        )
                    })?;
            }
            if session <= 26 {
                cases.check(
                    (session, run, i),
                    &s,
                    &classic.controller,
                    &a,
                    original,
                    row[reason],
                );
            }
            if session == 24 || session >= 27 {
                phase55::check((session, run, i), &s, &b, &mut deadline);
            }
        }
        coins.finish()?;
        review.finish(
            blake3::hash(data.as_deref().unwrap_or(&encoded))
                .to_hex()
                .as_str(),
            session >= 28,
        )?;
        ensure!(lines.next().is_none(), "{name} extra CSV rows");
        ensure!(down.is_none(), "{name} key held at end of Phase 5.6 replay");
        ensure!(
            detected == objects,
            "{name} expected {objects} detections, saw {detected}"
        );
        cache.check_source(&archive)?;
        if let Some(rest) = cached {
            ensure!(rest.is_empty(), "{name} extra cached frames");
        } else {
            ensure!(
                batches.as_mut().unwrap().next(&mut video)?.is_none(),
                "{name} extra archive frames"
            );
            // A read-only fixture directory must still support a full replay.
            if let Err(e) = cache.store(&encoded) {
                eprintln!("{name} could not save the optional scene cache: {e:#}");
            }
        }
        attempts += 1;
    }
    ensure!(attempts > 0, "no cases for session {session}");
    cases.finish(session);
    Ok(())
}

// One test per session lets the Rust test harness bound concurrent GPU work.
macro_rules! sessions {
    ($($name:ident => $session:literal),+ $(,)?) => {$(
        #[test]
        #[ignore = "requires local frames.rush, frames.csv and CUDA"]
        fn $name() -> Result<()> {
            replay_session($session)
        }
    )+};
}

sessions! {
    live_23 => 23, live_24 => 24, live_25 => 25, live_26 => 26, live_27 => 27,
    live_28 => 28, live_29 => 29, live_30 => 30, live_31 => 31, live_32 => 32,
}
