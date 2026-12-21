# Automatic play

[Build on Windows](../README.md#build-on-windows) and run these commands
from the repository root. The player uses a 960 × 740 analysis image at
60 FPS. Start with the offline checks. **F12 stops live control.**

| Task | Start here |
| --- | --- |
| Inspect proposed actions without input | [Replay a recording](#review-decisions-offline) or [preview live](#preview-live) |
| Compare Phase 5 and Phase 5.5 | [Replay and diagnostics](#phase-55-replay-and-diagnostics) |
| Fit a model and check learning across attempts | [Phase 5.6 workflow](phase-5.6/workflow.md) |
| Arm with F8 or let the player handle startup | [Manual arming](#enable-live-controls) · [Event menu](#start-from-the-event-menu) · [Training only](#automatic-training-restart) |
| Run multiple attempts | [Batch limits and score cutoff](#batch-limits-and-score-cutoff) |
| Understand a jump, transfer or release | [Controller decisions](play/controller.md) |
| Read frames, object tracks, diagnostics or clips | [Play data](play/data.md) |
| Check scores or compare historical runs | [Results](play/results.md) |

## Review decisions offline

Use a complete automatic attempt and its original focus log. The
[regression suite](FIXTURES.md) checks 44 fixed attempts and nineteen
supplementary live-33 through live-38 attempts plus two live-39 cases and one live-40 case. Check live-36 with
[saved batch replay](phase-5.6/workflow.md#reproduce-a-saved-batch).
The following commands run with NIKKE closed and send no input.
Choose fresh output paths for each replay.

```powershell
$run = 'recordings\live-32\run-02'
.\target\release\rush.exe replay "$run\frames.rush" --focus-log "$run\frames.csv" --decisions recordings\check-32-02.csv --verify-scene
cargo test --release --locked --lib control::live_runs:: -- --ignored --test-threads=10 --nocapture
```

Add `--preview` or `--annotated recordings\review.mp4` for a visual
comparison. The left panel shows the proposed movement state, action and
reason. Use the original log for actual live input. The arrow marks the
projected landing on the current frame. Mint means the timing interval
fits on visible floor and clears detected hazards. Gold means the
landing is uncertain. A number beyond the playfield has no arrow.

## Phase 5.7 motion and replay

Use `--phase57 online` with the current built-in schema 15 profile.
The existing `--phase56` spelling remains an alias for the same modes.
The selected model schema controls the behavior. Supply an older
`--model` to reproduce its original controller. See the
[motion design](phase-5.7/README.md) and [replay instructions](phase-5.7/validation.md).

## Phase 5.6 calibration and replay

Use the [Phase 5.6 workflow](phase-5.6/workflow.md) to import automatic
recordings, compare policies and reproduce a saved batch. The optional
`--phase56` modes share the current input and restart safeguards.
`shadow` keeps the Phase 5.5 decision in control. The default stays
Phase 5 unless a different policy is selected.

For a saved session, reproduce the entire batch to check what carried
over between attempts. For a single decision investigation, pin the
attempt's starting model and use its original focus and clocks.

```powershell
.\target\release\rush.exe replay-batch --journal recordings\live-35
$run = 'recordings\live-35\run-02'
.\target\release\rush.exe replay "$run\frames.rush" --phase56 batch --model "$run\snapshot.json" --focus-log "$run\frames.csv" --decisions recordings\review-35-02.csv --learning-log recordings\learning-35-02.csv
```

See the [live-35 release](play/results.md#live-35-healing-release) and
[learning fields](play/data.md#phase-56-learning-logs) when reviewing frame 10986.

## Phase 5.5 replay and diagnostics

Use `--phase55` with `play` or with `replay --decisions` to enable the
[tracking and timing policy](phase-5.5/README.md). All controller modes
share the same CUDA hook search and health gauge reader.

For automated play archives, pass the original `frames.csv` so replay
can validate the frame index and both clocks and use the recorded focus
flag. The policy never reads recorded key states or previous decisions.
Use fresh output paths.

```powershell
.\target\release\rush.exe replay recordings\live-27\run-02\frames.rush --focus-log recordings\live-27\run-02\frames.csv --phase55 --decisions recordings\candidate.csv --diagnostics recordings\candidate-timing.csv
```

With `--diagnostics` alone alongside `--decisions`, the Phase 5 policy
continues to act and the estimator runs in shadow. Adding `--phase55`
compares the independent candidate and Phase 5 actions on the same
measurements. After their first differing press or release the recording
cannot establish how the alternative would have played out.

For faster offline iteration on a retained run, pass the matching
[scene cache](FIXTURES.md#scene-cache) explicitly. The CLI still reads
each sample's metadata and both clocks from the archive and reruns the
controller. The focus log is required. For example, after the live-32
regression has populated the cache, run

```powershell
$run = 'recordings\live-32\run-02'
.\target\release\rush.exe replay "$run\frames.rush" --focus-log "$run\frames.csv" --phase55 --scene-cache recordings\.cache\live-scenes\live-32-run-02.zst --decisions recordings\fast-32-02.csv --diagnostics recordings\fast-32-02-timing.csv
```

Missing or stale cache files fall back to normal CUDA detection.
Omit `--scene-cache` to force pixel decoding. Preview, image and video
exports, verification, stepping, real-time playback and raw detection
exports always use the normal path.

For column definitions, see [decision fields](play/data.md#decision-fields)
and [Phase 5.5 diagnostics](play/data.md#phase-55-diagnostics).

## Preview live

Open a run in NIKKE. This command previews decisions for 30 seconds.
It sends no input, even if you press F8.

```powershell
.\target\release\rush.exe play --seconds 30 --preview
```

## Enable live controls

Live automation carries [account risk](PLAN.md#2-planned-architecture).
Use matching Windows privileges for the game and controller. The program
never elevates itself. Keep the emergency stop available.

```powershell
.\target\release\rush.exe play --seconds 180 --preview --send-input
```

1. Focus NIKKE and let Ade run on a visible platform. Leave Space up.
2. Press **F8** once on an idle running frame. Check for **INPUT ENABLED**.
   Arming during a jump or while a key is held is ignored.
3. Press **F12** to stop. The time limit includes preview and arming time.

Space controls both jump and grapple. Use `--key J` with `--send-input`
for a remapped shared binding. A single letter A–Z or Space is supported.
The controller resolves the binding to a Windows scan code at startup
and uses it for both press and release. Manual recording still observes
Space. Use `--no-frames` and omit `--preview`, `--damage-clips`, `--healing-clips` and
`--ending-clip` to skip pixel readback for the original policies.
With [schema 22 Rush face recovery](phase-6.0/README.md#supplemental-face-measurement)
enabled, the controller also reads normalized pixels for pose checks.
`--no-frames` still suppresses the full archive.

Missing terrain releases the key. Focus loss, an unknown screen, a result
card, a stale capture, a failed takeoff or an emergency stop ends armed play. A watchdog
checks for missing frames even when the capture callback stops. The
freshness limit is 100 ms. A forced process kill can prevent cleanup.

## Start from the event menu

By default `--start` requests one attempt with the current stats and tools.
The first attempt recognizes the current screen automatically.
**The score may count toward rankings.** For training only, use
[`--restart` on the training result screen](#automatic-training-restart).

| Initial screen | Action |
| --- | --- |
| Event title | Click START, wait for the status panel and click its START button. |
| Status settings (状态设置) | Click START without changing stats or tools. |
| Training result (训练结果) | Verify the score and click Restart. |
| Pause (暂停) | Click the white X to resume the existing run. Leave Quick Finish and Restart untouched. |

Unknown screens and unverified result cards stop startup. Once the title
button is clicked, only the status panel can advance startup. After the
last click the controller waits for grounded, idle play before arming.
It never dismisses a pause that occurs during armed play.

```powershell
.\target\release\rush.exe play --send-input --start --seconds 240
```

Each button requires five consecutive matches, foreground ownership
and an unobstructed click target. At 2669 × 2059 the settings heading
sits one row lower in the analysis image. All its samples must agree
on the same offset. The stat controls, START lettering and button
colors must still match. The player leaves the stats unchanged.
The wait for grounded play lasts up to 12 seconds. A new run requires
high HP and zero fragments. Resume accepts the current HP and fragments.
F12 or loss of focus stops the session.
`--start` cannot be combined with `--restart`.

Only the first attempt can use START. Later attempts require a verified
training result. A ranked result or a return to the title ends the batch.

For either automatic start, the player allows Windows to finish the UAC
transition and requests focus once. If Windows declines, the player waits
up to 20 seconds for NIKKE to receive focus before the first click. F12
cancels this wait. Losing focus after startup stops the session.

## Automatic training restart

Leave the Chinese training results screen open with the orange
**重新开始** button visible. Run from a terminal with the same Windows
privileges as NIKKE. The following command plays one training run.

```powershell
.\target\release\rush.exe play --send-input --restart --seconds 240
```

The controller requests focus once. It requires the same decoded score,
training title and button layout for five frames. It moves the pointer to
the button and checks that NIKKE owns that point before sending one click.
It waits up to 12 seconds for a grounded player with high HP and no
fragments. No F8 or manual Space press is needed.

## Batch limits and score cutoff

Both automatic modes accept `--runs` for one to ten attempts in one
process. A single elevated launch covers the batch. The time limit
applies separately to each attempt.

| Desired behavior | Options to append to `--start` or `--restart` |
| --- | --- |
| Single attempt | No additional options |
| Up to five attempts, stop at the default 200,000 points | `--runs 5` |
| Up to five attempts, stop at 500,000 points | `--runs 5 --stop-score 500000` |
| Up to five attempts regardless of score | `--runs 5 --stop-score 10000000` |
| Up to ten attempts, repeat only after HP depletion, no score cutoff | `--runs 10 --repeat-after-depletion` |

The [score reader](../kernels/hud.cuh) accepts at most seven digits.
The value 10,000,000 places the threshold above every readable score.
F12, loss of focus and all other safety stops still apply.

`--repeat-after-depletion` disables the default score cutoff and conflicts
with `--stop-score`. It requires a verified stationary training result
with Space up. The [ending check](../src/session/play/ending.rs) also
requires a 1% to 0% transition, at least two seconds at zero with
additional travel, and a recent full pose. Falls can show an empty
gauge immediately before the result. An abrupt drop, a gap in the
measurements or an uncertain ending stops the batch. The player records
the evidence for each attempt in `ending.json` when saving annotations.

When scrolling stops, the player releases Space and waits up to six seconds
for a verified result. The training card must stay stable for two seconds.
The reader accepts either white space below the score or the gold and
black NEW RECORD lettering between the white margins. Score digits,
the training title and both buttons must still pass their own checks.
If the score is below the target and attempts remain, the next attempt
checks the same score and Restart button for five more frames before
clicking. A stationary screen without a verified training result ends
the batch.

## Reading the live log

The terminal prints decisions even in preview mode. During armed play,
`Takeoff` lines show the face and feet positions for the first 200 ms
after each jump command. Decreasing Y means the character is rising.
If play stops with `no-takeoff`, Windows accepted the press but the
controller saw no airborne pose within that interval.

`Rope` lines show the face, anchor, flying hook, scroll speed and gauges
until the attachment is confirmed or the key is released. During a swing
the controller can also use the visible hook and the crosses that move
with Ade during chocolate healing.

See [the recovery rules](play/controller.md#chandelier-recovery) for the
conditions that keep an existing hold active through a hidden pose.
