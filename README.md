# MADE IN RUSH

Rust and CUDA tools for the MADE IN RUSH minigame in NIKKE. The goal is
**700,000 points in one run**.

**Phase 5 adds predictive planning.** The [planner](docs/PLAY.md#predictive-planning)
compares routes through the visible scene before each input. Start with a
[decision replay](docs/PLAY.md) to inspect proposed jumps, grapples and
transfers. Capture and replay remain read-only. Live control requires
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
| Inspect live detections, input timing and outcomes | [Per-frame annotations](docs/PLAY.md#per-frame-annotations) |
| Save short gameplay clips around HP drops or gains | [Damage and healing clips](docs/PLAY.md#damage-clips) |
| Inspect individual 960 × 740 frames from live play | [Full-frame detector regression](docs/PLAY.md#full-frame-detector-regression) |
| Predict a landing or repeat the two-run calibration | [Physics](docs/PHYSICS.md) |
| Find the source, run tests or check local recordings | [Development](docs/DEVELOPMENT.md) |
| Review the architecture, score targets and remaining phases | [Plan](docs/PLAN.md) |

Use `.\target\release\rush.exe --help` to list commands. Add `--help` after
a command to see its options.
