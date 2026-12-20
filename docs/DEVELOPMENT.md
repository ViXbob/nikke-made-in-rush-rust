# Development and testing

Start with the [Windows build instructions](../README.md#build-on-windows).
Run commands from the repository root. The [project plan](PLAN.md)
covers the architecture, performance targets and later phases.

## Project structure

```text
nikke-coin-rush-rust/
├── build.rs           # Compile native bridges and embed CUDA PTX
├── docs/              # Guides, calibration results and plan
│   ├── play/          # Controller, logs and historical results
│   ├── phase-5.5/     # Tracking, transfers and healing designs
│   └── phase-5.6/     # Calibration, validation and batch learning
├── kernels/           # CUDA kernels and shared detection layout
├── native/            # D3D11/CUDA interop and Windows video rendering
├── recordings/        # Local gameplay, annotated replays and CSV exports
├── src/
│   ├── main.rs        # CLI parsing and command dispatch
│   ├── lib.rs         # Shared library entry point
│   ├── session/       # Capture, replay, guarded live play and export
│   ├── control/       # Movement states, route timing and beam search
│   ├── calibration/   # Automatic archive import, fitting and matched replay
│   ├── model/         # Validated snapshots and bounded batch updates
│   ├── capture.rs     # Window selection, D3D11 frames and timestamps
│   ├── space.rs       # Focused Space events
│   ├── recording.rs   # Recording format, reader and writer
│   ├── recording/     # RUSH0003 delta codec
│   ├── vision.rs      # Rust interface to the CUDA detector
│   ├── tracking.rs    # Track associations and frame velocities
│   ├── view.rs        # Preview and annotated video interface
│   └── physics/       # Observations, motion, fitting and prediction
└── tests/
    ├── unit/          # Private module tests
    │   └── control/   # Controller scenarios and recorded replays
    └── integration/   # Public API, gameplay and CLI tests
```

### Controller modules

[Live play](../src/session/play.rs) and [decision replay](../src/session/replay/decisions.rs)
use the same [policy runner](../src/control/learning.rs). It runs the active
controller and, in shadow mode, a separate candidate. Use this map to
find the code behind a [decision reason](play/controller.md).

| Responsibility | Source |
| --- | --- |
| Observation order, suspension, Rush startup and pose loss | [control/mod.rs](../src/control/mod.rs) |
| Flight state, taps, holds, landing estimates and shot selection | [flight.rs](../src/control/flight.rs) |
| Projectile progress and pending holds | [grapple.rs](../src/control/flight/grapple.rs) |
| Confirmation, fitted trajectory, descent and hold duration | [swing.rs](../src/control/flight/swing.rs) |
| Confirmed swing transitions and released flight through pose loss | [continuity.rs](../src/control/flight/continuity.rs) |
| Hook clipping, cross motion and pose evidence | [attachment.rs](../src/control/belief/attachment.rs) · [healing.rs](../src/control/flight/healing.rs) |
| Pose and hazard history, damage blink | [history.rs](../src/control/history.rs) · [blink.rs](../src/control/blink.rs) |
| State estimates, motion cadence and object association | [belief.rs](../src/control/belief.rs) · [cadence.rs](../src/control/belief/cadence.rs) · [objects.rs](../src/control/belief/objects.rs) |
| Takeoff, clearance and alignment checks | [route.rs](../src/control/route.rs) |
| Beam search, route costs and transfer windows | [planner.rs](../src/control/planner.rs) · [world.rs](../src/control/planner/world.rs) · [window.rs](../src/control/planner/window.rs) |
| Short descent, interception and first-action ranking | [descent.rs](../src/physics/descent.rs) · [gap.rs](../src/control/planner/window/gap.rs) · [rank.rs](../src/control/planner/rank.rs) |
| Reviewed measurements and offline profile | [reviewed.rs](../src/calibration/reviewed.rs) · [fit.rs](../src/calibration/fit.rs) · [default.json](../src/model/default.json) |
| Batch updates, validation and replay | [batch.rs](../src/model/batch.rs) · [validation.rs](../src/model/validation.rs) · [evaluate.rs](../src/calibration/evaluate.rs) |
| Keyboard ownership and emergency release | [keyboard.rs](../src/session/play/keyboard.rs) |

## Run the tests

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
```

All test code lives under [tests/](../tests/). The default suite needs a
compatible GPU for synthetic image tests. It runs with NIKKE closed.

- [Unit tests](../tests/unit/) exercise private module behavior. Each source
  module loads its test file with `#[cfg(test)]` and `#[path]`. Run them
  with `cargo test --release --locked --lib`.
- [Integration tests](../tests/integration/) exercise the public detector,
  recordings and the compiled CLI. Cargo builds one target from
  [main.rs](../tests/integration/main.rs). Run it with
  `cargo test --release --locked --test integration`.

To check the [live annotations](play/data.md#per-frame-annotations)
offline, replay the beginning of live-32 run 05 through the annotation
writer. The test checks frame identity, object counts, damage at
601, healing at 2230, clip pixels and the final clip. It sends no
input and removes its temporary files on success.

```powershell
cargo test --release --locked live_annotations_on_recordings -- --ignored --nocapture
```

Controller tests live in [tests/unit/control](../tests/unit/control/).
The [controller fixtures](../tests/unit/control/controller.rs) support
separate tests for [routes](../tests/unit/control/routes.rs),
[grapples](../tests/unit/control/grapples.rs),
[healing](../tests/unit/control/healing.rs) and
[Rush](../tests/unit/control/rush.rs). Phase 5.5 has its own
[timing](../tests/unit/control/phase55/timing.rs) and
[recovery](../tests/unit/control/phase55/recovery.rs) cases.

Use the existing test filters to focus on a subsystem. The default
suite skips local recordings.

```powershell
cargo test --release --locked --lib control::tests::
cargo test --release --locked --lib control::planner::
cargo test --release --locked --lib control::tests::phase55_
```

## Local recordings

The [fixture catalog](FIXTURES.md) describes the 44 fixed live runs
and the supplementary checks. The [shared runner](../tests/unit/control/live.rs)
always starts at the first frame. Each [listed attempt](../tests/unit/control/live/expectations.rs)
uses its original `frames.rush` and `frames.csv` to check three controllers.
The [supplementary CLI tests](../tests/integration/phase56.rs) cover the
nineteen live-33 through live-38 attempts, two live-39 cases and one live-40 case. The separate
[Phase 5.6 workflow](phase-5.6/workflow.md#compare-and-reproduce) compares
the 63-run baseline plus the live-39 and live-40 attempts in chronological order. Check a saved
session directly with `replay-batch --journal recordings\live-36`.
The suite fails on a missing required attempt or clock mismatch.

```powershell
cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture
```

The [scene cache](FIXTURES.md#scene-cache) saves the CUDA output for
controller comparisons, CLI decision tests and annotation export tests.
Use `RUSH_REPLAY_MODE=fresh` for
an end-to-end detector or archive verification.

For the independent export, archive, result-card and CLI checks, run
the [routine suite](FIXTURES.md#run-the-checks). For codec and recording
changes, also run the [deep archive test](FIXTURES.md#archive-round-trips).
Keep all recordings, result cards and exports local under `recordings/`.

## Implementation notes

### Build and detection

[build.rs](../build.rs) uses `cudarc` and NVRTC to embed PTX for `compute_89`. MSVC
compiles the D3D11 bridge. The build does not invoke `nvcc` or
`cudafe++.exe`. The capture adapter must support CUDA.

A reusable CUDA-registered D3D11 texture feeds the normalization kernel.
It averages BGRA pixels into RGBA at a maximum width of 960 pixels.
The aspect ratio sets the height. When downscaling a wider window would
yield 739 or 741 rows, the kernel samples 740 rows directly so the
detector can use the calibrated grid. The source must have at least 740
rows. Both 2764 × 2130 and 2669 × 2059 become 960 × 740, including the
borders and title bar. Older recordings retain the size in their header.

The scene kernels use a centered 960 × 740 reference layout. They check
the counter plates, identify the floor by both rims and the base, and
require the chandelier chain and lamp dividers to match. Parallel
connected components group colored regions. A ring template rejects
bright scenery around coins. Small digit masks read the HUD. Calibrate
again after layout or artwork changes.

### Offline CUDA batches

[BatchReplay](../src/session/batch.rs) hands the decoder one pinned
buffer while the [detector](../src/vision/batch.rs) owns the other.
Each worker has one non-blocking CUDA stream, two host inputs, one
device workspace and one pinned output. Each full input slot reuses
its own CUDA graph. A short final batch submits only its real frames.
The [bridge](../native/interop.cpp) drains in-flight work before
freeing buffers, including on errors and early exits.

The grid's Y dimension selects the image. Every image has private
rows, pose statistics, component storage and scene data. One warp
per [pose row](../kernels/pose.cuh) reduces pixel statistics and
selects a healing marker with the original centered and left-first
tie order. The floor search evaluates just the calibrated band.
Equal support favors the first row. Live capture uses the same
kernels with one image and no offline read-ahead.

At 960 × 740 a batch of 16 uses about 87 MiB of pinned memory
and 138 MiB of device buffers per worker, excluding the CUDA context
and module. Use [serial replay](REPLAY.md#offline-batching) to
inspect single-frame behavior or reduce memory use.

### Frame timing and storage

The [frame CSV](REPLAY.md#read-the-csv-files) includes the Windows frame
timestamp and callback time in microseconds. Windows can deliver multiple
updates per game tick.
Capture skips repeated or older timestamps and targets 60 samples per
second. Recorded frames retain their original timestamps.

Live p99 measures callback entry through readback and tracking, including
pixel readback when requested. Serial replay p99 measures the first CUDA pass,
including upload, readback and sorting. Both exclude warm-up, drawing,
encoding, Windows frame delivery, background writes and game reaction.
Batched replay reports throughput over the full processing loop,
including decoding, requested verification, tracking and export.

Manual capture and the full live archive each use a dedicated CPU worker
with room for six queued frames. The worker reuses the previous image,
scratch buffers and Zstandard context. Manual capture drops packets on
overflow and carries their Space events to the next saved frame. In play,
the annotation worker waits for archive capacity. If the capture queue
fills, play stops and reports an incomplete export. The capture callback
never waits for compression. Let the workers drain before closing the program.

New recordings and clips use `RUSH0003`. The [reader](../src/recording.rs)
also accepts independent LZ4 blocks from `RUSH0001` and `RUSH0002`.
Version 3 retains the version 2 dimensions, timestamps, Space state and
events, and platform edge. The little-endian payload length includes
one tag byte. Zero still ends the recording. A migrated version 1 file
has an optional eight-byte `POLL0001` marker after the zero terminator.
It retains the old distinction between an undetected press and a confirmed
release. Its records still have the version 3 event count.

| Tag | Image payload |
| --- | --- |
| `K` | Frame 0 and every 60th frame use a zero reference. |
| `D` | Changed pixels use the preceding image as the reference. |
| `R` | The previous image repeats. The tag is the entire payload. |

For `K` and `D`, the [codec](../src/recording/delta.rs) subtracts the reference
RGBA bytes modulo 256 and stores four planes in order, ΔG, ΔR − ΔG,
ΔB − ΔG and ΔA. Each block is compressed with Zstandard level 1 and a
checksum. Repeated images keep separate timestamps and inputs. When
skipping frames, replay keeps only file offsets and lengths for the
current group, so selecting a single image decodes at most 60 frames.

On x86-64 the [SSE2 implementation](../src/recording/delta/sse2.rs)
converts 16 RGBA pixels per block. The scalar loop handles any partial
block and other architectures. Both paths use the same byte arithmetic
and recording format. The [codec tests](../tests/unit/recording.rs)
compare decompressed planes to an independent scalar calculation.
Run the [deep archive check](FIXTURES.md#archive-round-trips) after
changing either path.
