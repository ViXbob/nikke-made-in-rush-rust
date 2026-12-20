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
initial height table interpolates between seven face-height knots. The
shoe adjustment caps the discrepancy at 16 px and applies one quarter of
it because shoes move during rotation. The straight segment ends after
at most seven ticks to exclude the snap onto a lamp.

The historical inner rectangle spans X −55 to 0 and Y −85 to −18 px
relative to the lamp. The outer rectangle spans X −73 to 18 and Y −100
to 32 px. These [empirical bounds](../phase-5.5/transfers.md) include hook
extent. A swept crossing between ticks is marginal. Core support needs
an actual simulated tick in the inner rectangle, face Y 311–413 and a
first outward center in the measured Y 260–375 band. A measured vertical
error may broaden marginal support. Neither a projected hit nor a
classifier score can establish an attachment. The
[contact labels](../../src/calibration/contact_labels.csv),
[shot outcomes](../../src/calibration/attachment_labels.csv) and
[lamp labels](../../src/calibration/lamp_labels.csv) measure different
questions and must retain their separate denominators.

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
