# MADE IN RUSH

Rust and CUDA tools for the MADE IN RUSH minigame in NIKKE.
Three of 120 live runs cleared the 700,000-point goal.
[Live-42 run 06](docs/play/results.md#training-record) set the record at **753,240 points**.

![Live-23 through live-56 scores in run order, with a trailing 10-run average, the best score so far and the 700,000-point goal.](docs/play/live-runs.svg)

Download the [interactive chart](docs/play/live-runs.html) and open it in a
browser to adjust the moving average, inspect individual runs or sort by score.

Start with a [decision replay](docs/PLAY.md#review-decisions-offline)
to inspect proposed jumps, grapples and transfers. The
[planner](docs/play/controller.md#predictive-planning) compares routes
before each input. Phase 5 is the default. Add
[`--phase55`](docs/PLAY.md#phase-55-replay-and-diagnostics) to use
tracking and transfer timing. The optional
[Phase 5.6 modes](docs/phase-5.6/workflow.md#choose-a-policy) support
calibration, online adaptation and learning between attempts in one batch.
[Phase 5.7](docs/phase-5.7/README.md) adds shared ground and takeoff
evidence. Use `--phase57 online` to replay with the current learned profile.
Opt into [Phase 6 collection shots](docs/phase-6.md) with `--phase6 online`.
After a swing, the controller can cast through elevated pickups on a clear
landing without targeting another lamp.
See [training results](docs/play/results.md) for the record and the
[live-38 results](docs/play/results.md#live-38).

Capture and replay remain read-only. Live control requires
`play --send-input` and F8 in NIKKE, an explicit
[automatic start or resume](docs/PLAY.md#start-from-the-event-menu) or a
[training restart](docs/PLAY.md#automatic-training-restart). F12 stops play.

## Build on Windows

Use the x64 MSVC Rust toolchain, Visual Studio C++ tools and CUDA Toolkit
13.2. Set `CUDA_PATH` to the toolkit directory and add its `bin\x64`
directory to `PATH`. The tested GPU is an RTX 4090. Capture and replay
require CUDA. Live capture also needs D3D11 on the same adapter.

Run all examples from the repository root in PowerShell. Build in a
standard terminal. The first prediction works with NIKKE closed and
requires no recordings.

```powershell
cargo build --release --locked
.\target\release\rush.exe predict --speed 740
```

At 740 pixels per second, expect a landing about 503 ms after a ground
press and about 372 pixels of travel.

## Offline regression

The [live fixture suite](docs/FIXTURES.md) checks **44 fixed runs** from
live-23 through live-32 and **nineteen supplementary runs** from live-33 through live-38.
These 63 baseline attempts contain 564,262 frames. Two live-39
checks add 18,628 frames and the live-40 check adds 4,221.
Each uses its original focus flags. The separate
[full-history comparison](docs/phase-5.6/workflow.md#compare-and-reproduce)
also checks model updates and protected actions across all 66 runs. All checks run offline.
Run the default tests without recordings. Use the second command when
the local archives are available.

```powershell
cargo test --release --locked
cargo test --release --locked -- --include-ignored --test-threads=10
```

The routine suite round-trips 300 frames through the archive writer.
For recording and codec work, also run the
[full 10,603-frame check](docs/FIXTURES.md#archive-round-trips).

For controller iterations, [reuse the local CUDA detections](docs/FIXTURES.md#scene-cache)
and replay the three controllers on the 44 fixed runs without repeating the separate
archive and export tests.

```powershell
cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture
```

## Check live capture

Open MADE IN RUSH in the Windows client. A paused run with a visible
platform works for this check.

```powershell
.\target\release\rush.exe check
.\target\release\rush.exe capture --seconds 5
```

The first command compares live and replay detections on one frame. The
second reports five seconds of capture statistics. Neither command saves
frames or reads Space.

## Guides

| Task | Guide |
| --- | --- |
| Preview live detections, check Space or record manual play | [Capture](docs/CAPTURE.md) |
| Inspect a frame, export annotated video or read the CSV columns | [Replay](docs/REPLAY.md) |
| Check decisions on recordings, preview live or arm automatic play | [Play](docs/PLAY.md) |
| Understand action reasons, flight recovery and route choices | [Controller](docs/play/controller.md) |
| Inspect live detections, input timing, lossless frames or HP clips | [Play data](docs/play/data.md) |
| Review verified scores and historical replay results | [Results](docs/play/results.md) |
| Predict a landing or repeat the two-run calibration | [Physics](docs/PHYSICS.md) |
| Find the source and run tests | [Development](docs/DEVELOPMENT.md) · [Recording fixtures](docs/FIXTURES.md) |
| Review the architecture, score targets and remaining phases | [Plan](docs/PLAN.md) |
| Review confirmed swing recovery and gap transfers | [Phase 5.5 designs](docs/phase-5.5/README.md#implemented-behavior) |
| Review Phase 5.6 implementation, evidence and remaining work | [Design and status](docs/phase-5.6/design-and-status.md) · [Long-term design](docs/phase-5.6/README.md) |
| Inspect Phase 5.7 motion estimates and healing jumps | [Design](docs/phase-5.7/README.md) · [81-run validation](docs/phase-5.7/validation.md) |
| Fit a model, compare the four modes and reproduce a batch | [Phase 5.6 workflow](docs/phase-5.6/workflow.md) |

Use `.\target\release\rush.exe --help` to list commands. Add `--help` after
a command to see its options.
