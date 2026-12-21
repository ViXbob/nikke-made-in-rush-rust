# Landing prediction and calibration

The predictor estimates when Ade will reach floor height and how far the
world will move. It assumes the measured speed persists and there is no
new attachment. Always check for a platform at the predicted location.
A forecast alone cannot establish that a route is safe.

## Predict a landing

[Build the CLI](../README.md#build-on-windows) and run these commands
from the repository root. The built-in model works without recordings.
Use the positive speed of the moving world in pixels per second at
960 × 740. The first example starts at a ground press. The second starts
on the third frame of a confirmed attachment, using the hook's X on that
frame.

```powershell
.\target\release\rush.exe predict --speed 740
.\target\release\rush.exe predict --speed 740 --hook-x 430
```

At that speed a jump takes about 503 ms and covers 372 px. The example
grapple has about 1,034 ms and 765 px of travel remaining. The output
includes a timing allowance and 17 trajectory samples. A platform may
still be outside the viewport at the time of prediction.

## Refit and validate

For normal regression, use the [full live suite](FIXTURES.md). The
[fit test](../tests/unit/physics/calibration.rs) checks known synthetic
jump and swing parameters, including a separate validation clock.
The [model tests](../tests/unit/physics/model.rs) cover the shipped fit.

```powershell
cargo test --release --locked --lib physics::
```

Refitting is optional and requires two **new** independent
[manual captures](CAPTURE.md#record-a-full-run) in `RUSH0002` or
`RUSH0003` format with Space timing at 960 × 740. The automatic
`frames.rush` files store no manual Space events. A focus log cannot
replace press timestamps for `calibrate`.

Each new recording needs at least three isolated jumps and five complete
grapples with scroll measurements. Vary hook positions and speeds.
After capturing both files, substitute their paths here.

```powershell
.\target\release\rush.exe calibrate recordings\calibration-a.rush recordings\calibration-b.rush --csv recordings\validation.csv --traces recordings\trajectories.csv
```

The command replays CUDA detections from the original files. It trains
on one run, predicts the other, swaps the two, and finally prints the
pooled coefficients. Recalibration leaves the built-in profile unchanged.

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

## Results

These historical measurements describe the [built-in profile](../src/physics/reference.rs).
The original calibration used two manual runs at 60 FPS and 960 × 740.
Each validation pass fit one run and predicted the other. The pooled
fit used both. Those source recordings were retired. The current
regressions exercise the model without refitting the historical data.

| Held-out run | Motion | Landings | Median time error | p95 time error | Travel samples | Median travel error | p95 travel error |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Jump | 13 | 5.8 ms | 12.9 ms | 10 | 3.6 px | 10.9 px |
| 2 | Jump | 15 | 5.7 ms | 15.8 ms | 9 | 5.8 px | 34.0 px |
| 1 | Grapple | 25 | 8.6 ms | 31.9 ms | 22 | 3.7 px | 22.8 px |
| 2 | Grapple | 36 | 11.4 ms | 27.0 ms | 21 | 8.0 px | 24.8 px |

Errors are absolute. Percentiles use the nearest index in the sorted
observations, counting from zero. Across both folds, the worst timing
errors were 21.3 ms for jumps and 32.8 ms for grapples. The p95 vertical
errors were 14.8 px over 858 jump samples and 37.7 px over 3,749 grapple
samples. The largest grapple error reached 82 px. The rotating sprite
makes vertical clearance less certain than landing time.

Of 234 presses, 93 showed takeoff from the ground, 104 showed a latched
hook and 37 remained unconfirmed. Of those 104 grapples, 35 transferred
to another chandelier, eight had no clear contact within 1.65 s
and 61 landed on a visible floor. Nineteen of those landings
followed a chain transfer. Landing error measures the observable completed
flights only. These counts do not establish an attachment success rate.

## What the timestamps mean

Space events and `observed_us` share the recorder's monotonic clock.
The Windows frame timestamps can lead the callback timestamp in these
files. The analysis uses elapsed callback time for image measurements,
including scroll and landing. The measured delay starts when the recorder
receives the key and ends at the first matching image. Input dispatch
latency and physical display latency remain unmeasured.

| Observation | Samples | Median | p95 |
| --- | ---: | ---: | ---: |
| Interval between active callbacks | 13,422 | 16.2 ms | 28.2 ms |
| Ground press to jump pose | 93 | 20.2 ms | 32.5 ms |
| Airborne press to visible hook on confirmed attachments | 104 | 31.2 ms | 51.9 ms |
| Airborne press to confirmed attachment | 104 | 95.3 ms | 143.9 ms |

A landing requires airborne evidence followed by three supported frames
with the lower contact near the platform. The first of the three supplies
the contact time. Calibration excludes standing poses under healing
crosses because the first visible foot can arrive several frames after
touchdown. Live control can still use those poses to plan the next jump.
A hook must move left while staying near Y = 288 for
three observations. The last supplies the prediction time and hook X.
A new confirmed attachment ends the preceding flight. Lost focus,
unrecognized scenes and long gaps interrupt observation.

## Motion model

The scroll estimate uses at least ten measured intervals in the last
600 ms. It prioritizes platform and laser boundaries and chandelier
centers. A laser box covering Ade's X position and narrower than one
coin spacing (38 px) may be a stationary pickup effect. The estimator
uses its edges only when stronger landmarks and pickups are absent.
Damage can also split a long beam around Ade. The two inner edges
then track her outline, so the estimator prefers the beam's outer
edges, terrain and moving pickups. If only the split is visible,
repeated positions can still trigger the stationary safeguard.
The planner still treats every detected laser as a hazard. Pickups can
move independently under magnet effects, so they normally serve as
secondary evidence. Forecast speed uses observations available
at the reference frame. The travel check sums the subsequent measured
shifts without filling gaps. There were 62 complete horizontal comparisons
out of 89 landings. These are image-based estimates of world displacement.

**Jump.** From a ground press, the median contact time was 502.8 ms,
including 20.2 ms to the takeoff pose. The fitted foot trajectory starts
at Y = 591, rises 151.3 px and returns to that level. With seconds after
takeoff and positive Y pointing down, the initial velocity was −1,254
px/s and the effective gravity was 5,196 px/s². The fit uses the middle
60% of each jump to reduce the effect of pose changes. Isolated jump
holds ranged from 76 to 247 ms.

**Grapple.** Once the hook settles, fit remaining time from its observed
X and the positive scroll speed. The fitted equation uses seconds and
reference pixels.

```text
remaining = 0.640328 + (hook_x - 138.448894) / speed
travel = speed × remaining
```

The constants describe an empirical relationship. The predictor uses a
17-point table of foot positions, interpolated by elapsed fraction and
adjusted for hook X. Each point uses a robust line fit across completed
swings. The supported hook X range is 359–523. The surrounding chandelier
center differed from the hook by −73 to +65 px at confirmation, so the
two coordinates cannot be interchanged.

At the forecast frame the measured speeds ranged from 508 to 998 px/s
across all classified motions. The original predictor uses the ranges
observed for completed flights, rounded outward to 508–878 px/s for jumps
and 584–977 px/s for grapples. It rejects extrapolation beyond these ranges.

### Initial grapple during a jump in schema 16

The [vertical jump fit](../src/physics/jump.rs) does not take a scroll
speed. Ground-route planning and pinned older controllers still use the
original joint landing fit. An initial rescue can use a measured descent
even when that joint fit is unavailable. The CLI uses the new vertical
curve for a ground press. Scroll determines horizontal travel and padding.

The retrospective calibration covers the 84 retained runs through live-46.
Of 5,123 recorded jump proposals, 1,166 had a grounded press, observable
lift, apex and three supported landing frames without a new press. Of these,
921 had a visible takeoff pose within 100 ms and the modal first landing
pose at face Y 531. The last filter excludes later observations of an
already standing player. Timing starts at actual key down for calibration
only. The controller never reads recording key data.

The median first takeoff pose was at 20.556 ms and the first supported
contact at 500.900 ms. Median per-jump curvature over the middle 60% gave
gravity 5,233.49 px/s² and initial velocity −1,256.94 px/s. The absolute
contact-time error at p95 was 15.55 ms. Adding a presentation tick and
rounding up gives two ticks. The clean subset spans 508–876 px/s with
Pearson correlation 0.030 between speed and duration. Higher speeds remain
an extrapolation. A successful grapple interrupts the jump and cannot
supply a clean landing time.

On descent the median face and foot positions per remaining tick give
a phase observation. A repeated pose consumes wall time without advancing
that observation. A skipped pose can advance several steps. The change in
the foot animation near face Y 465 makes foot velocity alone unreliable.
The [grapple window](../src/control/planner/window/grapple.rs) requires the
entire estimated landing interval to lie inside a measured gap. It adds
the discrepancy between corrected and observed scroll, accumulated motion
noise and the current tracking error to the horizontal margin.

The game does not reveal the last possible attachment time. Unhooked
falls in live-23/1, live-29/2 and live-46/1 show up to three more visible
poses after floor height. Live-46/2 still catches near floor height.
As an explicit modeling assumption, vary the deadline uniformly from
floor height through three additional ticks. Perturb that interval by
one tick plus pose residual. This is a sensitivity model. Visibility,
physical contact, three-sample confirmation and loss of HP are different
events. The data cannot establish a calibrated probability of death
after an alternative input.

For each response lag, intersect the descending projectile with the
moving lamp up to the settlement limit and the outward segment limit.
Weight each crossing by conditional attachment probability and the
fraction of deadlines it precedes. A known fatal continuation cannot
earn survival. Unseen terrain after attachment is reported as unknown
and the risk estimates describe the immediate rescue only. The same
[WAIT recursion](../src/control/planner/window/risk.rs) prices future
observations, repeats and expiration. Compare the paired differences
under shared errors. The displayed extrema are sensitivity ranges.

### Late transfers in schema 17

The [transfer model](../src/physics/projectile/transfer.rs) distinguishes
a geometric crossing from a held attachment. A visible hook can pass
through the upper left of the old rectangle without latching. It also
rises more slowly near the end of its outward path. For a measured
non-Rush transfer, the existing response model still assigns probability
to each of the three response lags. The following correction applies to
the one-tick branch when the lamp is beyond X 610 at dispatch and six
outward samples fit in the remaining time.

The fit used live-23 through live-40 and manual sessions 1–4. Of the
98 labeled launches with identified early response and covered poses,
96 caught and two missed. The rows below give median vertical offsets
from the face at dispatch by outward slot, in pixels, before snap.

| Face Y | Launches | 0 | 1 | 2 | 3 | 4 | 5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 382–392 | 53 | −60 | −86 | −112 | −136 | −159 | −180 |
| 393–401 | 45 | −54 | −80 | −104 | −127 | −149 | −169 |

Interpolate the hook and the moving lamp between ticks. Track both
the time inside the inner rectangle and the nearest sampled distance
to it. Forward displacement outside the ordinary face X envelope
shifts the launch origin. Offline shot queries can supply `face_x`.
Two distinct lamp displacements constrain scroll with a pixel of
rounding allowance between endpoints.

The sixth sample is the last slot with measurable support in both
phases. Compare its leftward and upward offsets jointly against the
frontier of the caught paths. For each catch, take the larger excess
over its two coordinates, then use the smallest nonnegative distance
to the set of supported pairs. The empirical 90th percentile errors
are 2.89 px horizontally and 1 px vertically from 27 visible sixth
samples. For a high pass outside support, taper the pooled contact
probability toward the smoothed miss rate at the observed edge. A
longer inner crossing reduces that correction. The two identified
misses give a Beta(2.5, 0.5) posterior under a Jeffreys prior. Paired
scenarios vary the miss rate by one posterior standard deviation and
shift the trajectory. These are sensitivity bounds. The edge sample
is too small to establish precise probabilities for unfamiliar shots.

For a high pass with a measured fatal gap, the [release forecast](../src/physics/descent.rs)
uses distinct poses. In the two phases, 110 and 18 observed one-tick
transitions gave median face increments of 14 px and shoe increments
of 12 and 9 px respectively. The lower and upper trajectories also
vary shoe motion. Later increments have very little support and are
extrapolations. Repeats cost time but do not advance this trajectory.

The [planner](../src/control/planner/window/gap.rs) counts a supported
intercept before expiry in the main WAIT comparison, including when
the old angle gate would have admitted it only as a hypothetical
rescue. A deferred comparison retains the target identity for at most
the existing pose freshness interval. The next distinct observation
must independently pass the lamp, descent, hazard and input checks.
No future input is queued. Outside support the prior comparison remains
available. See the [87-run study](phase-5.7/validation.md#late-transfer-study).

### Earlier transfers and partial jump poses in schema 18

The [contact model](../src/physics/projectile/transfer.rs) has a separate
one-tick transfer fit for face Y 363–374 beyond lamp X 610. It uses the
fifth outward sample. The earlier upper pass can be over before the
sixth sample used by schema 17. The pre-live-48 set has 29 eligible
non-Rush transfers with an identified one-step response. Of these, 27
caught and two missed. The median vertical offsets from the dispatch
face are −62, −90, −116, −142 and −166 px. Both misses are above the
lamp and farther left than the observed catches.

Use the joint upper and left frontier of the catches. Allow the measured
p90 horizontal error of 2.25 px before applying the miss penalty. The
vertical sensitivity is 2.5 px. Both errors use 26 visible fifth samples.
The earlier adjustment leaves the second and third response rays alone.
All response lags contribute to the loss of a press. A new high-pass
opportunity requires that the affected one-tick response carry more mass
than the later responses combined. In 404 observed early one-step
transitions the median face and shoe increments were 16 and 20 px.
The next pose uses the existing late-release model.

The [paired comparison](../src/control/planner/window/risk.rs) keeps a
strict winner. On an unresolved timing advance after a measured skip,
the [ranker](../src/control/planner/rank.rs) can resolve an existing
proposal by bounded regret. Subtract SHOT loss from WAIT loss in each
shared scenario. A positive difference favors SHOT. The nominal gain
must exceed the current uncertainty allowance and the worst modeled
disadvantage must fit inside it. A hypothetical future press alone
cannot authorize input. Last-opportunity and marginal rescue rules
still apply. Unrestricted use of this criterion moved confirmed shots
in the initial study.

During a damage blink the ear detector can emit a face with no shoes.
An owned gap jump with an unused attempt and a released key can reach
the [same grapple planner](../src/control/planner/window/grapple.rs)
while these partial observations are fresh. This path precedes the
legacy 200 ms recovery limit and permits ascent, apex and descent.
It requires a current measured face and tracked lamp, a distinct step,
airborne evidence, no competing hook and a fatal gap covering the full
projected contact interval. Existing tap, release and focus rules remain.

The [phase estimate](../src/physics/jump.rs) weights plausible world
steps by the elapsed press clock and observed face height. The table
extends the original descent medians through the apex to ascent. Each
phase implies a shoe height, a direction and time remaining. The filtered
height checks consistency only because it already includes the face.
The evaluator integrates the phase masses and response lags before
comparing actions. Paired scenarios also perturb the observed height
by the filter spread. No synthetic foot observation enters terrain
checks, grounding, pose history or the detector. The reported ranges
measure sensitivity under these assumptions. No recorded catch labels
are available for the new face-only launch in live-48.

See the [90-run comparison](phase-5.7/validation.md#initial-grapple-and-transfer-recovery).

### Full high-speed swings in Phase 5.6

Schema 3 adds a separate [high-speed fit](../src/physics/fast.rs) for
confirmed hooks under the 640 ms hold schedule. The fit combines the
[original 25 contacts](../src/calibration/landings.csv) with
[18 additional landings](../src/calibration/swing_labels.csv) reviewed
against full automatic recordings. Each label identifies confirmation,
actual release and first visible landing. The importer checks for an
uninterrupted flight with a single release edge. Actual key times are
available only to the offline fitter.

The model uses one duration residual per training flight. It estimates
foot height from the historical hook-dependent curve plus a median
correction at nine equally spaced phases. Only visible shoes within two
ticks of the phase contribute. It interpolates the corrections between
knots. The timing allowance is the largest training error plus one
60 Hz sampling tick. The vertical allowance uses the largest per-flight
95th percentile of the absolute shoe error. These are empirical margins.

With training through live-29 the supported launch speed is above
977 and at most 1,006.39 px/s. Hook X must be 347–471 and expected
release must fall approximately 499–588 ms after confirmation. The
controller uses the original hold schedule to test release support.
The forecast cannot extend that hold. Unsupported flights retain the
independent short-descent check. A landing forecast still requires
measured terrain.

| Sessions | Reviewed | Within support | Inside ±25.86 ms | Mean absolute time error | Mean per-flight p95 shoe error |
| --- | ---: | ---: | ---: | ---: | ---: |
| Live-27–29 training | 13 | 13 | 13 | 5.79 ms | 30.14 px |
| Live-30 development | 11 | 11 | 11 | 4.70 ms | 29.48 px |
| Live-31–32 validation | 14 | 9 | 9 | 8.89 ms | 29.74 px |
| Live-33–35 inspected regression | 5 | 3 | 3 | 4.16 ms | 31.36 px |

All supported flights had a per-flight p95 shoe error within 49.72 px.
The seven abstentions include early releases and unsupported hook
positions or speeds. These counts apply to reviewed completed landings.
An intervening transfer leaves the original landing unobserved. The
small number of later flights limits precision on new runs.

### Short descent in Phase 5.6

The full swing fit can be valid at attachment and lose support as
speed increases. The [controller](play/controller.md#phase-56-shot-decisions)
checks the current speed and independently evaluates the
[short descent](../src/physics/descent.rs). It uses three distinct
poses with measured lamp travel and a calibrated time to floor for the
current foot height. The version 2 profile covers measured descents
up to 1,002.90 px/s. When the estimates disagree, the landing interval
widens to cover both forecasts.

The short estimate applies to a descending flight only. The standalone
`predict` command keeps the original 977 px/s swing limit because it
has no observed release context. See the
[calibration workflow](phase-5.6/workflow.md#version-3-motion-review)
for release and projectile evidence.

## Decisions and limits

- **Space sequence.** All 65 observed jump-to-hook transitions used a
  distinct second press, 197–423 ms after the first (median 306 ms).
  A continuous hold from takeoff remains untested. Successful attachments
  had pre-press chandelier centers 110–412 px ahead of X = 287. Treat this
  as the observed spread, since hook trajectory and vertical pose also vary.
- **Release.** Attached holds lasted 397–944 ms. In 38 of 61 completed
  grapples the release preceded the highest detected face position.
  Release to contact ranged from 290 to 670 ms (median 462 ms). For run 1
  presses at frames 590 and 941, the same confirmed hook X of 413 and
  similar speeds produced contact times within 4 ms despite a 93 ms hold
  difference. Predict from the latch and recheck during the swing. The
  data cannot isolate how an earlier release would change the trajectory.
- **Timing.** Pooling the held-out errors gives p95 values of 15.8 ms
  for jumps and 30.5 ms for grapples. Add the p95 callback interval and
  round up to whole 60 Hz ticks. This yields provisional allowances of
  **50 ms for a jump** and **66.7 ms for a confirmed grapple**. At 740 px/s
  these correspond to 37 px and 49 px of world travel. Live control will
  also need a budget for dispatch and current frame age.
- **Collision evidence.** In run 2 frame 3376, Ade landed at the lip of a
  platform beginning at X = 281. The nominal player X was 287. Grounded
  foot detections varied by up to 34 px at p95. In frames 4427–4428 the
  feet moved from Y = 508 to 563 while crossing the laser mask starting
  at Y = 553, and visible HP went from 71% to 60%. These examples constrain
  the visible transition. Exact hitbox edges require more near misses.
