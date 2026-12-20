# Live recording regressions

The regression set contains **44 complete automatic runs** from live-23
through live-32. It covers **375,651 frames** at 960 × 740. Each run is
replayed from frame zero through its final observation. The same CUDA
detections feed fresh Phase 5, Phase 5.5 and online Phase 5.6 controllers.
The [nineteen live-33 through live-38 CLI checks](../tests/integration/phase56.rs) add
188,611 frames, for **63 baseline attempts and 564,262 frames**.
The same suite now runs two separate live-39 CLI cases covering
18,628 frames and a live-40 case covering 4,221 frames. The combined
66 attempts contain 587,111 observations. Keep the 63-attempt baseline
separate when reporting action changes.
The separate [Phase 5.6 comparison](phase-5.6/workflow.md#compare-and-reproduce)
checks the same attempts in order, including carryover and rollback.
Keep `recordings/live-35/run-01/snapshot.json` with the logs. The
live-33 run 2 test also replays this schema 2 snapshot to retain
coverage of the short descent fallback at frame 9503. The new fit
supports the full trajectory on that observation.
Keep the [live-38 result image](../recordings/live-38/analysis/run-06/post-run.png)
for the shifted digit test. The [hook test](../tests/integration/hook.rs)
uses the original pixels at frames 2977–2981 of that attempt.
The tests run offline and send no input. The first pass saves
the detections locally for [faster controller checks](#scene-cache).

The [Phase 5.7 comparison](phase-5.7/validation.md) uses all 81 retained
attempts and 757,291 observations through live-45. Sessions 43 and 44
are quarantined controller recordings. Their exclusion does not make
other missing sessions optional.

## Run the checks

Use [the Windows build environment](../README.md#build-on-windows) and
run these commands from the repository root. All commands require CUDA.
The default release suite works without a `recordings/` directory.

| Scope | Command |
| --- | --- |
| Default tests, including the fixture inventory | `cargo test --release --locked` |
| All 44 runs for controller iteration | `cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture` |
| One session, for example live-32 | `cargo test --release --locked --lib control::live_runs::live_32 -- --ignored --exact --nocapture` |
| Supplementary live-33 through live-40 checks | `cargo test --release --locked --test integration phase56:: -- --include-ignored` |
| Routine suite with 66 attempts and the 300-frame archive check | `cargo test --release --locked -- --include-ignored --test-threads=10` |
| Reproduce the three saved live-36 attempts and their model updates | `.\target\release\rush.exe replay-batch --journal recordings\live-36` |

Use the all-44 command for controller development. The routine suite
also exercises the archive writer, clip exporter, CLI and labeled CUDA
frames. For codec changes, also run the [deep archive test](#archive-round-trips).

[Cargo](../.cargo/config.toml) defaults `CUDA_CACHE_PATH` to
`target/cuda-jit` so the driver can reuse compiled kernels even with a
read-only user profile. An existing environment setting takes precedence.
Running `rush.exe` directly uses the shell's environment. This compiler
cache contains no detections. A fresh replay still runs CUDA on every image.

There are ten independent session tests. Each processes its attempts
in order. With all scenes cached on the RTX 4090 workstation, three
runs of the controller checks took 0.59–0.61 seconds at ten threads
and 0.85–0.89 seconds at five threads, excluding Cargo startup and
compilation. Use five or fewer threads when rebuilding the cache to
limit concurrent GPU and disk use.
A missing required archive or log fails the corresponding test. The
suite never silently substitutes clip data or skips a missing run.

## Scene cache

The default `RUSH_REPLAY_MODE=auto` checks each run independently.
With `--nocapture`, each attempt reports `fresh CUDA` or `cached scenes`.
On a miss the runner decodes every image and uses the same
[offline batches](REPLAY.md#offline-batching) as the CLI. Each test
worker owns its own CUDA stream. The runner checks the frame sequence
and saves normalized scenes and both timestamps. The
[offline scene cache](../src/vision/cache.rs) uses one compressed
file per attempt in `recordings/.cache/live-scenes/`. The 44 entries
use about 29 MB. Git ignores them.
The test harness and [automatic importer](phase-5.6/workflow.md)
can populate the cache. The importer also covers live-33 and later
complete sessions. Both leave original recordings untouched.

Each frame has one gold reading and one silver reading. The
[offline checks](../src/calibration/coins.rs) compare those measurements
with the archived counters, including missing values. For the 56 attempts
through live-36, a [reviewed digest](../src/calibration/coin_checks.csv)
binds both ordered pairs, frame index and both clocks. Later counters
must match their logs directly. [Labeled pixels](../tests/integration/gameplay.rs)
check corrected glyphs and final totals independently.

The [detector review](../src/calibration/detector_checks.csv) binds each
of the 63 original frame logs and the source detector to the exact
normalized CUDA stream, including every object, both clocks and the HUD.
For sessions with comparable object counts, an added object must be a
single hook and the run's total additions must match. Re-centering and
six revised startup card readings are included in the digests. Review
any future differences against the original pixels before updating them.
See [version migration](phase-5.6/workflow.md#detector-migration).

On a hit, the controller regression opens the archive and checks its layout. It uses
the saved scenes instead of decoding the pixel stream. It always reads
the original `frames.csv`, checks both clocks and replays the controllers
from scratch. It never caches focus, actions, controller state or test
results. Every decision, safety check and expected correction still runs.

The cache checks the archive path, size, modification and available
creation times, the compiled CUDA PTX, detector and decoder sources,
native bridge, build inputs and cache format. A missing, truncated,
corrupt or stale entry triggers a new CUDA pass for that run. A missing
archive or CSV still fails the test. Cache files are disposable.

The CLI decision and annotation tests reuse the corresponding run's
scenes when available. To populate a new workspace, run the all-44
command first. These two tests also work on their own without a cache,
using fresh CUDA at the cost of a longer runtime. For an uncached check
of all three paths, set `RUSH_REPLAY_MODE=fresh` and run the routine
suite. The standalone [offline CLI](PLAY.md#phase-55-replay-and-diagnostics)
reads a cache only when given `--scene-cache FILE`.

Use a **fresh pass** to verify all original pixels, after a GPU or driver
change, or if an archive might have been replaced while preserving its
size and timestamps. The fast path trusts file metadata and does not
read every payload byte. This PowerShell command refreshes the cache
and restores the previous setting even if the test fails.

```powershell
$previous = $env:RUSH_REPLAY_MODE
try {
    $env:RUSH_REPLAY_MODE = 'fresh'
    cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=5 --nocapture
} finally {
    $env:RUSH_REPLAY_MODE = $previous
}
```

## Required files

For each attempt provide `recordings/live-NN/run-RR/frames.rush` and the
matching `frames.csv`. Session and run numbers use two digits. The
[manifest and action expectations](../tests/unit/control/live/expectations.rs)
list the 44 fixed attempts, exact frame counts and expected detection
totals. The current fixed total is **6,707,563 objects**.
Keep the [live-28 result images](../recordings/live-28/analysis/)
and [live-38 card](../recordings/live-38/analysis/run-06/post-run.png)
for the two result tests. Preserve the session-level `detector.id` from
live-37 onward. Earlier recordings predate that file.
To reproduce a saved batch, also retain the session's `runs.csv` and
each attempt's `snapshot.json` and `attempt.json`.

| Session | Attempts | Frames | Selected checks |
| --- | --- | ---: | --- |
| live-23 | 01–05 | 40,029 | 310 historical catches, 34 Rush catches, 12 closing transfers and the gold counter |
| live-24 | 01 | 12,012 | 114 catches, healing at the swing apex and transfer at 11990 |
| live-25 | 01–05 | 36,516 | Earlier hook exit, rabbit clearance and healing above a laser |
| live-26 | 01–05 | 35,732 | Repeated poses, healing, shielded landing and high-speed obstacles |
| live-27 | 01–05 | 43,037 | Projectile above the lamp, clipped hook, red HP and transfer windows |
| live-28 | 01–03 | 26,269 | Healing over a laser and the long transfer at 10461 |
| live-29 | 01–05 | 34,911 | Interrupted healing, multi-tick movement and a blink jump |
| live-30 | 01–05 | 50,249 | Recovery after healing and the [record run](play/results.md#training-record) in attempt 03 |
| live-31 | 01–05 | 52,630 | Early transfers, Rush timing and the first grapple during healing |
| live-32 | 01–05 | 44,266 | Closing gaps, Rush exit, clipped hook, single and triple rabbits |
| **Fixed suite** | **44** | **375,651** | Phase 5, Phase 5.5 and online Phase 5.6 |
| live-33 | 01–03 | 29,010 | Separate checks for healing repeats, high speeds and side contact |
| live-34 | 01–03 | 27,406 | Projectile after a repeat, laser timing, released flight, high-speed fallback and five successful rescues |
| live-35 | 01–03 | 31,997 | [Saved batch](play/results.md#phase-56-training-results), accepted motion change and an early healing release at 10986 |
| live-36 | 01–03 | 34,031 | [Unfitted healing swing](play/results.md#live-36), Rush gauge recovery, confirmed intercept, terminal shots and coin readings |
| live-37 | 01 | 7,125 | [Closing transfer](phase-5.6/design-and-status.md#live-37-follow-up), repeated observations, healing hold, Rush entry and fall stop |
| live-38 | 01–06 | 59,042 | [Two healing repeats](play/results.md#live-38), early projectile, four gap rescues and a shifted result digit |
| **Through live-38** | **63** | **564,262** | Fixed suite plus nineteen CLI checks |
| [Live-39](play/results.md#live-39) | 01–02 | 18,628 | Two independent healing and landing cases against schema 6 |
| **Through live-39** | **65** | **582,890** | Previous schema 7 comparison |
| [Live-40](play/results.md#live-40) | 01 | 4,221 | Healing after release, laser damage and a late lamp during a blink |
| **Through live-40** | **66** | **587,111** | All complete attempts |

Keep these files and all exports under the Git-ignored `recordings/`
directory. A fresh checkout needs the local archives to run ignored
tests. New sessions do not enter the fixed baseline automatically.

## How the regression works

1. [The runner](../tests/unit/control/live.rs) checks the layout, row
   count, zero-based frame numbers, both timestamps, monotonic ordering
   and end of the selected stream. It passes `focused` from the matching CSV row to
   each controller. Automatic archives have no manual Space samples.
2. All policies use the same scene. Check for overflow and compare the
   whole-run detection total. For live-28 onward also check the per-frame
   object count and HUD. Earlier captures predate the current low-HP
   reader and hook search, so raw counts can differ from their logs.
3. Compare Phase 5 and Phase 5.5 actions on every frame with the recorded action
   and the explicit, policy-specific corrections relative to the archived
   build. Check press, hold and release balance, maximum hold duration,
   target and speed evidence, suspension and the final stationary stop.
   Check online Phase 5.6 for retained presses, balanced keys and matching
   stops. Use [strict evaluation](phase-5.6/workflow.md#compare-and-reproduce)
   to compare all four modes and track individual confirmations.
4. [Earlier sessions](../tests/unit/control/transfer.rs) and
   [Phase 5.5 cases](../tests/unit/control/phase55.rs) add assertions
   about specific contacts, deadlines, hazards and missed opportunities.
   A baseline can preserve a known failure until a reviewed change
   intentionally fixes it. Replay cannot verify the score or attachment
   that would have followed a different input.

When changing behavior, identify the first differing observation, review
the source images and compare both policies. Update the smallest justified
set of expectations and retain checks for neighboring successes. Never
derive test expectations from the controller being exercised at test time.
To admit a new full session, update the inventory, session test list and
frame checks together. Keep the gameplay score rule in [AGENTS.md](../AGENTS.md).

## Supplementary checks

- [CLI decision replay](../tests/integration/decisions.rs) uses all
  6,587 frames of live-32 run 02. It strips action and key columns from
  the focus input, checks plans, actions, input balance and diagnostics,
  and rejects a mismatched clock. Even on a cache hit the CLI reads the
  original sample metadata and checks both clocks against every scene.
- [Labeled images and results](../tests/integration/gameplay.rs) use
  live-32 frames and three local cards under `recordings/live-28/analysis/`.
  Keep `run-02/result-before-start.png`, `run-03/result-before-start.png`
  and `result.png`. The test covers NEW RECORD, incomplete cards and a
  covered Restart label.
- [Live annotation export](../tests/unit/session/annotations.rs) decodes
  all 2,450 original frames of the test segment in live-32 run 05.
  Six bounded readers process independent 60-frame groups and deliver packets in
  order. The real writer generates the CSVs and all three clips. The test
  checks the damage event at 601, healing at 2230 and the ending clip.
  The two clips are decoded independently. Impact frames still go through
  CUDA after their pixel comparisons.
- [Archive round trips](#archive-round-trips) exercise the real archive
  worker and reader using live-23 run 04.

The [physics fit test](../tests/unit/physics/calibration.rs) uses known
trajectories. The [key statistics test](../tests/unit/session/stats.rs)
uses explicit transitions, including a tap between observations.
[Calibration](PHYSICS.md#refit-and-validate) remains a separate operation
for new captures with real Space timing. Neither historical manual inputs
nor partial live sessions are required for regression testing.

### Routine timing

On the RTX 4090 workstation the ten-thread release suite ran in
5.91–6.20 seconds with warm scenes and compiled kernels. At `b0c3935`
it ran in 7.75–7.84 seconds. Each range covers three runs and sums the
library and integration harness times, excluding compilation and Cargo
startup. Individual tests run concurrently. The baseline used the same
thread count.

| Test | `d32ece5` | Median at `b0c3935` | Median with both caches | Slowest with both caches |
| --- | ---: | ---: | ---: | ---: |
| `decision_replays` | 25.95 s | 0.37 s | 0.33 s | 0.34 s |
| `live_annotations_on_recordings` | 13.10 s | 4.25 s | 4.40 s | 4.53 s |
| `labeled_gameplay_frames` | 6.38 s | 2.97 s | 1.15 s | 1.24 s |
| `live_23_run_04_lossless_replay` | 4.66 s | 3.69 s | 3.89 s | 3.99 s |
| Serial and batched frame equivalence | — | — | 0.25 s | 0.29 s |

The five-worker fresh pass over all 44 recordings took 275.72 seconds.
The earlier serial pass took 535.70 seconds on this workstation.
Both runs include decoding and both controllers. The new pass matched
both clocks, all scene fields and 6,705,650 objects byte for byte
after decompression. Disk and driver cache state can affect these times.

The five-second target is per routine test. Cache building, forced
fresh CUDA runs and the opt-in deep archive test take longer. Avoid
concurrent replay jobs on the same GPU when comparing timings.

## Archive round trips

Both tiers read `recordings/live-23/run-04/frames.rush` directly.
The [shared test](../tests/unit/session/archive.rs) writes a temporary
RUSH0003 archive, verifies its keyframe, delta and repeat records, and
compares every decoded RGBA byte, timestamp and sample field against the
source. The sequential and sparse readers run concurrently and use
bounded queues. The test checks seeks around keyframes, the last sample,
the end marker and cleanup. Neither tier uses the controller scene cache.

### Routine

The routine suite rewrites source frames **9,420–9,719**. This five-second
window starts on a keyframe and crosses the original file's 4 GiB mark.
It contains five 60-frame groups, 245 deltas and 50 repeats. The temporary
file needs about 154 MB. Run just this check with

```powershell
cargo test --release --locked --lib session::archive::tests::live_23_run_04_lossless_replay -- --ignored --exact --nocapture
```

### Deep

For changes to recording, compression, seeking or archive writing,
also rewrite all **10,603 frames**. Allow about 5 GB of temporary space.
This verifies late seeks beyond 4 GiB and checks that the complete output
remains smaller than the original 13,377,826,021-byte LZ4 recording.

```powershell
cargo test --release --locked --features deep-archive --lib session::archive::tests::live_23_run_04_full_archive -- --ignored --exact --nocapture
```

The full rewrite is compiled only with `deep-archive`, including when
using `--all-features`. The ordinary `--include-ignored` command leaves
it out. Both tiers keep the separate 44-run controller regression intact.
