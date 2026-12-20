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

The default suite needs CUDA and runs with NIKKE closed. The
[regression corpus](docs/FIXTURES.md) consists of **44 complete live
runs** from live-23 through live-32, with 375,651 frames. The routine
suite adds thirteen live-33 through live-37 CLI replays for a total of
57 runs and 505,220 frames, plus a 300-frame archive round trip.

```powershell
cargo test --release --locked -- --include-ignored --test-threads=10
```

For recording, codec or archive changes, also run the
[deep archive check](docs/FIXTURES.md#archive-round-trips). It rewrites
all 10,603 frames of live-23 run 04 and needs about 5 GB of temporary
space. The routine command excludes this test even with `--include-ignored`.

```powershell
cargo test --release --locked --features deep-archive --lib session::archive::tests::live_23_run_04_full_archive -- --ignored --exact --nocapture
```

For controller changes, replay all 44 runs with

```powershell
cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture
```

The [offline scene cache](docs/FIXTURES.md#scene-cache) reuses CUDA
detections across controller edits, CLI decision tests and annotation
tests. Phase 5, Phase 5.5 and online Phase 5.6 run on the fixed corpus.
For Phase 5.6, [import and evaluate the complete history](docs/phase-5.6/workflow.md#compare-and-reproduce)
and verify the chronological journal. Through live-37 this covers 57
attempts and 505,220 frames. Keep the original 47-attempt Phase 5.5
comparison separate from comparisons against an earlier Phase 5.6 model.
Use the [numeric rule catalog](docs/phase-5.6/numeric-rules.md) when
adding a policy or detector threshold. Keep snapshots and reports local.
Only the reviewed aggregate profile belongs in `src/model/default.json`.
On a cold checkout, build the cache with the 44-run command or the importer.
Use five or fewer workers for a fresh CUDA pass.
Use `RUSH_REPLAY_MODE=fresh` to recheck pixels and CUDA end to end,
including after GPU or driver changes. Every attempt still needs its
original `frames.rush` and `frames.csv`.
Use the CSV's focus and both timestamps. Never feed recorded actions
or key states to the controller. Missing runs must fail the regression.
Do not substitute clips or depend on deleted manual or partial runs.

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

- For documentation and file organization, check links and paths. For
  behavior-preserving refactors, run the relevant tests and compare
  replay decisions. These changes require no new live score.
- Before committing gameplay changes, check all 44 retained runs and
  any newer complete live data. Require a verified live score
  above the [best verified training score](docs/play/results.md#training-record).
  Keep gameplay changes uncommitted if either check fails. A checkpoint
  with a lower score leaves the record unchanged.
- Only start live play when requested.
- Run all 44 replays before testing [automatic play](docs/PLAY.md) live.
  Review the first differing decision in each affected run. Keep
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
