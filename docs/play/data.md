# Play data

[Automatic play](../PLAY.md) can write a full recording, the detector's
measurements, proposed actions and actual key transitions. Keep these
files local under the Git-ignored `recordings/` directory. The images
can contain account information.

## Per-frame annotations

`play --send-input` saves lossless frames and CSV files automatically under
`recordings/play-<time>-<process>/`. The terminal prints the path.
Choose a new directory with `--data DIR` or disable this export with
`--no-data`. Read-only play collects data only with `--data`,
`--damage-clips`, `--healing-clips` or `--ending-clip`.
The following command observes the NIKKE window without sending input.

```powershell
.\target\release\rush.exe play --seconds 30 --data recordings\observe-01
```

Each attempt has its own folder from `run-01` through `run-05`. Join
`frames.csv` to `objects.csv` by `frame` within a single attempt. Use a
left join to retain frames with zero detections. The CSV files contain
automatic detector estimates. They do not contain images or manual
keystrokes.

| File | Contents |
| --- | --- |
| `detector.id` | Detector identity for all attempts in a session, independent of the selected model snapshot. Sessions through live-36 used the original counter reader. |
| `run-01/frames.rush` | One lossless 960 × 740 RGBA image for each row of `frames.csv`, including startup and the final observation. |
| `run-01/frames.csv` | One row per controller observation, including startup, missing detections and the last decision. |
| `run-01/objects.csv` | One row for each detected object, with type, track ID, box, confidence and velocity. |
| `run-01/diagnostics.csv` | Tracking, timing and decision details for Phase 5.5 and Phase 5.6. |
| `run-01/flight.csv` | Attachment evidence, release schedule, coast classification and gap alternatives. |
| `run-01/learning.csv` | Phase 5.6 forecasts and shot rankings for each observation. |
| `run-01/snapshot.json` | Phase 5.6 model at the start of this attempt. |
| `run-01/attempt.json` | Phase 5.6 attempt summary, decision digest, validation and update outcome. |
| `run-01/update.json` | Model schema, mode and between-run processing time in microseconds. |
| `run-01/ending.json` | With `--repeat-after-depletion`, gauge, elapsed time, last full pose, distance and eligibility for another attempt. Focus, F12 and the stable training card still gate each restart. |
| `runs.csv` | Stop reason and final key state after cleanup. A verified training score appears only after a stable result. |

The object schema matches [replay detections](../REPLAY.md#object-data).
Positions use the 960 × 740 image, including margins. `player` marks
Ade's face and `feet` marks her feet. Coins are individual `gold` and
`silver` boxes. Other detections include `floor`, `gap`, `laser`,
`anchor`, `hook`, `fragment`, `shield`, `bubble`, `magnet`, `chocolate`,
`obstacle` and `healing`. The last marks the group of moving crosses
around Ade. The face and feet fields remain empty when obscured.
Track IDs restart each attempt. A brief missed detection can be
reassociated using the measured displacement. At 960 × 740,
`scroll_px_s` uses signed image displacement between observations
and the capture clock. Zero means a measured repeat. A blank value
means translation was unavailable. The independent controller speed
estimate uses positive forward speed and the observation clock.

- `frame` starts at zero after GPU warm-up. The live player samples
  at up to 60 Hz. Use successive `capture_us` values to find gaps.
  `observed_us` marks callback entry and `processed_us` follows the
  input check. These are monotonic microseconds. Windows presentation
  timestamps can lead the callback clock slightly.
- `face_x`, `face_y`, `feet_x`, `feet_y`, `hook_x` and `hook_y` give the
  centers used by the controller. Empty coordinates or gauges mean
  unavailable. `visible_gold` and `visible_silver` count boxes in that
  frame. `gold` and `silver` are collected totals from the HUD. `overflow`
  counts candidates beyond the 128-object buffer.
- The raw `hp_pct` field can include the sweep when the Rush gauge
  disappears. Schema 4 leaves the policy estimate unknown until
  a distinct observation confirms a stable gauge. The fitter writes
  `gauge-recovery` for the excluded observations.
- `rush-transition` and `empty-gauge` describe visible context at
  key-up. Only offline evaluation can use a verified result and
  terminal pose loss to label an interrupted shot as censored.
- `action`, `reason` and `proposed_down` describe the policy. `armed`
  and `key_down` describe the input gate. `last_key_us` changes only
  after Windows accepts a press or release. A watchdog release can occur
  after the last frame, so check `runs.csv` for the final state.
- `starting` includes any old score card while preparing a run. `menu`
  is 1 on the title, 2 on status settings, 3 on pause and 0 otherwise. `click`
  identifies a successfully dispatched button. Use `verified_score` in
  `runs.csv` for the outcome. The separate result check happens after
  play ends.

The capture callback queues up to 240 observations for CSVs alone or 60
with image data. The annotation worker forwards each image to a dedicated
CPU encoder with a six-frame queue. Optional clips share those pixels.
If the disk fails or the capture queue fills, the player stops and reports
an incomplete export.

## Decision fields

The CSV contains one row per frame. Join it to [other replay exports](../REPLAY.md#read-the-csv-files)
by `frame`. Use the full sequence because `--frame` discards motion history.

- `Jump`, `Grapple` and `Transfer` each request a new press. `Hold` keeps
  it down. `Release` ends it. `down` is the proposed state after the action.
- `speed_px_s` is positive world speed. `anchor_x` is the next chandelier
  center. The [grapple model](../PHYSICS.md#motion-model) uses a confirmed
  hook position. Blank `landing_x` and `clear` indicate no supported forecast.
- `rush` requires a positive Rush gauge. `shield` tracks the visible bubble.
  `magnet_visible` reports a pickup. Active magnet duration is unknown.

Both decision and live frame CSVs include `plan_next`, `plan_delay_ms`,
`plan_nodes`, `plan_depth`, `plan_utility` and `plan_risk`. These report
the first proposed action and delay, candidates evaluated, actions in
the chosen sequence, relative utility and risk penalty. Empty fields
mean the controller had no plan to apply, for example during a fixed
jump tap, outside calibration or while following a hidden hook. Normal
input limits, focus checks and release deadlines still apply.

See [controller decisions](controller.md) for the corresponding action
reasons and recovery conditions.

## Phase 5.5 diagnostics

During live play `--phase55` and `--phase56` add `diagnostics.csv` and
`flight.csv` to each saved attempt. Join them to `frames.csv` by frame
and both timestamps.
The raw object and frame exports keep their original schema.

From schema 7 onward, `diagnostics.csv` appends the recovery reason, shot age,
support age and remaining deadline in microseconds. Empty fields indicate
no decision of that type or unavailable evidence. Compare
`recovery` with `reason`. For example, a pending transfer can have
`approaching` support and later show `settling` before a measured catch.
An unchanged hook consumes its last measurement's lifetime. It cannot
refresh it. `descent_evidence`, `continuation_support` and
`forecast_choice` record the motion check, support or abstention
and the alternative first action under the measured continuation.
Only `action` records the policy proposal.

Schema 8 uses `released-marker` for a distinct supported marker after
release and `released-grace` for a short wait that adds no measurement.
On these rows age starts at key-up and remaining time refers to
forecast contact. `pose-grace` and `flight-coast` describe waiting
without a usable pose. `track-gap` can precede the first lamp while
the observed edge still moves consistently. No code infers an input
from the diagnostic text.

In `flight.csv`, `shot_us` identifies the logical press, `latched_us`
the measured confirmation and `fit_us` the motion reference. Compare
`release_by_us` with the actual key edge in `last_key_us`. The projected
hook bounds use the original lamp. Missing measurement ages are blank.
`gap_choice` reports the comparison. `selected` marks a new rescue,
while ordinary shots can still follow the original policy. The core,
possible and unknown fields summarize the
[modeled alternatives](../phase-5.5/README.md#implemented-behavior).
`delay_ticks` describes a possible later opportunity after a single
advance. It never queues a key.

- `capture_age_us` is signed and can be negative for timestamps from
  different Windows clocks. `detect_sync_us` includes GPU detection,
  synchronization and readback. `policy_us` and `gate_us` report
  controller and input gate time. Replay records only controller time.
- `progress` estimates ticks since the last observation. A blank means
  unknown or conflicting motion. The four cadence weights predict a
  repeat, one tick, two ticks or three or more ticks at the next
  observation. The controller learns separate frequencies after a
  repeat, a single step and a larger advance. Unknown steps break the
  sequence. Repeats cannot confirm a latch. `age_ms` refers to the
  last measured pose or marker.
- Ground, jump, swing and released-flight weights are estimates. Hook
  confirmation requires measured movement. `hp_lower` carries a short
  conservative estimate through unreadable frames.
- For a transfer, `now` and `wait` compare dispatch with the next usable
  observation. For a projectile they compare holding and releasing.
  The risk and window-loss columns summarize geometric scenarios. They
  do not predict an actual attachment rate. `supported=false` can also
  mark a timing decision whose speed interval only partly overlaps
  the calibrated fit. `scenarios` counts the timing or rescue scenarios.
  A separate schema 9 gap comparison can run even if this count is zero.

## Phase 5.6 learning logs

Schema 6 appends `hook_view`, `hook_age_ms`, `hook_x`, `hook_y` and
`hook_candidates` to `learning.csv`. The count covers every raw hook
candidate exported in `objects.csv`. The coordinates show the controller's
selected measurement and stay blank when no candidate qualifies.
A `Repeated` hook keeps its last real sample time. Only distinct measured
settling motion can confirm an attachment.

In `learning.csv`, `progress` describes the latest measured advance.
`p_repeat`, `p_one`, `p_two` and `p_many` forecast the next one.
`brier` scores the preceding prediction when a usable observation
arrives. `noise` and `cross_offset` describe current scroll uncertainty
and healing marker alignment. In shadow mode these fields and the
action describe the candidate. Use `frames.csv` for actual input.

`reference` is the ordinary shot recommendation. `ranking` explains
the [first-action comparison](controller.md#phase-56-shot-decisions).
`ranked=true` marks a decisive comparison. Compare `fire_value` and
`wait_value` with `uncertainty` and the coverage fields in `flight.csv`.
`short_coast=true` identifies the short descent forecast.
For `marginal-transfer`, the two values give immediate possible
coverage and the best possible coverage at any later launch.
The uncertainty field gives the motion allowance used in the
majority check. The ordinary weighted wait remains in `flight.csv`.

On a [schema 9 fatal gap](../phase-5.6/numeric-rules.md#schema-9-transfer-risk),
`now_risk` and `wait_risk` give nominal loss estimates. Window loss still
describes timing. The `risk-transfer`, `risk-wait` and `risk-overlap`
rankings report negative nominal losses as values. The latter leaves the
established cue in control. The `fatal` and `unresolved` fields give the
optimistic loss and the width of the contact interval. `now_unknown`
and `wait_unknown` track possible contact with uncertain follow-up terrain
separately. Do not add this mass to the interval. The coverage columns
in `flight.csv` retain the earlier continuation-dependent comparison.

New learning logs append `immediate` and four estimates per alternative
under `now_`, `delay_` and `coast_`. A jump or shot competes with waiting
for a distinct observation and coasting. A voluntary release competes
with holding until the next observation or until the deadline. The four
fields describe fatal mass, expected HP loss, unresolved mass and
surviving visible coin points within the forecast. Blank fields indicate
no comparable alternatives. Earlier logs retain their original columns.
Repeated observations of the same coins must never be added across rows.

For a release investigation, find the last nonempty `release_by_us`
for that shot before the release. Subtract `observed_us` to measure
the decision lead and `last_key_us` on the key-up row to measure the
dispatch lead. The [live-35 example](results.md#live-35-healing-release)
shows why the two differ.

Check `change.disposition` in `attempt.json` and compare `change.next`
with the next attempt's `change.parent`. `accepted` carries a validated
update forward. `uncertain` retains the active model. `rollback` restores
the original model. `terminal` ends the sequence. Use
[saved batch replay](../phase-5.6/workflow.md#reproduce-a-saved-batch)
to reproduce the entire sequence.

## Full-frame detector regression

The zero-based `frame` index selects an image. New archives use
[lossless delta compression](../DEVELOPMENT.md#frame-timing-and-storage)
with one keyframe every 60 frames. Use `--no-frames` to keep just the CSVs
and any requested clips. At 60 FPS a minute of 960 × 740 RGBA takes
about 10.2 GB before compression. Keep the archive local because the
NIKKE window may include account information.

```powershell
$run = 'recordings\observe-01\run-01'
.\target\release\rush.exe replay "$run\frames.rush" --frame 60 --png "$run\frame60.png"
.\target\release\rush.exe replay "$run\frames.rush" --verify --verify-scene --csv "$run\replay.csv" --detections "$run\replay-objects.csv"
```

Compare the replay HUD and object boxes to the live CSVs by frame and
capture timestamp. The archive stores no manual Space samples. Use
`focused`, `armed`, `key_down` and `last_key_us` from the original
frame rows for live control analysis. The result verification after
the controller stops is separate from this archive.

To inspect the last observed grapple or transfer in PowerShell, select
the frame first and then read the objects seen at that instant.

```powershell
$run = 'recordings\observe-01\run-01'
$shot = Import-Csv "$run\frames.csv" |
    Where-Object { $_.action -in 'Grapple', 'Transfer' } |
    Select-Object -Last 1
if ($shot) {
    $shot | Select-Object frame, action, reason, face_y, anchor_x, key_down
    Import-Csv "$run\objects.csv" | Where-Object frame -eq $shot.frame
}
```

## Damage clips

Use `--damage-clips` for sudden HP drops and `--healing-clips` for
HP gains such as chocolate pickups. Either option saves short, lossless
recordings of the normalized NIKKE window, enables annotations
and conflicts with `--no-data`. The clips remain local and may contain
account information. For a single automatic training attempt, use

```powershell
.\target\release\rush.exe play --send-input --restart --damage-clips --healing-clips --ending-clip --seconds 240
```

After two valid HP readings within one percentage point, a change of at least
five points in a selected direction saves up to 600 ms before the change
and 1.5 seconds after it. Another selected change during a clip extends
the same file. The worker records the first 12 events per attempt across
both directions. At 60 FPS one complete isolated event
can use about 360 MB before compression. Focus loss, a break in gameplay,
or a capture gap over 100 ms closes the current clip and clears history.

`clips.csv` lists one row per event. Compare `hp_before` and `hp_after`
to distinguish healing from damage in a shared file. `start_frame`, `end_frame` and
`hit_frame` index `frames.csv` and include both endpoints. Use
`hit_in_clip` as the zero-based index for `replay --frame`. If there
were no qualifying changes, the index contains only the header.

```powershell
$run = 'recordings\observe-01\run-01'
$hit = Import-Csv "$run\clips.csv" | Select-Object -First 1
if ($hit) {
    .\target\release\rush.exe replay "$run\$($hit.file)" --frame $hit.hit_in_clip --annotated "$run\hit.png"
}
```

The clips preserve the original frame timestamps. Use the run's CSVs
for controller decisions and dispatched keys. The clip has no manual
Space observations.

Add `--ending-clip` to keep up to two seconds of final gameplay even
if HP never drops. It saves `ending-<first-frame>.rush` separately
from the HP event index. The number identifies the first frame in
`frames.csv`. Capture uses the same focused gameplay frames and
retains at most 122 frames. A discontinuity starts a new sequence.
The worker writes the file after input stops. This option also enables
annotations and conflicts with `--no-data`.
