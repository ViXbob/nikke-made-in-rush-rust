# Live recording regressions

The regression set contains **44 complete automatic runs** from live-23
through live-32. It covers **375,651 frames** at 960 × 740. Each run is
replayed from frame zero through its final observation. The same CUDA
detections feed a fresh Phase 5 and a fresh Phase 5.5 controller for each
attempt. The tests run offline and send no input. The first pass saves
the detections locally for [faster controller checks](#scene-cache).

## Run the checks

Use [the Windows build environment](../README.md#build-on-windows) and
run these commands from the repository root. All commands require CUDA.
The default release suite works without a `recordings/` directory.

| Scope | Command |
| --- | --- |
| Default tests, including the fixture inventory | `cargo test --release --locked` |
| All 44 runs for controller iteration | `cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture` |
| One session, for example live-32 | `cargo test --release --locked --lib control::live_runs::live_32 -- --ignored --exact --nocapture` |
| Routine suite with all 44 runs and the 300-frame archive check | `cargo test --release --locked -- --include-ignored --test-threads=5` |

Use the all-44 command for controller development. The routine suite
also exercises the archive writer, clip exporter and CLI. These checks
process pixels even when all controller scenes are cached. For codec
changes, also run the [deep archive test](#archive-round-trips).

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
[test-only cache](../tests/unit/control/live/cache.rs) uses one compressed
file per attempt in `recordings/.cache/live-scenes/`. The 44 entries
use about 29 MB. Git ignores them.
The original game recordings stay untouched.

On a hit, the runner opens the archive and checks its layout. It uses
the saved scenes instead of decoding the pixel stream. It always reads
the original `frames.csv`, checks both clocks and replays both controllers
from scratch. It never caches focus, actions, controller state or test
results. Every decision, safety check and expected correction still runs.

The cache checks the archive path, size, modification and available
creation times, the compiled CUDA PTX, detector and decoder sources,
native bridge, build inputs and cache format. A missing, truncated,
corrupt or stale entry triggers a new CUDA pass for that run. A missing
archive or CSV still fails the test. Cache files are disposable.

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
list every attempt, its exact frame count and expected count of detected
objects. Only the supplementary result-card test requires screenshots.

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
| **Total** | **44** | **375,651** | **750,302 policy decisions** |

Keep these files and all exports under the Git-ignored `recordings/`
directory. A fresh checkout needs the local archives to run ignored
tests. New sessions do not enter the fixed baseline automatically.

## How the regression works

1. [The runner](../tests/unit/control/live.rs) checks the layout, row
   count, zero-based frame numbers, both timestamps, monotonic ordering
   and end of the selected stream. It passes `focused` from the matching CSV row to
   each controller. Automatic archives have no manual Space samples.
2. Both policies use the same scene. Check for overflow and compare the
   whole-run detection total. For live-28 onward also check the per-frame
   object count and HUD. Earlier captures predate the current low-HP
   reader and hook search, so raw counts can differ from their logs.
3. Compare each policy's action on every frame with the recorded action
   and the explicit, policy-specific corrections relative to the archived
   build. Check press, hold and release balance, maximum hold duration,
   target and speed evidence, suspension and the final stationary stop.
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

- [CLI decision replay](../tests/integration/decisions.rs) uses live-32
  run 02. It strips action and key columns from the focus input, checks
  plans and diagnostics, and rejects a mismatched clock.
- [Labeled images and results](../tests/integration/gameplay.rs) use
  live-32 frames and three local cards under `recordings/live-28/analysis/`.
  Keep `run-02/result-before-start.png`, `run-03/result-before-start.png`
  and `result.png`. The test covers NEW RECORD, incomplete cards and a
  covered Restart label.
- [Live annotation export](../tests/unit/session/annotations.rs) writes
  the first 2,450 frames of live-32 run 05 through the annotation pipeline.
  It checks the damage event at 601, healing at 2230 and a final clip.
- [Archive round trips](#archive-round-trips) exercise the real archive
  worker and reader using live-23 run 04.

The [physics fit test](../tests/unit/physics/calibration.rs) uses known
trajectories. The [key statistics test](../tests/unit/session/stats.rs)
uses explicit transitions, including a tap between observations.
[Calibration](PHYSICS.md#refit-and-validate) remains a separate operation
for new captures with real Space timing. Neither historical manual inputs
nor partial live sessions are required for regression testing.

## Archive round trips

Both tiers read `recordings/live-23/run-04/frames.rush` directly.
The [shared test](../tests/unit/session/archive.rs) writes a temporary
RUSH0003 archive, verifies its keyframe, delta and repeat records, and
compares every decoded RGBA byte, timestamp and sample field against the
source. It also checks sparse reads around keyframes, the last sample,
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
