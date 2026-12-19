# Replay and export

[Build the CLI](../README.md#build-on-windows) and run these commands
from the repository root. The examples use live-32 run 02 from the
[44 fixed live runs](FIXTURES.md). Replay requires CUDA and works
with NIKKE closed. Choose a fresh path for every output.

For [decision replay](PLAY.md#review-decisions-offline), pass the
matching `frames.csv` with `--focus-log`. Automatic archives carry no
manual Space events. The log provides the original focus flag and
both clocks. Replay sends no input.

For [Phase 5.6 batch replay](PLAY.md#phase-56-calibration-and-replay),
use `replay-batch --journal recordings\live-35` to reproduce the sequence
of attempts. Pin the matching `snapshot.json` when inspecting one run
whose initial estimates came from an earlier attempt.

## Inspect a recording

```powershell
$file = 'recordings\live-32\run-02\frames.rush'
.\target\release\rush.exe replay $file --verify --csv recordings\frames-32-02.csv
.\target\release\rush.exe replay $file --frame 60 --png recordings\frame60.png
.\target\release\rush.exe replay $file --step
.\target\release\rush.exe replay $file --realtime
```

Frame numbers start at zero. `--png` saves the selected frame without
annotations. Replay runs as fast as possible by default. `--step` prints
the detections for each frame and waits for Enter or `q`. Use `--realtime`
to preserve the recorded intervals.

Replay reads `RUSH0001` and `RUSH0002` LZ4 files and `RUSH0003`
delta + Zstandard files automatically. Selecting a frame in a new recording
skips older groups and decodes at most 59 preceding images. Repeated
images still have their own frame index, timestamps and input data.

## Offline batching

Ordinary full-speed replay submits up to 16 frames together. Set
`--batch-size` to 1 for serial detection or to 2–32 to vary the batch.
Frame selection, interactive stepping, real-time playback and preview
always process one image at a time and reject an explicit batch size.
Live capture and play never batch frames.

For [cached decision replay](PLAY.md#phase-55-replay-and-diagnostics),
use `--scene-cache` without `--batch-size`. A cache hit skips pixel
decoding and CUDA. A cache miss uses the default batch size.

```powershell
$file = 'recordings\live-32\run-02\frames.rush'
.\target\release\rush.exe replay $file --batch-size 1
.\target\release\rush.exe replay $file --batch-size 16 --verify-scene
```

Detection can run ahead of the controller. Each result is paired
with its original frame, timestamps and pixels. Tracking, decisions
and exports still advance one observation at a time. The final batch
can be short. Batched throughput includes decode and output time.
Use serial replay for per-frame CUDA latency.

## Verify detections

- `--verify` compares the platform edge and supporting pixel count with
  the result saved during capture. Older detector versions can give
  different edges. Use the [regression command](FIXTURES.md#run-the-checks)
  for the reviewed expectations across all sessions.
- `--verify-scene` runs the current CUDA detector twice on each selected
  frame and fails on any disagreement or object buffer overflow. The
  second pass uses single-image dispatch even when the first pass uses
  a batch. To judge accuracy, compare detections against labeled frames.

## Preview and export

The preview plays at the recorded cadence. Preview and export use the
same drawing code. Use `--annotated` alone for a video or pair it with
`--frame` for a PNG. Windows Media Foundation encodes H.264 video at
1152 × 768 with the original frame times.

```powershell
$file = 'recordings\live-32\run-02\frames.rush'
.\target\release\rush.exe replay $file --preview
.\target\release\rush.exe replay $file --annotated recordings\review01.mp4
.\target\release\rush.exe replay $file --frame 60 --annotated recordings\review60.png
.\target\release\rush.exe replay $file --verify-scene --csv recordings\frames01.csv --detections recordings\objects01.csv
```

## Read the overlay

The center shows the playable area. The side panels summarize movement,
the HUD and visible objects. The numbers on tags are match scores from
0 to 100. They indicate supporting evidence, without a calibrated
probability of correctness.

| Mark | Measurement |
| --- | --- |
| Mint face box and cross | Ade's head and estimated lower contact point. The latter can move relative to her feet during a spin. |
| Mint horizontal line | Top of each supported platform span. |
| Dashed red line | A gap with visible background beneath the floor level. An unmarked interval is unknown. |
| Red brackets | A green laser barrier or a red table or rabbit on a pedestal. The boxes approximate each hazard. |
| Blue cross and gold brackets | Chandelier center and visible grapple hook. These can differ during a swing. |
| Gold and silver corners | Individual coins whose color and rim passed the checks. |
| Violet brackets | Map fragment, shield pickup, magnet or chocolate. The shield bubble around Ade is tracked separately. |
| Mint HEALING brackets | The group of green crosses during chocolate healing. At least two crosses must match. This observation is separate from the face and feet. |

## Read the CSV files

Join `--csv` (one row per frame) to `--detections` (one row per object)
using `frame` and `capture_us`. `capture_us` is the Windows frame timestamp.
`observed_us` is the callback time on the recorder's clock. Both values
are in microseconds. Use [Space timing](#read-the-key-timing) with
`observed_us` to measure the delay between a key press and visible motion.

### Frame data

`left`, `right`, `y` and `support` describe the longest supported platform
span. `match` compares this edge to the saved result. The object CSV shows
multiple platforms and gaps.

The HP and Rush bars share a location. HP turns from blue to orange
around 50%. The detector reads both colors from the left edge of the
gauge and reports only the visible value.
The Rush icon represents a completed set of four fragments. Empty numeric
fields mean unavailable. During play, `metres`, `gold` and `silver` come
from the top of the screen. On the result card, `total_score` comes
directly from the gold digits under TOTAL SCORE. It stays blank during
play and when the digits are unreadable.

### Object data

Bounds include the title bar and side margins of the normalized image.
Right and bottom coordinates are exclusive. Positive X goes right and
positive Y goes down. Each row represents a measured CUDA box.

The tracker matches adjacent observations first. A moving pickup, lamp,
obstacle, laser, bubble or part of Ade's pose can recover its ID after
up to two missed frames within 60 ms of the last measurement. The new
position must agree with the previous velocity or measured scroll.
Velocity uses the whole interval between measurements. No rows are
inserted during the gap. Hook and platform tracks require continuous
observations. Repeated timestamps, gaps over 100 ms, inactive scenes
and detection overflow reset tracking. A single selected frame has no
velocity history.

In the frame CSV, `scroll_px_s` is the median horizontal velocity of
matched coins, items, obstacles and anchors. Leftward movement gives a negative
velocity. [Landing prediction](PHYSICS.md#predict-a-landing) takes a
positive speed. The GPU buffer holds 128 objects per frame. The
`overflow` column counts additional candidates.

## Read the key timing

In the retained runs, use `armed`, `key_down` and `last_key_us` in the
original [live log](play/data.md#per-frame-annotations). An empty
`space` field in the replay export means that the archive has no
manual input sample. It says nothing about live focus or dispatch.

### New manual captures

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
