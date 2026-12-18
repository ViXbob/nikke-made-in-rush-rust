# MADE IN RUSH • Phase 1

Capture the Windows NIKKE window, locate the longest visible platform edge
on the GPU, and replay the same pixels through the same CUDA kernels.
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
recorded time intervals. Frame indices start at zero. `--verify` checks exact
agreement with saved detections, including the supporting pixel count.
Agreement tests reproducibility. To assess accuracy, compare the CSV against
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
- The detector looks for red carpet above a gold rim and a dark base below
  it. Coins frequently hide the top edge, so the kernel estimates its row
  from the lower rim. It searches the calibrated floor band at 77–81% of
  the captured height. Recalibrate if the game layout changes.
  `left` is inclusive, `right` exclusive, and `y` the upper rim row.
  `support` counts matching columns. It returns one span. It cannot yet
  classify all terrain, distinguish menus reliably, or plan jumps.
- The CSV contains the Windows frame timestamp and the callback observation
  time in microseconds. Windows can deliver multiple updates per game tick.
  Capture skips repeated or older timestamps and targets 60 samples per
  second. Recorded frames retain their original timestamps.
- The reported p99 measures callback entry through GPU result readback,
  including pixel readback when recording. It excludes warm-up, the time
  Windows took to deliver the frame, background writes, and game reaction.
  A bounded writer queue drops recording packets if storage falls behind.
- New `RUSH0002` files store source and analysis dimensions, frame times,
  Space state and events, the live detection, and independent lossless
  LZ4 blocks. If a recording frame drops, its events carry forward to
  the next saved frame. Allow recording to finish so the writer can close
  the file.

## Development checks

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
```

Tests include a CUDA run on synthetic bright and dim platform samples.
They require a compatible GPU.

### Local calibration clips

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
