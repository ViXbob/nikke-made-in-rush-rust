# MADE IN RUSH • Phase 3

Capture the Windows NIKKE window, detect the player and scenery on CUDA,
and predict jump and grapple landings from recorded manual play.
**This version only observes.** It sends no keyboard or mouse input. It
does not attempt a score or control the game.

## Quick start

Use PowerShell in the repository root. Start the native Windows client
and open MADE IN RUSH. A paused run works for checking the starting platform.

```powershell
cargo build --release --locked
.\target\release\rush.exe check
.\target\release\rush.exe capture --seconds 5
```

`check` compares one live detection with the result of uploading its pixels
again. An empty detection has zero support. The `capture` command measures
capture and detection without saving frames or sampling keys.

### Preview and export detections

Run these from a standard PowerShell. Replay uses only local files. The
live preview opens a separate window without taking focus from the game.

```powershell
.\target\release\rush.exe replay recordings\manual-run.rush --preview
.\target\release\rush.exe replay recordings\manual-run.rush --verify-scene --csv recordings\run02.csv --detections recordings\objects02.csv
.\target\release\rush.exe replay recordings\manual-run.rush --annotated recordings\review02.mp4
.\target\release\rush.exe replay recordings\manual-run.rush --frame 395 --annotated recordings\gap02.png
.\target\release\rush.exe capture --seconds 30 --preview
```

Choose new output paths each time. MP4 export uses the Windows Media
Foundation H.264 encoder at 1152 × 768, using the original frame times.
The preview and export use the same drawing code. Previewing a live
capture adds a pixel readback and a one-frame queue for drawing. A slow
display skips updates. Capture without recording or preview reads back
only the detections. No Space reader runs for a preview alone.

### Predict a landing

The built-in [physics profile](src/physics/reference.rs) uses both long
manual runs. The first example starts at a ground press. The second starts
on the third frame of a confirmed hook attachment, using the hook's X on
that frame. Use the positive speed of the moving world in 960 × 740 pixels
per second. The commands run offline and do not require the recordings.

```powershell
.\target\release\rush.exe predict --speed 740
.\target\release\rush.exe predict --speed 740 --hook-x 430
```

At that speed a jump takes about 503 ms and covers 372 px. The example
grapple has about 1,034 ms and 765 px of travel remaining. The output
includes a timing allowance and 17 trajectory samples. The forecasts
assume constant scrolling and no further attachment. A platform may be
outside the viewport at the time of prediction.

### Refit and validate

Use two different `RUSH0002` recordings with Space timing. The current
calibration targets the 960 × 740 analysis layout. Each run needs at least
three isolated jumps, five complete grapples and varied hook positions
and speeds. Use fresh output names on each invocation.

```powershell
.\target\release\rush.exe calibrate recordings\real-01.rush recordings\real-02.rush --csv recordings\validation.csv --traces recordings\trajectories.csv
cargo test --release --locked recorded_physics -- --ignored
```

The command replays CUDA detections from the original files. It trains
on one run, predicts the other, swaps the two, and finally prints the
pooled coefficients. Recalibration leaves the built-in profile unchanged.
The regression test checks that both runs reproduce that profile.

- `--csv` records every Space press. `reference_frame` is the last sample
  before a jump press or the hook confirmation frame. Times are relative
  to the press for a jump and confirmation for a grapple. Horizontal
  travel includes the time from the reference frame to the press.
- `--traces` pairs each predicted foot Y with the observation at the
  same elapsed time on completed flights. Y increases downwards.
- A blank value means insufficient evidence. A `transfer` leads into a
  new attachment. A `no_contact` row lacks a confirmed landing within
  the observation window. An `unconfirmed` press has neither a clear
  jump nor a settled hook. These rows do not count toward landing error.

See [the measurements and limitations](PHYSICS.md) before using predictions
for decisions.

### Interpreting the overlay and CSV files

The center shows the playable area. The side panels summarize movement,
the HUD and visible objects. The numbers on tags are match scores from
0 to 100. They indicate supporting evidence, without a calibrated
probability of correctness.

| Mark | Measurement |
| --- | --- |
| Mint face box and cross | Ade's head and estimated lower contact point. The latter can move relative to her feet during a spin. |
| Mint horizontal line | Top of each supported platform span. |
| Dashed red line | A gap with visible background beneath the floor level. An unmarked interval is unknown. |
| Red brackets | A green laser barrier. The colored region approximates the hazard. |
| Blue cross and gold brackets | Chandelier center and visible grapple hook. These can differ during a swing. |
| Gold and silver corners | Individual coins whose color and rim passed the checks. |
| Violet brackets | Map fragment, shield pickup or magnet. The shield bubble around Ade is tracked separately. |

`--csv` adds HUD readings and scroll speed to the frame and Space data.
The HP and Rush bars share a location. Only the visible value is reported.
The Rush icon represents a completed set of four fragments. Empty numeric
fields mean unavailable. During play, `metres`, `gold` and `silver` come
from the top of the screen. On the result card, `total_score` comes
directly from the gold digits under TOTAL SCORE. It stays blank during
play and when the digits are unreadable. The chocolate pickup still needs
a labeled example.

`--detections` writes one row per observed object, linked by frame and
capture time. Bounds use the original normalized image, including title
bar and side margins, with exclusive right and bottom coordinates. Track
IDs and velocities use adjacent observations. Positive X goes right and
positive Y goes down. Scroll is the median horizontal velocity of matched
coins, items and anchors in pixels per second. Tracking resets after a
missing observation, a repeated timestamp or a gap over 100 ms. A single
selected frame has no velocity history. The GPU buffer holds 128 objects
per frame. The `overflow` column counts any additional candidates.

### Check Space

Use the same Windows privileges for NIKKE and the recorder. Prefer
standard permissions for both when the game supports that. On this PC,
NIKKE runs as administrator. Only the administrator copy of the probe
received the press and release during a side-by-side test. If NIKKE is
elevated, run the built `rush.exe` from an administrator PowerShell in the
repository root for Space checks and recordings. Build and replay from a
standard terminal. The program never requests elevation itself.

```powershell
.\target\release\rush.exe check-space
```

Click inside NIKKE, then press and release **Space** when safe. The check
prints the hold duration and exits without opening capture or saving a
file. It waits up to three minutes. If the recorder detects the privilege
mismatch above, it stops immediately and explains how to proceed.

### Record manual play

```powershell
.\target\release\rush.exe capture --seconds 12 --record recordings\run01.rush --wait-for-space
```

1. Wait for the **Armed** message, then click inside NIKKE.
2. Press **Space** to start recording. The first frame includes this press.
3. Play normally. Keep the game active for the duration of the clip.

For a two-second countdown after activating NIKKE, use `--wait-for-focus`
in place of `--wait-for-space`. Both triggers time out after five minutes.
Omit both to start after CUDA warm-up. For a standard-permission recording
without keyboard access, use `--video-only` with the countdown or immediate start.

For a longer run, add `--stop-on-blur` and set a time limit. After the
first Space press, keep NIKKE active throughout play. Leave the results
visible for a few seconds, then switch away for five consecutive seconds
to finish the file early. Brief focus changes reset that countdown. The
time limit also applies if the game stops delivering frames.

```powershell
.\target\release\rush.exe capture --seconds 180 --record recordings\full-run.rush --wait-for-space --stop-on-blur
```

Recordings include the game window and any visible account information.
The `recordings/` directory is ignored by Git. Choose a new output name
on each run. At 960 × 740 and 60 FPS, allow up to 172 MB/s of storage
before compression. A 12-second clip can use about 2.1 GB.

### Verify and inspect a recording

```powershell
.\target\release\rush.exe replay recordings\run01.rush --verify --csv recordings\run01.csv
.\target\release\rush.exe replay recordings\run01.rush --frame 60 --png recordings\frame60.png
.\target\release\rush.exe replay recordings\run01.rush --step
.\target\release\rush.exe replay recordings\run01.rush --realtime
```

Replay works with the game closed. By default it runs as fast as possible.
`--step` prints a detection and waits for Enter or `q`. `--realtime` uses the
recorded time intervals. Frame indices start at zero. `--verify` checks
the Phase 1 edge recorded in the file, including its supporting pixel count.
`--verify-scene` reruns the current CUDA pipeline on each selected frame
and fails on overflow or any disagreement between passes. This checks
reproducibility. To assess accuracy, compare the CSV against
the exported frames. Use `rush.exe snapshot recordings\native.png` for a
single original-resolution screenshot.

### Read the key timing

The recorder uses [Windows Raw Input](https://learn.microsoft.com/en-us/windows/win32/inputdev/using-raw-input)
while NIKKE is active. It discards other keys and suppresses repeat events.
The CSV column `space` shows the tracked state (`down` or `up`) at sampling.
A blank means there was no observation. Losing focus clears the hold
without inventing a release. A clip can also end during a hold.

`space_events_us` lists transitions since the previous saved sample,
including taps that fit between two frames. For example,
`down@1000|up@6500` represents a 5.5 ms hold. Times are in microseconds
on the same monotonic clock as `observed_us`. They measure when the
recorder received the events. Use the frames to measure when the game
reacted. Legacy `RUSH0001` clips have no event list. Their
`not_detected` samples cannot establish when Space was pressed or released.

## Implementation notes

- Tested with the x64 MSVC Rust toolchain, Visual Studio C++ tools, a
  GeForce RTX 4090, and CUDA Toolkit 13.2. Set `CUDA_PATH` and include
  the toolkit's `bin\x64` directory in `PATH` for NVRTC and the CUDA runtime.
- The build uses `cudarc` and NVRTC to embed PTX for `compute_89`. MSVC
  compiles the D3D11 bridge. The build does not invoke `nvcc` or
  `cudafe++.exe`. The capture adapter must support CUDA.
- Capture selects the largest visible top-level window owned by
  `nikke.exe`. Restore the window if minimized. Restart capture after
  resizing it. No whole-desktop capture is used.
- A reusable CUDA-registered D3D11 texture feeds the normalization kernel.
  It averages BGRA pixels into RGBA at a maximum width of 960 pixels,
  preserving aspect ratio. All coordinates include the captured borders
  and title bar. A 2764 × 2130 capture becomes 960 × 740.
- The original single-edge kernel stays in place for recording compatibility.
  Its `left`, `right`, `y` and `support` columns describe the longest
  supported span. Use the object CSV to see multiple platforms and gaps.
- The scene kernels use a centered 960 × 740 reference layout. They check
  the counter plates, identify the floor by both rims and the base, and
  require the chandelier chain and lamp dividers to match. Parallel
  connected components group colored regions. A ring template rejects
  bright scenery around coins. Small digit masks read the HUD. Calibrate
  again after layout or artwork changes.
- The CSV contains the Windows frame timestamp and the callback observation
  time in microseconds. Windows can deliver multiple updates per game tick.
  Capture skips repeated or older timestamps and targets 60 samples per
  second. Recorded frames retain their original timestamps.
- Live p99 measures callback entry through readback and tracking, including
  pixel readback when requested. Replay p99 measures the first CUDA pass,
  including upload, readback and sorting. Both exclude warm-up, drawing,
  encoding, Windows frame delivery, background writes and game reaction.
  A bounded writer queue drops recording packets if storage falls behind.
- New `RUSH0002` files store source and analysis dimensions, frame times,
  Space state and events, the legacy platform edge, and independent lossless
  LZ4 blocks. If a recording frame drops, its events carry forward to
  the next saved frame. Allow recording to finish so the writer can close
  the file.

## Development checks

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
```

All test code lives under [tests/](tests/). The default suite needs a
compatible GPU for synthetic image tests. It runs with NIKKE closed.

- [Unit tests](tests/unit/) exercise private module behavior. Each source
  module loads its test file with `#[cfg(test)]` and `#[path]`. Run them
  with `cargo test --release --locked --lib`.
- [Integration tests](tests/integration/) exercise the public detector,
  recordings and the compiled CLI. Cargo builds one target from
  [main.rs](tests/integration/main.rs). Run it with
  `cargo test --release --locked --test integration`.

See the [project structure](PLAN.md#5-project-structure) for the Rust,
native and CUDA source locations.

### Local recordings

Run `cargo test --release --locked -- --include-ignored` when all four
recordings are available. The tests cover the jump spark over a platform,
a two-sided gap, grapple and pickup positions, false anchors among coins,
obscured terrain in the Rush wipe, HUD counters in the short clips and the
result cards from the two longer runs. The physics regression also refits
the model on both runs and checks the built-in coefficients and timing
allowances. All recordings stay local under `recordings/`.

| Clip | Frames | Player | Contact point | Frames with a gap | Frames with a laser |
| --- | ---: | ---: | ---: | ---: | ---: |
| `manual-run.rush` | 720 | 652 | 648 | 291 | 136 |
| `space-validation.rush` | 240 | 240 | 240 | 0 | 177 |
| `real-01.rush` | 5,912 | 5,116 | 5,075 | 1,902 | 1,106 |
| `real-02.rush` | 8,439 | 7,427 | 7,389 | 3,442 | 1,147 |

These counts include transitions and result screens. They measure
coverage. Precision and recall require separate labels. During the Rush
transition in `manual-run.rush`, terrain is unknown on frames 572–622.
The player detector also loses the character during parts of the wipe.
A missed observation produces no detection or motion estimate for that object.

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

The four-second `recordings/space-validation.rush` started on the first
Space press. It contains seven presses, six releases and 240 frames.
Space remained down at the end. Check the saved event sequence and
compare the recorded GPU results with a fresh replay.

```powershell
cargo test --release --locked manual_space_events -- --ignored
.\target\release\rush.exe replay recordings\space-validation.rush --verify
```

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
to plan jumps. For the score goal and later phases, see [PLAN.md](PLAN.md).
