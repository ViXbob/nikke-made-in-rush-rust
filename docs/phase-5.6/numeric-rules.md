# Phase 5.6 numeric rule audit

See the [threshold review](threshold-review.md) for the live-39
releases, measured detector gaps and schema 7 regression results.

The [review catalog](../../src/calibration/rule_catalog.tsv) groups the
consumers of numeric rules in `src/control`, `src/physics`, `kernels`,
`src/model` and decision-relevant session code.
Each group identifies its units, evidence, reason for retaining the
rule and regression tests. Use the [offline fit](workflow.md#prepare-the-corpus-and-fit)
to join those reviews to the current source expressions in
`inventory.tsv`. The output also includes categorical conditions such
as early returns and match branches.

## Interpreting a rule

| Class | Authority | Examples and review criteria |
| --- | --- | --- |
| Safety | Controller and session | Focus, stale clocks, stationary stops, key spacing, maximum hold, menu recognition and the watchdog override the model. A higher score cannot relax a stop. |
| Layout | Shared representation | The reference image is 960 × 740. The playfield spans X 209 through 750. Coordinates, ABI size, pixel order and conversions between seconds, microseconds and nominal 60 Hz ticks must agree across the detector and controller. Actual observation times remain authoritative. |
| Engineering | Runtime and reproducibility | The eight-wide, two-second beam bounds work. Fixed buffers, deterministic ties, sample counts and interpolation knots have to meet latency, memory and replay constraints. |
| Fitted | Measured observations and labels | Examples include the release-to-contact median, response distribution, cross travel, motion residuals and contact uncertainty. Refit on training runs and report support and error on later attempts. |
| Fallback | Explicit policy when evidence is limited | Detection colors, visual cutoffs, timing envelopes and incomplete-pose handling keep prior behavior where the available labels cannot establish a better rule. Review misses, false positives, abstentions and successful neighbors before changing a fallback. |
| Preference | Planner objective | Material survival risk takes priority over pickup value. The acceptable separation between two uncertain options and the cost of spending the last attempt are policy choices. Evaluate them against successful decisions, damage and realized score separately. |

The classification describes the named consumer's primary purpose.
For example, a timing limit can be fitted in seconds and then enforced as
a hard deadline. A consumer of that fit can also apply a conservative
fallback when speed is unsupported. The [model schema](../../src/model/mod.rs)
validates finite coefficients and supported bounds before use. A loaded
model cannot change input permissions, process privileges, the number of
attempts, or the session's verified restart requirement.

## Gameplay rules with limited support

### Pose eligibility and handoff

[Flight](../../src/control/flight.rs) requires a measured takeoff or a
confirmed swing and checks cooldown before proposing another shot. The
existing Y 565 shoe and Y 510 face cutoffs separate an elevated pose from
the standing band. The 45 ms estimate for the start of a takeoff first
seen in flight is a fallback. Requiring three grounded measurements for
the ordinary landing transition protects against a single bad shoe box.
A previously high pose at Y ≤ 305 in image coordinates followed by at
least 40 px of descent identifies a candidate transfer. These positions
describe the recorded poses and do not establish a universal launch
boundary. The prior angle test's Y 425 cutoff belongs to that heuristic.

The [marker handoff](../play/controller.md#phase-56-handoff-from-hook-to-healing-markers)
uses two distinct paired observations to check a height residual.
[Recovery limits](../play/controller.md#sources-of-recovery-limits)
separate the fitted pixel errors and time budgets from the broader
pose-history filters. A missed image cannot refresh a marker or grant
a longer hold. Keep the following temporal controls when changing this code.

| Case | Required behavior |
| --- | --- |
| Live-26 run 4, 5055–5074 | A stale marker pair cannot veto the short pose bridge when the marker is absent at exit. Keep the original hold and release. |
| Live-33 run 2, 1607 and 8876 | Fresh full-pose overlap after exit supersedes a pre-exit residual. Preserve the supported healing swings. |
| Live-35 run 2, 10986–11002 | When the hook leaves view, follow the distinct rising marker within the original deadline. Keep subsequent jump taps independent. |
| Live-36 run 3, 3313–3344 | Outside swing support, require two distinct measured rises before using crosses on their own. An unchanged observation consumes the repeat allowance. Preserve the original 640 ms fallback. |
| Live-38 run 6, 2888–2907 | An identical clipped component on the same lamp can spend the fitted repeat allowance. Keep the original measurement time and deadline. |
| Live-38 run 6, 2977–2983 | Keep the first pending grapple repeat inside the 60 ms launch allowance. Require a matching target and measured advance. An outbound projectile supplies no latch sample. |

### Projectile support

The [pixel tests](../../tests/integration/hook.rs) exercise a full
playfield search, including a partially occluded Rush projectile at
live-26 run 5 frame 5729. The [geometry checks](../play/controller.md#hook-recognition-across-the-playfield)
describe interior dimensions, fill and rim measurements. None defines a
maximum launch height. The 238 px threshold affects historical policy
comparisons and the [first-hook labels used by the offline fitter](threshold-review.md#the-offline-y-238-cutoff).
Schema 6 live tracking uses the measured lamp row and
its error range for the upper flight phase. The first outbound sample
needs a plausible pose and target. Subsequent motion is checked against
the previous measured sample and the fitted travel uncertainty.

The [projectile model](../../src/physics/projectile.rs) uses relative
screen coordinates. The first visible projectile sample already includes
launch response. Add the measured chandelier displacement once. The
historical height table interpolates between seven face-height knots. The
shoe adjustment caps the discrepancy at 16 px and applies one quarter of
it because shoes move during rotation. The straight segment ends after
at most seven ticks to exclude the snap onto a lamp.

The historical inner rectangle spans X −55 to 0 and Y −85 to −18 px
relative to the lamp. The outer rectangle spans X −73 to 18 and Y −100
to 32 px. These [empirical bounds](../phase-5.5/transfers.md) include hook
extent. A swept crossing between ticks is marginal. The historical comparison needs
an actual simulated tick in the inner rectangle, face Y 311–413 and a
first outward center in the measured Y 260–375 band. A measured vertical
error may broaden marginal support. Neither a projected hit nor a
classifier score can establish an attachment. The
[contact labels](../../src/calibration/contact_labels.csv),
[shot outcomes](../../src/calibration/attachment_labels.csv) and
[lamp labels](../../src/calibration/lamp_labels.csv) measure different
questions and must retain their separate denominators.

### Offline shot validation

The [contact predictor](../../src/physics/projectile/shot.rs) accepts a
JSON Lines file of pre-press observations. A ground jump alone is a
separate input. Its first airborne shot is a `Grapple`. A shot after
release from a swing is a `Transfer`. Supply a forward lamp center or
`null` when none was measured. Pass positive scroll in reference px/s,
optional face and foot heights, and the measured downward rate per
world step. Preserve a missing observation instead of supplying zeros.

```json
{"id":"a","kind":"Grapple","lamp":null}
{"id":"b","kind":"Transfer","lamp":[598,287],"speed":958.3,"face":421,"feet":449,"descent":14,"timing":{"capture_offset_us":8100,"interval_us":16700,"capture_interval_us":16000,"progress":1,"previous_progress":1}}
```

```powershell
.\target\release\rush.exe predict-shots recordings\inputs.jsonl --output recordings\predictions.jsonl
```

Each output includes the input ID, the [probability forecast](#schema-11-shot-probabilities)
and the fraction of response weight reaching each geometric region in
the existing 135 ms window. No forward target means MISS. An undetected
lamp can make this forecast wrong. A forecast never confirms a latch.

Ordinary transfers use the schema 10 fit. For initial grapples and Rush
transfers, use medians from live-23 through live-29. Select actual held
launches with a measured face and lamp, a first center X of 363 and a
second X within one pixel of 401. Require rise and exclude second samples
within five pixels of the settling row Y 288. Infer lag from lamp travel
to the first sample in units of one scroll step. Each trajectory provides
one offset from face Y and one rise. The third
response uses the second response's geometry with limited support.

| Launch class | Lag 1 count, offset, rise | Lag 2 count, offset, rise |
| --- | --- | --- |
| Initial, no measured descent | 417, −61, 46 | 280, −63, 46 |
| Initial, descending | 74, −54, 38 | 25, −45, 37 |
| Rush transfer | 98, −38, 30 | 43, −23, 29 |

Missing face values use the class medians 416, 428 and 318 respectively.
Ordinary transfers use 368, a 34 px shoe offset and 19 px/tick for a
missing rate. The output flags imputed poses.

### Schema 14 WAIT risk

The [gap forecast](../../src/control/planner/window/gap.rs) evaluates
each possible future launch from the current descent, lamp and clock.
It cannot use a later recorded hook, pose, action or latch to value WAIT.
It keeps the immediate shot and the fitted probabilities unchanged.

* A future step needs a descending pose, a target ahead of the tracking
  cutoff and time for at least one response tick. The ordinary transfer
  gate applies at the projected pose. An early launch must also satisfy
  the dispatch angle and either be closing or have rescue support.
* Outside these windows a new measurement may still justify a rescue.
  The nominal calculation waits past that step. The sensitivity check
  also evaluates the policy with a fresh rescue available within the
  calibrated reach, using possible or unresolved trajectory support.
  A hard block removes the launch from both calculations. A later
  opportunity can still be used.
* The [backward comparison](../../src/control/planner/window/risk.rs)
  keeps separate branches for single and multiple advances. It limits
  consecutive repeats by the remaining fall horizon and the 70 ms pose
  freshness limit. It reserves the fitted 95th percentile interval for
  the distinct observation and charges the 99th percentile repeat time
  per duplicate. Expired probability mass is never renormalized away.
  An unspent shot reaching the fatal coast contributes unit loss once.
  The remaining loss comes from presses followed by a miss or a known
  fatal landing.

For a proposed advance based solely on a hypothetical skip, WAIT can
also win when every paired difference favors waiting and the nominal
advantage exceeds the motion allowance. The schema 12 timing overrides
remain disabled. A marginal or last-resort rescue keeps its original
reason when both rules agree. Reported ranges describe the tested timing,
trajectory and rescue assumptions. They are sensitivity bounds.

### Schema 13 transfer timing

The [ranker](../../src/control/planner/rank.rs) accepts a paired win
for an eligible rescue even when a later ordinary launch remains
plausible. A paired win for WAIT can defer a motion-supported launch.
The motion allowance, legal-action checks and positive contact support
still apply. When SHOT wins and an independent marginal or last-resort
rule applies, that rule keeps priority and supplies the reason.

Schema 12 snapshots retain their original timing checks for replay.
Compare the two policies on identical observation prefixes. After a
changed press, recorded hook motion cannot establish the outcome of
the alternative. Keep displaced catches visible in the strict audit.

### Schema 12 gap comparison

The two changes can be [replayed independently](workflow.md#schema-12-gap-comparison).
The fitted launch and attachment coefficients are unchanged from schema 11.

**P0, paired uncertainty.** For a measured fatal gap the
[comparison](../../src/control/planner/window/risk.rs) evaluates the
nominal delay and contact model plus four matched alternatives. Move
the launch height up or down by the 95th percentile of held-out maximum
endpoint error for the predicted pose. For each height, vary the
one-step response weight using both endpoints of the Wilson formula
with z = 1.96. Use the fitted probability as the center observation
and the number of measured automatic non-Rush transfers after a single
or multiple advance as the sample size. Preserve the fitted ratio of
late responses. This is a sensitivity analysis. The effective sample
size is a proxy for local timing support. The resulting ranges make
no statistical coverage guarantee for an individual shot.

For each variation, recompute contact geometry and the projected
continuation. Propagate the same variation through WAIT. The delay
policy chooses future actions by nominal loss using only observations
available at each decision. An expired branch has loss one. Report
the min and max loss for each action across the five calculations.
For the decision, subtract SHOT loss from WAIT loss **within each
variation**. All differences must exceed the existing motion allowance
to support firing. A negative difference beyond that allowance in
every variation supports deferral. The old geometric envelope remains
available in historical models and the forward-only ablation.

The [ranker](../../src/control/planner/rank.rs) preserves an existing
motion-supported launch. A proposed skip based only on extrapolation
can still be vetoed. A new early rescue requires a [closing window](../../src/control/planner/window/gap.rs).
Preserve a plausible next-tick closing transfer where the ordinary
swing fit supports the speed. Otherwise project to the earliest
distinct step reaching X ≤ 610, allowing the measured scroll residual
for pixel rounding. The opportunity is closing if that step reaches
the fall deadline or the projected face passes Y 425. These limits
come from the existing ordinary launch gate. A qualifying marginal
rescue retains its original rule and reason.

**P1, forward travel.** The [landing check](../../src/control/route.rs)
intersects the upcoming landing interval with X ≥ 287, the current
player reference, when scroll is positive. The far edge is unchanged.
An invalid center or margin, an unseen far edge, or mixed terrain still
prevents proof of a fatal gap. The change applies to the remaining
descent under assessment. It leaves other route projections unchanged.
Repeated frames and unsupported descent can still bypass this comparison.

### Schema 11 shot probabilities

The [predictor](../../src/physics/projectile/probability.rs) orders
`delay_probabilities` and `hit_given_delay` by one, two and three world
steps from the observation to the first outward position. A dropped
image can hide that position. `hit_probability` is the dot product of
these two arrays. `miss_probability` is its complement. The binary
`hit` uses a 50% threshold. The geometric `outer`, `inner`, `sampled`
and `unsupported` fields retain their separate meanings.

For a manual query set `manual` to true. The default is automatic.
`capture_offset_us` is capture minus observation time. `interval_us`
and `capture_interval_us` are successive differences of those respective
observation and capture clocks. `progress` and `previous_progress`
are the current and preceding counts of world steps, with 0 for a
repeat and 3 for the long tail. Supply only observations known before
dispatch. The ID, future hook, actual dispatch time, release, contact
and game result never enter the prediction.

The [fit](../../src/calibration/shots.rs) estimates the chance of a
one-step response by regularized logistic regression. It uses input mode,
shot type, Rush, scroll speed centered at 800 px/s in 200 px/s units,
current and previous progress, capture offset limited to one tick and
the difference of the two clock intervals capped at three ticks each.
Speed is limited to two scaled units in either direction. Delay three
is rare. Split the remaining mass by measured late-response counts for
each mode and shot type with half a count per bucket. Missing clocks,
speed or current progress use the corresponding full three-bucket prior.

The contact fit uses the signed distance to the swept outer rectangle
in 10 px units, the side of closest approach, shot type, and a term for
grapples that reach the lamp within two steps. An ordinary transfer also
uses the distance outside the calibrated launch heights and the projected
height at the lamp's X relative to the inner region. Scale vertical errors
by the measured pose error with a one-pixel floor. Weight the high side
by travel beyond four outward steps to account for long high passes.
These scales control regularization. They do not gate the trigger.
Both fits use a unit ridge on slopes and a free intercept. A measured
delay selects one path during contact fitting. For missing delays the
likelihood sums over all three responses with the predicted delay weights.
Each confirmed outcome contributes once.

On a measured fatal gap the [planner](../../src/control/planner/window/risk.rs)
uses the same conditional probabilities, shortened by the remaining
fall time. A miss or a catch with a known fatal continuation gives no
survival credit. The old attachment mean is already accounted for in the
new hit probability. Geometric bounds expand to contain the nominal
estimate. WAIT uses separate observed response frequencies after single
and multiple advances since future timestamps are unknown. Existing
overlap rules and independent release and latch checks still apply.

### Schema 10 launch geometry

The [launch fitter](../../src/calibration/fit/launch.rs) uses every
session in the specified manifest. Other calibration components retain
their original splits. A logged transfer labels an accepted down edge
offline even when a replay controller would have waited. Neither the
edge nor the recorded action enters the controller. Measurements come
from the current detector. The fit includes unsuccessful launches with
usable outbound motion and excludes interruptions, hidden initial
centers and ambiguous timing.

The [trajectory model](../../src/physics/launch.rs) gives each usable
launch one vote. It fits the initial vertical offset from the face and
the rise per world tick between the first and last observed outward
centers. The inputs are the pose at the proposed press, the face-to-foot
distance, the recent descent rate and a one- or two-tick response. A
delay moves the pose to the proposed press. The response moves the
target further while the regression accounts for the corresponding
height change. A third tick uses the late estimate with no core credit.

The 78 attempts through live-42 supplied 2,113 non-Rush transfers.
The 2,096 visible faces spanned Y 293–428. The 1,533 identified paths
started at Y 259–389. The first-observation bounds come from direct
measurements, including re-detected hooks absent in older exports.
Separate fits omit one session at a time. For each launch take the
larger absolute vertical error at its two measured endpoints. Within
each face-height tertile, the 95th percentile of those errors extends
marginal support only. These measurements concern trajectory accuracy.
They cannot establish where a catch would occur on a different launch.

The [gap planner](../../src/control/planner/window/gap.rs) uses the
new estimates for the SHOT and WAIT risks. It retains the historical
geometry for the rescue rules used on overlapping estimates. Expanding
those rules would count some speculative later shots as alternatives
to known successful presses. The [replay workflow](workflow.md#schema-10-launch-geometry)
checks both the changed forecasts and the resulting actions.

### Schema 9 transfer risk

The [gap planner](../../src/control/planner/window/gap.rs) offers a
comparison only with a measured fatal gap, a distinct descending pose
and a single associated lamp. It keeps the existing focus, spacing,
one-shot and release rules. Earlier schemas retain their original
timing comparison, including the eight-percentage-point preference.

The [fitter](../../src/calibration/fit/transfer.rs) counts one response
per identifiable non-Rush transfer, including unconfirmed shots. For each
of two outbound measurements, divide lamp displacement by the scroll
step and subtract projectile displacement from its launch X in hook
steps. The two rounded differences must agree. Use the fitted residual
limits and reject half-step ambiguity. A hidden launch position, a
duplicate or an interrupted flight cannot supply an extra vote. A
Jeffreys half-count keeps each of the three supported lags possible.
The fit report gives the counts and exclusions. The older elapsed-time
distribution remains available for the historical comparisons.

The [risk calculation](../../src/control/planner/window/risk.rs)
accounts for misses and fatal continuations on the same response weights.
For this gap a miss costs one. A projected catch followed by a measured
fatal landing also costs one. When later terrain is unknown, the
comparison ends at escape from this gap and records the unsupported
continuation separately. No forecast confirms a catch.

| Loss estimate | Contact evidence credited with survival |
| --- | --- |
| Nominal | A swept inner crossing weighted by the pooled transfer attachment mean |
| Conservative | A sampled inner crossing weighted by the lower attachment estimate |
| Optimistic | An outer crossing weighted by the upper attachment estimate. A rejected launch outside the fitted pose range remains unresolved. |

These are sensitivity estimates. The attachment sample reflects the
earlier policy's shot selection and provides little information on misses.
The estimates cannot establish survival probabilities at a particular angle.

For WAIT, work backward over the same remaining fall time. At each
future observation compare firing with waiting again. The distribution
of the next distinct advance depends on whether the last advance was one
step or several. Repeats condition on the next usable observation.
Branches beyond the horizon end on the fatal coast. Each decision sees
the mixture of all launch lags. Only the current action can be dispatched.

Separated loss intervals take precedence, with the existing measurement
allowance expressed as a fraction of one relative projectile step.
An early launch based solely on projecting a second tick after two
compressed single advances also competes on nominal and conservative
contact. WAIT must improve both estimates beyond the allowance. SHOT
must improve the nominal estimate without materially worsening the
conservative one. On overlap retain the ordinary launch or rescue
comparison. See the [loss tests](../../tests/unit/control/transfer_risk.rs)
and [matched and independent replays](../../tests/unit/control/risk_replay.rs).

### Motion, hazards and rewards

- The original [swing fit](../../src/physics/reference.rs) covers
  584–977 px/s. The [high-speed correction](../../src/physics/fast.rs)
  requires measured support at its own launch speed, hook position and
  release schedule. [Reviewed trajectories](../../src/calibration/swing_labels.csv)
  that reach a floor can constrain that model. A transfer interrupts the
  flight and censors its landing.
- CUDA [pose](../../kernels/pose.cuh), [object](../../kernels/scene.cuh)
  and [HUD](../../kernels/hud.cuh) decisions use fixed masks, component
  bounds and color channels. They are detector rules. Keep the independent
  [scene review](../../src/calibration/hazard_scenes.csv) separate from
  the [damage-selected windows](../../src/calibration/hazard_labels.csv).
  Positive contact timing alone cannot measure general detector recall.
- The ordinary [route utility](../../src/control/planner/world.rs)
  values gold at two silver units. Its 18-unit hit penalty and the values
  of a shield, magnet and fragment are search preferences. The score
  counter uses 50 points per gold and five per silver, a ten-to-one ratio.
  Test a primary objective change against matched actions before adoption.
  Track each pickup once and each hit against the shield and damage
  interval. Keep score, HP use and survival separate in the comparison.
  A historical replay loses factual outcome attribution after a changed
  input.

## Schema 8 continuity

The [released-flight observer](../../src/control/flight/visibility.rs)
reuses the measured swing time error, directional marker spread and
speed, and the existing 80 ms trace limit. Repeats spend time without
renewing the marker. An uncertain jump preserves the original press time.
Its longest interval of unseen post-tap motion limits which broader
grapple ranges can be used after the pose returns.

The [late-lamp check](../../src/control/blink.rs) inherits the 220 ms
blind approach limit and four-pixel step tolerance. It requires positive
motion and two matching lamp samples before a jump. The [paired
study](workflow.md#schema-8-flight-visibility-study) tests both changes.

## Reviewing a change

1. Update the tab-separated catalog with the consumer name, units,
   source, support, constraint, failure mode and regression path.
2. Generate a **candidate** fingerprint file for review. The command
   leaves the tracked review intact.

   ```powershell
   cargo test --release --locked --lib calibration::inventory::tests::export_review_candidate -- --ignored --exact
   git diff --no-index -- src/calibration/expression_review.tsv target/inventory-hashes.tsv
   ```

3. Review the code diff and test evidence for each changed consumer.
   The [scanner](../../src/calibration/inventory.rs) groups ordered
   tokens by file and consumer. It includes multiline conditions and
   categorical operands, ignores formatting and cannot infer intent.
   Same-named methods in one file share a review. A changed hash alone
   gives no evidence of improvement.
4. After reviewing each change, replace the approved file and rerun
   the [inventory tests](../../tests/unit/calibration/inventory.rs).

   ```powershell
   Copy-Item -LiteralPath target/inventory-hashes.tsv -Destination src/calibration/expression_review.tsv
   cargo test --release --locked --lib calibration::inventory
   ```

5. Refit and inspect `inventory.tsv` and `inventory-hashes.tsv`.
   Repeat the [matched comparison](workflow.md#compare-and-reproduce)
   and review divergent presses, releases, deadlines and stops.
