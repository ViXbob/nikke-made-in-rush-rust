# MADE IN RUSH project plan

The goal is to reach **700,000 points (70w) in one run** of MADE IN RUSH, the
minigame in NIKKE's COINS IN RUSH event. Confirm the score on the results
screen and save the run for review.

**Phase 5** uses one CUDA vision pipeline for live capture and replay on
the RTX 4090. The [predictive controller](play/controller.md#predictive-planning) uses a
[calibrated motion model](PHYSICS.md#results). Live input is
opt-in. The [verified training record](play/results.md#training-record)
exceeds the Phase 5 target of 400,000–500,000.

See the [README](../README.md) for commands and the
[development guide](DEVELOPMENT.md) for the source layout and regression
tests. The [calibration checklist](#8-calibration-checklist) tracks open
questions.

## 1. Gameplay and scoring

Ade runs automatically. Tap **Space** to jump. In the recorded runs, a
second press and hold while airborne fired the rope. The effect of changing
release time still needs controlled trials. HP drains even during a clean
run, so a high score depends on both survival and pickup selection.

| Mechanic | Player strategy |
| --- | --- |
| Scrolling terrain | Estimate speed from successive frames and predict when hazards will reach Ade. |
| Obstacles and gaps | Choose a takeoff time that leaves room to land and prepare for the next jump. |
| Chandeliers | Predict attachment and release windows, including transfers between anchors. |
| Chocolate | Favor recovery at low HP and account for healing wasted near maximum HP. |
| Shield | Track whether a hit can be absorbed before choosing a risky route. |
| Magnet and coins | Estimate which items can be collected without leaving a safe trajectory. |
| Map fragments | Track progress toward four fragments and entry into Rush Mode. |
| Rush Mode | Optimize pickup value and prepare for the return to normal movement. |
| Upgrades and spy tools | Calibrate recovery, damage, pickup range, rope effects, and Rush duration with all upgrades active. |

Use the [GameWith mechanics guide](https://gamewith.jp/nikke/article/show/517326)
and a [664,720-point run](https://www.youtube.com/watch?v=YWbfN4np7yY) as
references. Calibrate timings, item effects, and scoring on the target client.

## 2. Planned architecture

Use screen capture and ordinary input events. Keep game memory, network
traffic, and anti-cheat systems outside the design. NIKKE publishes
[account suspensions for unauthorized software](https://nikke-en.com/bannedlist20260904/).
Live automation carries account risk. Capture, replay, and decision previews
should work with input disabled.

```text
Windows game window                  Recorded frames and timestamps
        |                                         |
        v                                         |
   D3D11 capture                         Upload replay frame
        |                                         |
        +--------------> GPU texture <------------+
                              |
                              v
                      CUDA vision
                              |
                              v
                  Timestamped detections
                              |
                              v
                  Rust state estimator
                              |
                              v
                  Trajectory prediction
                              |
                              v
                   Decision planner --------> Debug overlay and logs
                              |
                              v
                 Preview or input controller
```

During live capture, process the newest available frame and discard stale
ones. In replay, process every requested frame in timestamp order. Pass the
original timestamp to the planner so it can account for elapsed time.
Show detected terrain, items, anchor points, predicted landings, and the
selected action in the debug view.

## 3. Technology stack and NVIDIA acceleration

The initial target is Windows with a GeForce RTX 4090, 24 GB of VRAM,
compute capability 8.9, driver 621.24, and CUDA Toolkit 13.2. The available
Rust toolchain is 1.99.0. The observed Windows client area was 2760 × 2070
at 192 DPI (200% scaling). Detect the actual frame size on each launch.
The game is configured for 60 FPS. Use frame timestamps to measure actual
delivery intervals.

| Component | Proposed implementation |
| --- | --- |
| Orchestration, state, physics, and planning | Rust with `glam` proposed for geometry |
| Window capture | `windows-capture` and Direct3D 11 |
| GPU vision | `cudarc` with `cuda-13020` and NVRTC at build time for `compute_89`, embedded PTX, and a D3D11 interop wrapper built with MSVC |
| Scheduling | Windows capture callbacks, timestamp-based 60 FPS pacing, and a bounded Rust channel for recording |
| Input | Record manual Space transitions through Windows Raw Input. Use scan codes for jump and grapple, F8 to arm and F12 to stop. A separate [training mode](PLAY.md#automatic-training-restart) can click the verified restart button and arm the new run. |
| Debugging and configuration | Current CLI and native preview, with `egui`, `tracing`, `serde` and TOML proposed for later phases |
| Recording | Lossless RGBA deltas compressed with Zstandard on a CPU worker, frame timestamps and timestamped Space events |

### GPU data flow

1. Access the captured D3D11 texture through [`Frame::as_raw_texture()`](https://docs.rs/windows-capture/latest/windows_capture/frame/struct.Frame.html).
2. Verify that the D3D11 device and CUDA use the same adapter. Reuse
   compatible textures registered with CUDA. If the capture texture cannot
   be reused directly, copy it into a registered texture on the GPU.
   [NVIDIA's D3D11 interop documentation](https://docs.nvidia.com/cuda/archive/13.2.0/cuda-runtime-api/group__CUDART__D3D11.html)
   warns that registration on every frame can be expensive.
3. Map the texture, copy BGRA pixels to a device buffer, and unmap before
   D3D11 reuses the texture. Normalize to RGBA on the GPU. Feed these
   same pixels into the terrain detector during capture and replay.
4. Return platform data, HUD readings and up to 128 object bounds and
   match scores to Rust. Use capture timestamps to associate detections and
   measure movement. Only read back pixels for recording, preview,
   snapshots and verification.

At startup, verify that a test frame reaches CUDA and produces a valid
result. If CUDA or D3D11 interop fails, report the failing operation,
release any held input, and suspend control.

Build references include the [`cudarc` feature list](https://docs.rs/crate/cudarc/latest/features)
and the [NVRTC API](https://docs.rs/cudarc/latest/cudarc/nvrtc/).

## 4. Development phases

### Phase 1 — D3D11 capture, CUDA, and replay

- Identify the game window and playfield. Normalize coordinates for the
  target resolution and display scaling.
- Connect D3D11 capture to CUDA immediately. Run a kernel that locates a
  platform edge and return its coordinates to Rust. Check the result on
  a captured frame before adding more detectors.
- Target 60 FPS. Record frame timestamps, window size, and manual Space
  presses and releases during calibration while the game has focus.
- Gather examples of gaps, hazards, chained grapples, pickups, Rush Mode,
  and failures. Keep some complete runs separate for validation.
- Upload recorded frames in the same texture format used by live capture
  and run the same CUDA kernels. Support frame stepping and playback at
  the original speed with input disabled.

**Deliverable** — A platform edge detected on the GPU in both live capture
and offline replay.

### Phase 2 — CUDA detection

- Use CUDA color masks, connected components, and template matching to
  locate Ade's feet, platform edges, gaps, damage zones, and chandelier
  anchors first. Track movement across frames in Rust.
- Add coins, special items, and HUD readings for HP, score, fragment count,
  and active effects once the landing and grapple detections are reliable.
- Render detections and confidence over replay frames. Save missed hazards
  and false detections as regression cases.

**Deliverable** — An annotated replay and a live detection preview.

**Calibration status** — The same scene kernels now run on capture and
replay. Both short annotated videos decoded successfully. Repeating CUDA
detection on their 960 frames produced identical results with no
buffer overflow. The four-second clip also played in the preview window.
The live preview still needs a run against NIKKE. Regression cases cover
gaps, green laser barriers, tables, rabbits, chandeliers, hook positions,
coins, pickups, blue and orange HP, fragments and Rush Mode. The lower
contact point is an estimate.
Require valid player and terrain observations before relying on them for
planning. Both can disappear during the Rush transition.

Two longer runs added 14,351 frames and 234 complete Space presses.
Repeated CUDA passes matched on every frame with no buffer overflow.
Both annotated videos decoded with the original frame counts.
The result reader was calibrated on the first run (232,445) and read the
second run correctly (370,275) without further tuning. It uses the total
on the result card. Distance and gold occasionally decrease during play.
Check the affected glyphs before using these counters in the planner.

### Phase 3 — Physics and latency calibration

Measure the timing of Space presses and releases in manual jumps and
grapples, including whether the rope requires a second press after takeoff.
Measure scrolling speed, jump velocity, gravity, jump duration, grapple
range, release behavior, collision boundaries, and the delay between input
and visible movement. Use elapsed time for predictions so dropped frames do
not change the simulated physics.

Start with a simple jump in world coordinates, using downward-positive
vertical positions and the measured forward speed.

```text
x(t) = x0 + vx * t
y(t) = y0 + vy * t + 0.5 * g * t²
```

Fit the parameters to manual runs. Use measured trajectory tables for
grapples or other motion that the equations cannot predict accurately.
Compare predicted landing times and positions with held-out examples.

**Deliverable** — A predictor with measured landing errors and a timing
margin for safe decisions.

**Measured results** — The two-run validation covered 28 jumps and 61
grapples with visible landings. The p95 absolute time errors were 15.8 ms
and 30.5 ms respectively. Start with 50 ms and 66.7 ms timing allowances
and keep checking for a visible landing surface. See [PHYSICS.md](PHYSICS.md)
for position errors, exclusions and collision evidence. A confirmed
attachment is required before using the grapple model.

### Phase 4 — Basic automatic play

Track running, jumping, grappling, releasing, falling, and game-over states.
Track Rush Mode and temporary effects separately. Handle simple jumps first,
then single grapples and consecutive chandeliers.

Preview the chosen actions before enabling input. On focus loss, stale
capture, an unrecognized screen, or an emergency stop, release any held
input and suspend control.

**Milestone reached** — 307,555 points in one automatic training run
against a target of 200,000–300,000. The [live results](play/results.md#training-runs-with-automatic-restart)
describe the last transfer and the limits of this single observation.

**Validation** uses [all 44 full automatic runs](FIXTURES.md).
Compare Phase 5 and Phase 5.5 on each frame. Only frame observations
and recorded focus enter the policy. Confirm new scores on the results
screen in a separate requested live test.

### Phase 5 — Predictive planning

The [planner](play/controller.md#predictive-planning) searches up to two seconds
ahead with a beam of eight routes. It evaluates waiting, jumping now or
after a short delay, grappling, releasing at different times, and
transferring to another chandelier. Only visible terrain contributes
landing evidence.

1. Estimate the state at the time the next input will take effect.
2. Simulate candidate sequences and reject fatal outcomes whenever a
   survivable route exists.
3. Rank the remaining candidates by expected utility.
4. Execute only the next action and replan when a fresh frame arrives.

```text
utility = w_score * expected_score_gain
        + w_hp    * remaining_hp
        + w_item  * pickup_value
        + w_rush  * rush_progress
        - w_hit   * expected_damage
        - w_fall  * fall_risk
```

Tune weights from recorded outcomes. Avoid counting a pickup's immediate
points twice when estimating its future value.

**Target milestone** — 400,000–500,000 points.

The [first Phase 5 training attempt](play/results.md#phase-5-training-result)
scored 241,810. Two of the five [Rush Mode training runs](play/results.md#rush-mode-training-results)
exceeded 400,000. The best fell 12,790 points short of 500,000.

### Phase 5.5 — Probabilistic tracking and planning

The [Phase 5.5 design](phase-5.5/README.md) describes how to track Ade
and nearby objects through brief detection gaps and estimate the risk
of missing a transfer while waiting for another frame. The designs for
[intercepting a chandelier](phase-5.5/transfers.md) and
[recovering a swing during healing](phase-5.5/healing.md) build on the
[Phase 5.5 results](play/results.md#phase-55-training-results).

### Phase 5.6 — Data-driven calibration and learning across attempts

The [Phase 5.6 workflow](phase-5.6/workflow.md) fits a versioned model
offline. The controller adapts estimates within each attempt and can
pass validated timing, scroll error and marker alignment updates between
attempts in one authorized batch. Every attempt starts with a fresh
controller and input gate. The [shot comparison](play/controller.md#phase-56-shot-decisions)
can advance or defer a transfer over a gap or exposed laser.

Keep the [44 fixed runs](FIXTURES.md) and nineteen supplementary CLI checks through live-38.
Check both live-39 attempts and the live-40 attempt separately.
Evaluate newer complete sessions separately. The [live-35 checkpoint](play/results.md#phase-56-training-results)
demonstrated a motion update and exact replay across three attempts.
The [healing regression](play/results.md#live-35-healing-release) now
holds until the original deadline on replay. See the
[schema 3 results](phase-5.6/design-and-status.md) for the first-action
comparisons, hazard review and evidence on using calibrated rewards.

### Phase 5.7 — Motion and ground contact

Use [one motion estimate](phase-5.7/README.md) for the planner and
flight controller. Keep appearance, physical contact and input ownership
separate. Test the live-45 ground detection failure alongside real jumps
during healing. Compare full attempts against schema 14 with the
[81-run validation procedure](phase-5.7/validation.md). A new jump
on old footage needs live evidence before claiming a successful landing.

### Phase 6 — High-score optimization

The first [optional hook collection policy](phase-6.md) estimates the
additional value of coins and props swept by the rope after a swing.
The [verified training record](play/results.md#training-record) is
753,240 points. Keep projected rewards separate from observed scores.

- Tune recovery decisions against HP drain, remaining HP, and upgrades.
- Optimize fragment collection, Rush Mode routes, magnet use, and items
  collected by the rope.
- Evaluate damage trades against the next safe landing and likely recovery.
- Use recurring terrain patterns only if recordings confirm they repeat.
- Review low-scoring runs by cause, including falls, missed grapples, late
  inputs, HP depletion, and missed high-value items.

**Target milestone** — 600,000 points, then a verified run of 700,000 or more.

## 5. Performance budget

At 60 FPS, frames arrive about every 16.67 ms. The proposed budget
allocates 4 ms to processing. Capture delay and graphics synchronization
must be measured separately and included in end-to-end results.

| Stage | Proposed budget |
| --- | ---: |
| GPU image processing | 1.5 ms |
| Detection result transfer | 0.5 ms |
| State estimation | 0.5 ms |
| Physics and planning | 1.0 ms |
| Input dispatch | 0.5 ms |
| **Total processing** | **4.0 ms** |

Record median, p95, and p99 time from the frame's capture timestamp to
input dispatch. Also measure input-to-visible-response delay, frame age,
and dropped frames. Check results with recording and the overlay enabled
and disabled. A high average frame rate can hide occasional late jumps.

## 6. Validation

Check CUDA detections against manually labeled frames from held-out runs.
Measure platform-edge and anchor position errors, missed hazards, and false
positives. Replay failures after each kernel change. Measure frame age and
p99 latency under live capture so the timing includes D3D11 synchronization.

Compare predicted landings with observed movement. A recording cannot show
the outcome of a different action, so validate alternate routes with the
calibrated model and confirm actual scores on the results screen.

Evaluate at least 20 runs per candidate version where practical. Record
client settings, upgrades, active tools, score, and cause of failure.

| Metric | Target |
| --- | ---: |
| Best confirmed single-run score | ≥ 700,000 |
| Median score | ≥ 500,000 |
| Correctly detected labeled terrain events | ≥ 99.5% |
| Successful attachments per attempted grapple | ≥ 99% |
| Processing throughput with a 60 FPS source | ≥ 60 FPS |
| Accidental falls | As close to zero as possible |

Report sample counts, false positives, and missed hazards alongside the
percentages. These targets depend on the calibrated physics, available
upgrades, and item distribution.

## 7. Tentative four-day schedule

If targeting the Chinese event, the [official event notice](https://www.taptap.cn/moment/876402504575747771)
lists the end of MADE IN RUSH as December 23, 2026 at 03:59 China time.

| Day | Priority |
| --- | --- |
| 1 | Verify D3D11 to CUDA capture, detect platform edges, and replay labeled frames |
| 2 | Detect hazards and anchors, automate basic jumps, and measure live latency |
| 3 | Chained grapples and predictive planning |
| 4 | Score tuning, regression tests, and measured runs |

Defer TensorRT inference, reinforcement learning, and a full GUI until
after the event. Prioritize accurate landings and reliable timing.

## 8. Calibration checklist

The completed items record historical experiments. The
[fixture catalog](FIXTURES.md) lists the current regression inputs.

- [x] Locate the Windows `nikke` window and confirm keyboard controls.
      Both jump and grapple use Space.
- [x] Record the initial client size (2760 × 2070), display scaling (200%),
      and configured frame rate (60 FPS).
- [x] Confirm max HP, defense, and recovery upgrades and all four spy tools unlocked.
- [x] Confirm that the same CUDA detector locates the starting platform
      in live capture and replay. All 120 frames of the two-second paused
      test matched at 960 × 740, with the top edge at row 582.
- [x] Measure a 12-second manual clip with jumps, grapples, and Rush Mode.
      Capture processed 720 frames at 59.99 FPS, with zero recording drops.
      The original detector took 3.589 ms at p99 from callback entry to
      result including pixel readback. This excludes Windows delivery time.
- [x] Check the revised lower-rim detector against 15 manually reviewed
      frames from that recording, including coin occlusions and gaps.
- [x] Verify manual Space timing. The first clip lacked key events. With
      the recorder and NIKKE both running as administrator, a four-second
      test recorded seven presses and six releases. The first press started
      frame 0 and Space remained down at the last frame. All 240 frames
      replayed with identical detections and consistent Space state.
- [x] Record two manual runs through the result screen and verify replay
      against the stored platform detections on all 14,351 frames.
- [x] Export and decode both Phase 2 replays. Check all 960 frames for
      repeatable detections, counter progression and valid bounds.
- [x] Calibrate final-score recognition and test it on a separate run.
- [x] Fit the jump arc and a grapple trajectory table using both runs.
- [x] Swap training and validation runs to measure time and travel errors.
- [ ] Compare single holds, second presses and early releases at matched
      takeoff points. Check narrow platform and laser contact boundaries.
- [ ] Correct inconsistent in-game distance and gold readings.
- [x] Label the chocolate pickup and calibrate its detector.

## 9. Future milestone — CPU fallback

After the event, add a CPU vision fallback for machines without compatible
CUDA hardware. Evaluate it against the same labeled recordings. Defer
backend selection, CPU-specific dependencies, and comparative benchmarks
until that milestone.
