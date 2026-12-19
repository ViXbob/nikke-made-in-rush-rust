# Development and testing

Start with the [Windows build instructions](../README.md#build-on-windows).
Run commands from the repository root. The [project plan](PLAN.md)
covers the architecture, performance targets and later phases.

## Project structure

```text
nikke-coin-rush-rust/
├── build.rs           # Compile native bridges and embed CUDA PTX
├── docs/              # Guides, calibration results and plan
├── kernels/           # CUDA kernels and shared detection layout
├── native/            # D3D11/CUDA interop and Windows video rendering
├── recordings/        # Local gameplay, annotated replays and CSV exports
├── src/
│   ├── main.rs        # CLI parsing and command dispatch
│   ├── lib.rs         # Shared library entry point
│   ├── session/       # Capture, replay, guarded live play and export
│   ├── control/       # Movement states, route timing and beam search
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
    └── integration/   # Public API, gameplay and CLI tests
```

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

To check the [live annotations](PLAY.md#per-frame-annotations) without
opening NIKKE, run the following test with both full manual runs available.
It passes the recorded frames through CUDA, the controller and the live
CSV writer, then checks every frame number, timestamp and object count.
It checks the [HP clips](PLAY.md#damage-clips) for four heals and one
hit, then compares the pixels at impact on frame 4428 of the second run
to the original. The laser checks cover the healing effects in frames
1441–1456 and 3143–3160 of the respective runs and a real beam partly
obscured by Ade at frame 4436 of the second run.
It sends no input and removes its temporary files on success.

```powershell
cargo test --release --locked live_annotations_on_recordings -- --ignored --nocapture
```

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

### Frame timing and storage

The [frame CSV](REPLAY.md#read-the-csv-files) includes the Windows frame
timestamp and callback time in microseconds. Windows can deliver multiple
updates per game tick.
Capture skips repeated or older timestamps and targets 60 samples per
second. Recorded frames retain their original timestamps.

Live p99 measures callback entry through readback and tracking, including
pixel readback when requested. Replay p99 measures the first CUDA pass,
including upload, readback and sorting. Both exclude warm-up, drawing,
encoding, Windows frame delivery, background writes and game reaction.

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

## Local recordings

The Phase 5.5 fixture uses the five `recordings/live-27/run-XX/`
directories with their original `frames.rush` and `frames.csv` files.
It checks the mixed healing pose, projectile above the chandelier, a
clipped hook, red HP, triple rabbits and the missed transfer windows.
Run it offline with the CUDA release build.

```powershell
cargo test --release --locked --lib phase55_live27_regressions -- --ignored
```

The live-28 checks use the three original runs and their focus logs.
The card test also needs `recordings/live-28/analysis/result.png` and
`result-before-start.png` in each of its `run-02` and `run-03` folders.
The tests cover all three scores, including the NEW RECORD banner,
and verify that a covered Restart label prevents automatic restart.
Run 2 holds Space through 3626–3628, releases at 3629 and proposes
the next transfer at 3647. The footage has no hook from this new shot.
The test checks release at 3652 and preserves the other runs' actions.

```powershell
cargo test --release --locked --lib phase55_live28 -- --ignored
cargo test --release --locked --test integration live_28_training_results -- --ignored
```

The live-29 fixture reads all five archives and their original focus logs.
It checks every action outside the recovery windows. In run 2 the shot
at 6775 must survive the healing flash, the high hook leaving the scan
area and a repeated settling frame. Runs 3 and 4 test two-tick advances.
Run 5 checks an earlier grapple, a jump over a measured table during a
blink and a swing through interrupted healing markers. Run it with
`cargo test --release --locked --lib phase55_live29 -- --ignored`.

Live-30 adds five more complete archives with their focus logs. Run
`cargo test --release --locked --lib phase55_live30 -- --ignored` to
check the healing holds, the reappearing runner at the edge of a gap,
the two high-speed misses and the complete 671,975 action sequence.

Live-31 uses all five archives and the original focus logs. Run
`cargo test --release --locked --lib phase55_live31 -- --ignored` to
check the gap transfers at 6683 and 11894, the Rush catch and exit in
run 2, and the first grapple through healing in run 4. The fixture
compares every other action with the recorded input decisions. A
different dispatch changes the trajectory, so replay can check when
the controller would fire but cannot verify a new catch or score.

For survival tests, record five live outcomes. Count HP depletion only
when the HP trace and final images rule out a fall. A zero reading alone
does not establish the cause. Count uncertain outcomes against the target.

Use the [diagnostic replay](PLAY.md#phase-55-replay-and-diagnostics)
to compare policies on a full run. Clip-only replays lack the approach
history. Check all available automated histories before live testing.

The full suite uses the four recordings below and the live fixtures listed here.
All recordings stay local and are excluded from Git.

The CPU recording regression needs
`recordings/live-23/run-04/frames.rush` in either version 2 or version 3
and about 5 GB of temporary space.
It feeds all 10,603 frames through the archive worker, checks every
decoded RGBA byte and sample against the original, checks selected frames,
and removes the temporary archive on success. The original 13.38 GB
recording took 4.90 GB with version 3.

```powershell
cargo test --release --locked --lib live_23_run_04_lossless_replay -- --ignored --nocapture
```

The full suite includes the recording regression and the gameplay tests.

```powershell
cargo test --release --locked -- --include-ignored
```

The [transfer regression](../tests/unit/transfer.rs) uses `frames.csv`,
`objects.csv` and `damage-006502.rush` under `recordings/live-10/run-01/`.
The clip starts mid-swing, three frames before the transfer. The test
reconstructs the preceding controller state from the live observations
and runs CUDA on the 41 clip frames with their recorded timestamps and
focus state. Recorded actions serve only as a comparison. The clip alone
contains no manual Space samples.

The swing recovery test uses `frames.csv`, `objects.csv` and
`healing-005170.rush` under `recordings/live-12/run-01/`. It restores
the first 5,135 observations, reruns CUDA on the last 105 frames, and
checks the release and next shot. Neither fixture can predict whether
a different input would have caught the next chandelier.

The successful landing test uses `frames.csv`, `objects.csv` and
`healing-004202.rush` under `recordings/live-13/run-01/`. It compares
all 126 clip actions against the live decisions, including 18 holds using
the healing crosses, the planned release and the return to the platform.
The closing-window test also uses `damage-007001.rush` from that run.
It runs CUDA on frames 6966–7089, then checks the final gap using the
remaining logged boxes. The shots at 6993 and 7401 are predictions.

The high-speed obstacle test uses `frames.csv` and `objects.csv` from
`recordings/live-16/run-01/`. The shield absorbed the collision without
a sudden HP change, so there is no damage clip. The test compares all
actions before frame 6042, checks the new tap and tests six observations
around the predicted contact for floor support and hazards.

The later chandelier tests replay all frame and object rows from
`recordings/live-17/run-01/` and both attempts in `recordings/live-18/`.
They check the original actions up to each changed decision. Two cases
exercise a first grapple while the pose is hidden. The other checks a
transfer during a fast descent with two lamps visible. These logs cannot
show the outcome of an alternative input. The manual recording tests
also check two low catches and replay the saved ending clips.

The healing and damage tests use both attempts in `recordings/live-19/`.
They reconstruct the approach from `frames.csv` and `objects.csv`, then
run CUDA on `run-01/ending-001935.rush` and `run-02/ending-004628.rush`.
Check the gap jump at 2016, the grapple at 4698 and continued motion at
4746 while a laser is split around Ade.

All three attempts in `recordings/live-21/` include a chocolate pickup
during a rotating descent. The regression uses the two CSVs per run and
`run-01/healing-004377.rush`, `run-02/healing-008505.rush` and
`run-03/healing-004256.rush`. It checks the entire approach, the
recovered pose and the proposed transfer. The old footage contains
no corresponding hook, so each hold must end without a retry.

The three attempts under `recordings/live-22/` need their CSVs and
`run-01/ending-003727.rush`, `run-02/ending-006510.rush` and
`run-03/ending-006662.rush`. The tests check the 37 px platform step,
two Rush entrances, the closing transfer at 6611 and the first shot
at 6745. The original player missed both shots. Replay verifies the
decisions but cannot show how the game would have responded.

The five attempts under `recordings/live-23/run-01/` through `run-05/`
use `frames.rush` and `frames.csv`. The regression decodes every image
with `Replay`, reruns CUDA, checks both timestamps and passes the original
focus flag to the controller. It checks the 310 confirmed catches,
including all Rush and closing transfers, the changed decisions in each
run, and the five stationary stops. The earlier analysis executable
predates the RUSH0003 archive format.

The live-24 test replays all 12,012 frames in `recordings/live-24/run-01/`.
It uses the focus flags from `frames.csv` and verifies the 114 original
attachments. At 11974 the healing crosses replace the last visible pose.
The test checks two holds, a release at 11976 and a new transfer at 11990.
The original frames contain no projectile from that shot, so the test
also checks that Space comes back up and there is no retry.

The live-25 run 3 test uses the annotations and `healing-004160.rush`.
The hook leaves before the pickup. The crosses rise with Ade's last
two visible poses above a gap that extends to the right edge. The test
checks the continued hold at 4167, release at 4175 and transfer at 4193.

The obstacle and laser regressions also use live-22 run 3
`damage-006499.rush`, live-25 run 4 `damage-006904.rush`, run 5
`healing-004960.rush` and the live-26 CSVs and clips. Check the four
triple-rabbit jumps, including live-22 at 6486 followed by a grapple at
6582 during a damage blink. In live-26,
verify rabbit jumps at 7824 and 7046 in runs 1 and 5. Run 2 should
transfer over the laser at 3767 and finish the later jump tap at 7739.
Run 3 should retain the swing across a duplicate and transfer at 7744.
In run 4, check that Space stays down at 5054, comes up at 5074 and
the controller proposes a transfer at 5088. The shielded landing in
run 5 should keep its original actions. The following command runs
all the automatic transfer fixtures without the manual recordings.

```powershell
cargo test --release --locked control::transfer_tests:: -- --ignored
cargo test --release --locked control::planner::
```

With only the four manual recordings available, use
`cargo test --release --locked -- --include-ignored --skip control::transfer_tests:: --skip live_23_run_04_lossless_replay`.

The tests cover the jump spark over a platform, a two-sided gap, grapple
and pickup positions, false anchors among coins, obscured terrain in the
Rush wipe, HUD counters in the short clips and the result cards from the
two longer runs. The physics regression also refits
the model on both runs and checks the built-in coefficients and timing
allowances. See [Physics](PHYSICS.md#refit-and-validate) to repeat the fit.
The [decision regression](../tests/integration/decisions.rs) runs the
read-only CLI on both long recordings and checks the proposed key
transitions, suspension behavior, planning delays, multi-action routes
and landing evidence. The CLI reports controller p99 separately from
CUDA p99. It times the complete decision call on every observation.

| Clip | Frames | Player | Contact point | Frames with a gap | Frames with a laser |
| --- | ---: | ---: | ---: | ---: | ---: |
| `manual-run.rush` | 720 | 652 | 648 | 291 | 136 |
| `space-validation.rush` | 240 | 240 | 240 | 0 | 177 |
| `real-01.rush` | 5,912 | 5,116 | 5,075 | 1,902 | 1,090 |
| `real-02.rush` | 8,439 | 7,427 | 7,389 | 3,442 | 1,129 |

The CUDA detector found table or rabbit obstacles on 635 frames of run 1
and 528 of run 2. Chocolate appeared on 68 and 62 frames respectively.
Examples include the table at frame 1104 in run 1, the rabbit at frame
2736 in run 2 and the chocolate at frames 1398 and 3394 in run 1.
In run 2 the orange HP gauge reads 50% at frame 5372, 42% at frame
6000 and 37% at frame 6490. Frame 6730 shows 67% Rush instead.

These counts include transitions and result screens. They measure
coverage. Precision and recall require separate labels. During the Rush
transition in `manual-run.rush`, terrain is unknown on frames 572–622.
The player detector also loses the character during parts of the wipe.
A missed observation produces no detection or motion estimate for that object.

### Result cards

The first long run provided the score calibration frame (5,580). The
second provided an independent test (8,100). The reader returned 232,445
on 415 frames of the first run and 370,275 on 406 frames of the second.
Every other frame had a blank `total_score`. Both totals matched the visible
cards. In-game distance and gold can jump backwards, for example at
frames 2,589 and 1,551 of the first run. Treat these counters as provisional.

```powershell
cargo test --release --locked full_run_results -- --ignored
.\target\release\rush.exe replay recordings\real-02.rush --frame 8100
```

### Space events

The four-second `recordings/space-validation.rush` started on the first
Space press. It contains seven presses, six releases and 240 frames.
Space remained down at the end. Check the saved event sequence and
compare the recorded GPU results with a fresh replay.

```powershell
cargo test --release --locked manual_space_events -- --ignored
.\target\release\rush.exe replay recordings\space-validation.rush --verify
```

### Platform labels

The 12-second recording in `recordings/manual-run.rush` covers jumps,
grapples, gaps, shield effects, and the transition into Rush Mode. The
original kernel reproduced all 720 stored results. The revised kernel
intentionally changes 575 results, including small differences in span
or support. Skip `--verify` for this older recording. The CSV column
`match` compares against the original kernel. Use the separate regression
test below to check against human labels.

With the local recording present, run the labeled regression test and
inspect the exposed platform on the right in frame 395.

```powershell
cargo test --release --locked labeled_gameplay_frames -- --ignored
.\target\release\rush.exe replay recordings\manual-run.rush --frame 395
```

The test checks 15 hand-labeled frames with a horizontal tolerance of
three pixels and a vertical tolerance of two pixels. These are calibration
examples. Assess generalization on a separate run before using detections
to plan jumps.
