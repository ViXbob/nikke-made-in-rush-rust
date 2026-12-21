//! Read-only reconstruction of real controller observations. Gate events
//! remain in a separate vector for fitting and evaluating response labels.
use crate::{
    physics::REFERENCE,
    recording::{Replay, Sample},
    session::batch::{BatchReplay, DEFAULT_BATCH},
    vision::{Scene, cache},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub const ROOT: &str = "recordings";
const INDEX_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Id {
    pub session: u32,
    pub run: u32,
}

impl Id {
    pub fn name(self) -> String {
        format!("live-{:02}/run-{:02}", self.session, self.run)
    }
    pub fn path(self) -> PathBuf {
        Path::new(ROOT).join(self.name())
    }
    fn cache(self) -> PathBuf {
        Path::new(ROOT).join(format!(
            ".cache/live-scenes/live-{:02}-run-{:02}.zst",
            self.session, self.run
        ))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub id: Id,
    pub source: [u32; 2],
    pub size: [u32; 2],
    pub bytes: u64,
    pub modified_ns: u64,
    pub archive_blake3: String,
    pub observations_blake3: String,
    pub scenes_blake3: String,
    pub frames: usize,
    pub objects: usize,
    pub first_us: [u64; 2],
    pub last_us: [u64; 2],
    pub build: Option<String>,
    pub game: Option<String>,
    pub detector: Option<String>,
    pub upgrades: Option<serde_json::Value>,
    pub mode: Option<String>,
    pub stop: String,
    pub score: Option<i32>,
    pub balanced: bool,
    pub accepted_edges: usize,
    pub censored_edges: usize,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub pipeline: u64,
    pub archives: Vec<Archive>,
}

impl Manifest {
    pub fn read(path: &Path) -> Result<Self> {
        let m: Self = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            m.schema == INDEX_VERSION && m.pipeline == cache::detector_id(),
            "stale manifest or detector"
        );
        let through = m.archives.last().context("empty manifest")?.id.session;
        let expected = inventory(through)?;
        ensure!(
            m.archives.iter().map(|a| a.id).eq(expected),
            "missing, duplicate or out-of-order attempts"
        );
        Ok(m)
    }
}

pub struct Input {
    pub(crate) rush_face: bool,
    pub capture: u64,
    pub observed: u64,
    pub focus: bool,
    pub scene: Scene,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Down(u64),
    Up(u64),
    Censored,
}

#[derive(Default)]
struct Keys {
    down: bool,
    last: Option<u64>,
    accepted: usize,
    censored: usize,
}

impl Keys {
    fn observe(
        &mut self,
        down: bool,
        key: Option<u64>,
        eligible: bool,
        observed: u64,
        processed: u64,
    ) -> Option<Edge> {
        if self.down == down && self.last == key {
            return None;
        }
        let ok = self.down != down
            && key.is_some_and(|k| {
                k >= observed && k <= processed && self.last.is_none_or(|v| k > v)
            })
            && (!down || eligible);
        self.down = down;
        self.last = key;
        if !ok {
            self.censored += 1;
            return Some(Edge::Censored);
        }
        self.accepted += 1;
        key.map(if down { Edge::Down } else { Edge::Up })
    }
}

pub struct Attempt {
    pub id: Id,
    pub inputs: Vec<Input>,
    pub recorded_coins: Vec<[i32; 2]>,
    pub edges: Vec<Option<Edge>>,
    /// Offline dispatch labels only. Policy observations live in inputs.
    pub transfers: Vec<usize>,
    pub armed: Vec<bool>,
    pub verified: bool,
    pub score: Option<i32>,
}

impl Attempt {
    /// Re-read only the candidate pixels and their keyframe dependencies.
    /// Keep the raw scene and its historical CUDA digest untouched.
    pub(crate) fn measure_rush(&mut self, dir: &Path) -> Result<()> {
        let Some(end) = self
            .inputs
            .iter()
            .rposition(|f| crate::rush_pose::candidate(&f.scene))
        else {
            return Ok(());
        };
        let mut file = Replay::open(&dir.join("frames.rush"))?;
        let mut pixels = vec![0; REFERENCE.bytes()];
        for (i, f) in self.inputs[..=end].iter_mut().enumerate() {
            let needed = crate::rush_pose::candidate(&f.scene);
            let sample = file
                .next(needed.then_some(&mut pixels))?
                .context("short Rush archive")?;
            ensure!(
                (sample.timestamp_us, sample.observed_us) == (f.capture, f.observed),
                "Rush frame clocks differ at {i}"
            );
            f.rush_face = needed && crate::rush_pose::measured(&pixels);
        }
        Ok(())
    }
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn archive_digest(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0; 1024 * 1024];
    let mut hash = blake3::Hasher::new();
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().to_hex().to_string())
}

fn stamp(path: &Path) -> Result<(u64, u64)> {
    let m = path.metadata()?;
    Ok((
        m.len(),
        m.modified()?
            .duration_since(UNIX_EPOCH)?
            .as_nanos()
            .try_into()?,
    ))
}

/// An explicit lower bound prevents a missing directory or a truncated
/// runs.csv from silently shrinking the historical corpus.
fn inventory(through: u32) -> Result<Vec<Id>> {
    // The two quarantined controller recordings (43 and 44) have no
    // canonical attempts. All retained sessions still require every run.
    const REQUIRED: [usize; 23] = [
        5, 1, 5, 5, 5, 3, 5, 5, 5, 5, 3, 3, 3, 3, 1, 6, 2, 1, 2, 10, 0, 0, 3,
    ];
    ensure!(
        (33..=9999).contains(&through),
        "expected sessions 23 through at least 33"
    );
    let mut ids = vec![];
    for session in 23..=through {
        let required = REQUIRED.get((session - 23) as usize).copied();
        if required == Some(0) {
            ensure!(
                through >= 45,
                "live-{session} is excluded from the retained corpus"
            );
            continue;
        }
        let dir = Path::new(ROOT).join(format!("live-{session:02}"));
        let log = fs::read_to_string(dir.join("runs.csv"))
            .with_context(|| format!("{} missing runs.csv", dir.display()))?;
        let n = log.lines().skip(1).count();
        ensure!(
            (1..=crate::session::MAX_ATTEMPTS as usize).contains(&n)
                && required.is_none_or(|k| k == n),
            "incomplete live-{session} session"
        );
        for (i, line) in log.lines().skip(1).enumerate() {
            let run = i as u32 + 1;
            ensure!(
                line.split(',').next() == Some(&run.to_string()),
                "attempt order in live-{session}"
            );
            ids.push(Id { session, run });
        }
    }
    Ok(ids)
}

fn number(s: &str) -> Result<Option<i32>> {
    Ok(if s.is_empty() { None } else { Some(s.parse()?) })
}

fn metadata(dir: &Path) -> Result<serde_json::Value> {
    let path = dir.join("analysis/session.json");
    if !path.exists() {
        return Ok(serde_json::Value::Null);
    }
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(raw.trim_start_matches('\u{feff}'))?)
}

pub fn load(a: &Archive) -> Result<Attempt> {
    let path = a.id.path().join("frames.rush");
    ensure!(
        stamp(&path)? == (a.bytes, a.modified_ns),
        "archive changed for {}",
        a.id.name()
    );
    let (run, actual) = read(a.id, Some(a), false)?;
    ensure!(
        actual.frames == a.frames
            && actual.objects == a.objects
            && actual.first_us == a.first_us
            && actual.last_us == a.last_us
            && actual.observations_blake3 == a.observations_blake3
            && actual.scenes_blake3 == a.scenes_blake3
            && actual.detector == a.detector
            && actual.score == a.score
            && actual.stop == a.stop
            && actual.balanced == a.balanced
            && actual.source == a.source
            && actual.size == a.size,
        "manifest mismatch for {}",
        a.id.name()
    );
    Ok(run)
}

fn read(id: Id, frozen: Option<&Archive>, fresh: bool) -> Result<(Attempt, Archive)> {
    read_dir(id, &id.path(), frozen, fresh)
}

pub(super) fn saved(session: &Path, attempt: u32) -> Result<(Attempt, Archive)> {
    let dir = session.join(format!("run-{attempt:02}"));
    let id = Id {
        session: 0,
        run: attempt,
    };
    read_dir(id, &dir, None, false)
}

fn read_dir(
    id: Id,
    dir: &Path,
    frozen: Option<&Archive>,
    fresh: bool,
) -> Result<(Attempt, Archive)> {
    let archive = dir.join("frames.rush");
    let mut magic = [0; 8];
    fs::File::open(&archive)?.read_exact(&mut magic)?;
    ensure!(&magic == b"RUSH0003", "expected a full RUSH0003 recording");
    let mut replay = Replay::open(&archive)?;
    ensure!(
        replay.format.size == REFERENCE && !replay.legacy,
        "unexpected geometry or legacy recording"
    );
    let (bytes, modified_ns) = stamp(&archive)?;
    let parent = dir.parent().unwrap();
    let info = metadata(parent)?;
    // Recordings made before detector.id was introduced used the
    // original coin reader. Never replace a measurement from frames.csv.
    let source_detector = match fs::read_to_string(parent.join("detector.id")) {
        Ok(id) => id
            .trim()
            .parse::<u64>()
            .context("invalid recorded detector")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::model::ORIGINAL_COUNTERS,
        Err(e) => return Err(e.into()),
    };
    let log = fs::read_to_string(parent.join("runs.csv"))?;
    let stop: Vec<_> = log
        .lines()
        .nth(id.run as usize)
        .context("missing gate status")?
        .split(',')
        .collect();
    ensure!(
        stop.len() == 5 && stop[0].parse::<u32>()? == id.run,
        "invalid result row"
    );
    let score = number(stop[4])?;
    let observations = fs::read_to_string(dir.join("frames.csv"))?;
    let observations_blake3 = digest(observations.as_bytes());
    let mut review = super::detector::Review::new(source_detector, &observations_blake3)?;
    let mut lines = observations.lines();
    let names: Vec<_> = lines.next().context("missing header")?.split(',').collect();
    let col = |k: &str| {
        names
            .iter()
            .position(|&c| k == c)
            .with_context(|| format!("missing {k}"))
    };
    let starting = col("starting")?;
    let action = col("action")?;
    let click = col("click")?;
    let restart = col("training_restart")?;
    let mut clicked_score = None;
    let [
        index,
        capture,
        observed,
        processed,
        focus,
        armed,
        down,
        last,
        boxes,
        overflow,
    ] = [
        "frame",
        "capture_us",
        "observed_us",
        "processed_us",
        "focused",
        "armed",
        "key_down",
        "last_key_us",
        "objects",
        "overflow",
    ]
    .map(col)
    .into_iter()
    .collect::<Result<Vec<_>>>()?
    .try_into()
    .unwrap();
    let mut coins = super::coins::CoinAudit::new(dir)?;
    let (gold, silver) = (col("gold")?, col("silver")?);
    let hud = ["hp_pct", "rush_pct", "fragments", "metres", "total_score"]
        .map(col)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    // A saved journal can share the archive-bound cache of a canonical
    // local attempt. Renamed or external paths keep a separate key.
    let local = parent
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|s| s.strip_prefix("live-"))
        .and_then(|n| n.parse().ok())
        .map(|session| Id { session, ..id })
        .filter(|x| x.path() == dir);
    let path = if let Some(known) = local {
        known.cache()
    } else if id.session == 0 {
        let key = digest(archive.canonicalize()?.to_string_lossy().as_bytes());
        Path::new(ROOT).join(format!(".cache/saved-scenes/{key}.zst"))
    } else {
        id.cache()
    };
    let cache = cache::Cache::for_replay(&archive, &path)?;
    let data = if fresh { None } else { cache.load() };
    let mut cached = data.as_deref();
    let mut encoded = Vec::new();
    let mut batch = if cached.is_none() {
        Some(BatchReplay::new(REFERENCE, DEFAULT_BATCH)?)
    } else {
        None
    };
    // The import verifies original archive metadata. Later iterations
    // reuse only the exact same normalized scenes bound to that manifest.
    let mut run = Attempt {
        id,
        inputs: vec![],
        recorded_coins: vec![],
        edges: vec![],
        transfers: vec![],
        armed: vec![],
        verified: false,
        score,
    };
    let mut keys = Keys::default();
    let mut objects = 0;
    let mut row = Vec::with_capacity(names.len());
    for (i, line) in lines.enumerate() {
        row.clear();
        row.extend(line.split(','));
        ensure!(
            row.len() == names.len() && row[index].parse::<usize>()? == i,
            "invalid row {i}"
        );
        let t = row[capture].parse::<u64>()?;
        let o = row[observed].parse::<u64>()?;
        ensure!(
            run.inputs
                .last()
                .is_none_or(|p| p.capture < t && p.observed < o),
            "nonmonotone clocks at {i}"
        );
        let scene = if let Some(b) = &mut batch {
            let (sample, scene, _) = b.next(&mut replay)?.context("short archive")?;
            ensure!(
                (sample.timestamp_us, sample.observed_us) == (t, o),
                "archive clock mismatch at {i}"
            );
            cache::encode(&mut encoded, t, o, &scene);
            scene
        } else {
            let sample = if frozen.is_some() {
                Sample {
                    timestamp_us: t,
                    observed_us: o,
                    ..Default::default()
                }
            } else {
                replay.next(None)?.context("short archive")?
            };
            ensure!(
                (sample.timestamp_us, sample.observed_us) == (t, o),
                "archive clock mismatch at {i}"
            );
            cache::for_sample(cached.as_mut().unwrap(), &sample)?
        };
        ensure!(
            scene.overflow == 0 && row[overflow] == "0",
            "detection overflow at {i}"
        );
        objects += scene.objects().len();
        run.recorded_coins.push(coins.observe(
            i,
            t,
            o,
            [row[gold], row[silver]],
            [scene.gold, scene.silver],
        )?);
        let armed = row[armed].parse::<bool>()?;
        if id.session == 0 || id.session >= 28 {
            review.count(i, row[boxes].parse()?, &scene)?;
            let fields = [
                scene.hp,
                scene.rush,
                scene.fragments,
                scene.metres,
                scene.total_score,
            ];
            // During a previously verified training card's fade the old
            // reader can lose a narrow 1 before the new reader does.
            // Only allow a recovered blank on that same uninterrupted
            // startup card. Never substitute the log for a measurement.
            let prior_reader = source_detector != crate::model::detector();
            let in_startup = !armed && row[starting] == "true";
            let score_col = hud[4];
            for (&k, n) in hud.iter().zip(fields) {
                let recorded = number(row[k])?;
                let recovered = prior_reader
                    && in_startup
                    && k == score_col
                    && recorded.is_none()
                    && clicked_score == Some(n);
                ensure!(
                    recorded.unwrap_or(-1) == n || recovered,
                    "{} at {i}: {n} vs {recorded:?}",
                    names[k]
                );
            }
            if !in_startup || scene.total_score < 0 {
                clicked_score = None;
            } else if row[click] == "Restart" && row[restart] == "1" {
                clicked_score = number(row[score_col])?;
            }
        }
        let focus = row[focus].parse::<bool>()?;
        let key = if row[last].is_empty() {
            None
        } else {
            Some(row[last].parse()?)
        };
        let edge = keys.observe(
            row[down].parse()?,
            key,
            focus && armed,
            o,
            row[processed].parse()?,
        );
        run.inputs.push(Input {
            rush_face: false,
            capture: t,
            observed: o,
            focus,
            scene,
        });
        run.armed.push(armed);
        if matches!(edge, Some(Edge::Down(_))) && row[action] == "Transfer" {
            run.transfers.push(i);
        }
        run.edges.push(edge);
    }
    if let Some(b) = &mut batch {
        ensure!(b.next(&mut replay)?.is_none(), "extra frames");
    } else {
        ensure!(cached.is_some_and(|v| v.is_empty()), "extra scenes");
        if frozen.is_none() {
            ensure!(replay.next(None)?.is_none(), "extra archive frames");
        }
    }
    coins.finish()?;
    let scenes_blake3 = digest(data.as_deref().unwrap_or(&encoded));
    review.finish(&scenes_blake3, id.session == 0 || id.session >= 28)?;
    let first = run.inputs.first().context("empty attempt")?;
    let last = run.inputs.last().unwrap();
    let balanced = !keys.down
        && stop[2] == "false"
        && keys.censored == 0
        && (keys.last.map(|k| k.to_string()).unwrap_or_default() == stop[3]);
    run.verified = balanced && stop[1] == "stationary" && score.is_some();
    let text = |s: &str| info[s].as_str().map(str::to_owned);
    let source = replay.format.source;
    let source_hash = match frozen {
        Some(a) => a.archive_blake3.clone(),
        None => archive_digest(&archive)?,
    };
    cache.check_source(&archive)?;
    if batch.is_some() {
        cache.store(&encoded)?;
    }
    let a = Archive {
        id,
        source: [source.width, source.height],
        size: [REFERENCE.width, REFERENCE.height],
        bytes,
        modified_ns,
        archive_blake3: source_hash,
        observations_blake3,
        scenes_blake3,
        frames: run.inputs.len(),
        objects,
        first_us: [first.capture, first.observed],
        last_us: [last.capture, last.observed],
        build: text("commit"),
        game: text("game_version"),
        detector: Some(source_detector.to_string()),
        upgrades: info.get("upgrades").cloned(),
        mode: text("mode"),
        stop: stop[1].into(),
        score,
        balanced,
        accepted_edges: keys.accepted,
        censored_edges: keys.censored,
    };
    Ok((run, a))
}

pub fn import(through: u32, fresh: bool, workers: u8) -> Result<Manifest> {
    ensure!((1..=5).contains(&workers), "expected one to five readers");
    let ids = inventory(through)?;
    let mut archives = Vec::with_capacity(ids.len());
    let load_one = |id: Id| -> Result<Archive> {
        let (_, a) = read(id, None, fresh).with_context(|| id.name())?;
        eprintln!(
            "{} {} frames, {} objects, {} accepted edges, {} censored",
            id.name(),
            a.frames,
            a.objects,
            a.accepted_edges,
            a.censored_edges
        );
        Ok(a)
    };
    // Each worker owns its CUDA streams and archive. Only the compact
    // metadata survives the read. Restore chronological order before use.
    if workers == 1 {
        for id in ids {
            archives.push(load_one(id)?);
        }
    } else {
        std::thread::scope(|scope| -> Result<()> {
            let handles: Vec<_> = (0..workers)
                .map(|worker| {
                    let shard = ids
                        .iter()
                        .skip(usize::from(worker))
                        .step_by(usize::from(workers));
                    scope.spawn(move || shard.copied().map(load_one).collect::<Result<Vec<_>>>())
                })
                .collect();
            for h in handles {
                archives.extend(
                    h.join()
                        .map_err(|_| anyhow::anyhow!("archive reader panicked"))??,
                );
            }
            Ok(())
        })?;
        archives.sort_by_key(|a| (a.id.session, a.id.run));
        ensure!(
            archives.iter().map(|a| a.id).eq(ids),
            "import order mismatch"
        );
    }
    Ok(Manifest {
        schema: INDEX_VERSION,
        pipeline: cache::detector_id(),
        archives,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/calibration/corpus.rs"]
mod tests;
