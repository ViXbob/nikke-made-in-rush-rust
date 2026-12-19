# MADE IN RUSH

The [project plan](docs/PLAN.md) targets 700,000 points in one run.
Phase 5 shares one CUDA detector and one Rust beam search planner between
replay and live play. A CPU vision fallback is future work.

## Build and test

Run from the repository root in a standard PowerShell. Use x64 MSVC Rust,
Visual Studio C++ tools and CUDA Toolkit 13.2. See the [README](README.md)
for `CUDA_PATH` and `PATH` setup. The tested GPU is an RTX 4090.

```powershell
cargo build --release --locked
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
```

The default suite needs CUDA and runs with NIKKE closed. With the four
manual recordings and [live fixtures](docs/DEVELOPMENT.md#local-recordings)
from runs 10, 12, 13, 16, 17, 18, 19 and 21 through 31, run
`cargo test --release --locked -- --include-ignored`.
For just the four manual recordings, append
`--skip control::transfer_tests:: --skip control::phase55_tests:: --skip live_23_run_04_lossless_replay --skip live_28_training_results`.

## Implementation

- Keep CLI parsing in `src/main.rs`, capture and replay workflows in
  `src/session/`, and motion fitting and prediction in `src/physics/`.
- Live capture and replay share the same CUDA kernels. Keep object IDs
  and struct layouts in `kernels/terrain.h` and `src/vision.rs` in sync.
- Preserve the NVRTC build in `build.rs`. It embeds PTX for `compute_89`
  and uses MSVC for `native/`. Running `nvcc` previously triggered
  repeated `cudafe++.exe` errors on this machine.
- The game targets 60 FPS. Use timestamps to account for dropped frames.
  Space events share a clock with `observed_us`. The [physics model](docs/PHYSICS.md)
  uses 960 × 740 reference pixels and positive scroll speed.

## Workflow

- Before every commit, check for regressions on both recorded runs and
  the latest live data. Require a verified live score above the previous
  committed best (currently 589,045). Keep changes uncommitted if either
  check fails. Only start live play when requested.
- Test [automatic play](docs/PLAY.md) on both recordings first. Keep
  `src/control/` independent of manual key data and Windows input.
  Live input requires `play --send-input` and F8, `--restart` or `--start`.
  For a requested automatic live test, use `--start` to recognize the
  title, settings, pause or training result screen automatically. The
  first attempt may affect rankings. Use `--restart` for training-only
  requests. Each repeat requires the previous verified training result.
  Respect the requested run, UAC and score limits. F12 stops the session.
  Live control saves lossless 960 × 740 frames and per-frame and per-object
  CSVs under `recordings/`. The index in `frames.rush` matches `frames.csv`.
- Prefer [replay](docs/REPLAY.md) for debugging. For [live capture](docs/CAPTURE.md),
  observe Space only while NIKKE has focus. Jump and grapple both use Space.
  The recorder needs matching Windows privileges to read it.
- Keep recordings, screenshots and exports local under the Git-ignored
  `recordings/` directory. They may show account information.
- Put all tests under `tests/`. Load private tests from `tests/unit/`
  with `#[cfg(test)]` and `#[path]`. Register integration modules in
  `tests/integration/main.rs`.
- Use `git mv` for file moves. When committing a reorganization, commit
  pure renames first and content changes separately.
