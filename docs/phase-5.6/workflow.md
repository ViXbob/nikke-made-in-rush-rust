# Phase 5.6 calibration and batch replay

Phase 5.6 is an **opt-in** calibration and control experiment. A normal
invocation still runs Phase 5. The [checkpoint design and status](design-and-status.md)
maps the implementation to the [long-term design](README.md). This guide
shows how to verify it offline. The [live results](../play/results.md#phase-56-training-results)
cover the first three batches with learning enabled.

## Choose a policy

| Option | Proposal sent to the existing gate | State learned from earlier frames | State carried across attempts |
| --- | --- | --- | --- |
| `--phase55` | Phase 5.5 | Existing motion and belief filters | None |
| `--phase56 frozen` | Calibrated policy | Existing filters with frozen calibration | None |
| `--phase56 online` | Calibrated policy | Decaying cadence counts, scroll residuals and marker alignment | None |
| `--phase56 batch` | Calibrated policy | Same as online | Validated cadence, scroll error and healing marker offset updates |
| `--phase56 shadow` | Phase 5.5 | An independent candidate estimates and logs its own actions | Candidate calibration only |

For an individual replay, `batch` and `shadow` start from the supplied
snapshot, or from the [built-in profile](../../src/model/default.json).
An isolated replay cannot infer previous attempts. Use a journal to
check the sequence. Modes are mutually exclusive with `--phase55`.
`--model` accepts a data file and requires a Phase 5.6 mode.

## Prepare the corpus and fit

Use the [Windows build environment](../../README.md#build-on-windows).
All commands below run offline. Choose new paths for each import, fit
and evaluation. Keep the generated files in the ignored `recordings/`
tree. A fresh checkout needs the original full archives and logs.

```powershell
cargo build --release --locked
$rush = '.\target\release\rush.exe'
$manifest = 'recordings\phase56\corpus-40.json'
$version = 'recordings\models\phase56-v9'
& $rush import-auto --through 40 --workers 5 --output $manifest
& $rush calibrate-auto --manifest $manifest --train-through 29 --output $version
```

The [importer](../../src/calibration/corpus.rs) checks session order and
attempt counts. Each attempt needs `frames.rush`, `frames.csv` and a
corresponding `runs.csv` row. Keep the session-level `detector.id` for
live-37 and newer sessions. The fixed corpus contains 44 live-23 through
live-32 attempts. Live-33 through live-38 add nineteen CLI checks for a total
of 63 attempts and 564,262 frames. Live-39 adds two separate tests
and 18,628 frames. Check live-40 separately with one attempt and
4,221 frames. The full import totals 66 attempts and 587,111 frames.
The importer checks the known number of attempts through live-40. For later sessions it uses the number of rows in `runs.csv`.
An unverified score stays missing and cannot authorize a model update.

Import reads the original archive metadata with `Replay`, checks both
clocks, original focus, frame order, end of file and overflow, then
checks HUD fields and object counts for comparable detector versions.
It records BLAKE3 digests for the archives, logs and normalized scenes.
Missing or invalid scene caches trigger CUDA detection. Add `--fresh`
to force a full pixel decode and detection on every archive.
By default one worker reads the attempts. Set `--workers` from 1 to 5
to process independent archives concurrently. The importer restores
chronological order before writing the manifest.

### Detector migration

Schema 6 uses one hook search across the playfield, improves the narrow
result digit and removes the redundant pair of coin outputs. The native
and Rust scene layout is 3,132 bytes. A cached frame uses 76 bytes plus
24 bytes per object. Never reinterpret old buffers. Run a fresh import
after upgrading and regenerate the calibration report and journal.
An old manifest fails the pipeline check. Original RUSH0003 recordings,
CSV logs, result labels and saved model snapshots remain unchanged.

The [offline comparison](../FIXTURES.md#scene-cache) pairs the recorded
detector with the revised measurements for each reviewed attempt.
Sessions through live-36 used the first counter reader and live-37 and
live-38 used its revision. The latter two sessions require identical
coin readings. A blank card total can be recovered only on the same
unarmed fade after a verified restart at that score. The six reviewed
frames belong to the 483,215 and 265,130 cards.

A saved profile from schemas 1–3 or 4–5 must have a compatible detector
identity. Running it with the new measurements compares policies on the
same inputs. Reproducing a saved batch checks the decision digest, event
summary and model updates. For a byte-exact reproduction of the original
object exports, use the original build and its detector in a separate
workspace. New hook boxes change those exports, even when the decisions
are identical. For example, the live-38 checkpoint is `4737092`.

Later passes check archive metadata, the detector pipeline, the CSV
and normalized scene digests. Reimport if a file could have changed
while preserving its metadata or if the GPU environment changes. The
[cache](../FIXTURES.md#scene-cache) excludes controller state and model
parameters. The importer separates actual gate edges and cleanup from
controller observations. Recorded actions never drive a policy.

| Fit output | Contents |
| --- | --- |
| `model.json` | Version, detector compatibility, supported ranges, timing priors, calibrated coefficients and evidence counts |
| `report.json` | Source manifest, split membership, labels, score checks, units, validation coverage and invocation |
| `events.csv` | Clocks, event anchors, gate times, observable outcomes and censoring. Join to the source frame and object logs to inspect each window. |
| `inventory.tsv` | Source expressions with [reviewed consumer classifications](numeric-rules.md), units, evidence, constraints and regression checks. |

In `report.json`, `coin_readings` compares recorded counts against
the current GPU readings per attempt. Each counter reports differences on
readable observations, blanks in each stream, changes in visibility and
decreases between consecutive readable values.
An unreadable sample breaks continuity. A decrease signals a possible
reading error. Use independently read pixels and the final card check in
`score_validation` to verify values. The [live-36 review](design-and-status.md#live-36-follow-up)
includes the image-level controls.

The [fitter](../../src/calibration/fit.rs) uses earlier whole sessions
through live-29 for the default fit. Live-30 tunes cadence decay and
prior strength. Live-31 and live-32 check subsequent attempts. Live-33
through live-40 are inspected regression sets. These are retrospective
checks. A prospective test requires new, untouched attempts.

The [25 reviewed high-speed labels](../../src/calibration/landings.csv)
identify actual floor contacts, including the frame ranges for visual
review. The short-range model uses descending feet, measured motion and
the worst residual per landing. It widens the interval when a longer
forecast disagrees. It cannot create a floor or infer a latch.

### Version 3 motion review

The [full swing fit](../PHYSICS.md#full-high-speed-swings-in-phase-56)
adds 18 visually reviewed landings. Inspect `motion.flights` in
`report.json` for the speed, hook X, release and landing times, and
the error pair in seconds and pixels. A missing pair denotes abstention.
`motion.sessions` groups support, coverage and errors by whole session.
The short descent fit still uses the original labels.

For [attachment outcomes](../../src/calibration/attachment_labels.csv),
the review starts with 3,907 dispatched shots classified in the original
through-live-35 fit. The review includes all 16 without controller
confirmation. Within each session and action type, the remaining
shots were ordered by attempt and frame, divided into thirds and sampled
at each midpoint. This adds 78 shots. The image review covers offsets
1, 4, 7, 10, 13 and 16 after dispatch in the full archives. Check the
hook's motion relative to the lamp, Ade's swing and the actual release
edge. A rope that persists only after an early release is ambiguous.
A scene change before contact interrupts the observation.

The review found 79 visible attachments, three misses, six ambiguous
outcomes and six interruptions. On the 82 definite labels, the reference
controller supplied one missed confirmation and no false confirmations.
The reference grouping influenced sampling, so these are review counts.
The rare misses cannot support a detailed model by launch angle or pose.

The [fitter](../../src/calibration/motion.rs) estimates a pooled prior
for each shot type using training sessions only. Each midpoint represents
one third of its stratum. Each individually reviewed unconfirmed shot
has unit weight. Interrupted shots are excluded. The estimate uses
Jeffreys smoothing with the effective sample size from the weights.
The lower and upper bounds use the Wilson formula with ambiguous shots
treated as failures and successes respectively. They describe uncertainty
for the historical firing policy. Shot selection and correlation within
runs can still bias them. These priors cannot establish contact or
provide an observed outcome for an unfired shot.

The [lamp controls](../../src/calibration/lamp_labels.csv) include
separate outgoing and incoming lamps and coin formations that trigger
competing boxes. Inspect `motion.lamp_checks` for the expected outgoing
center and the selected measurement. The [projectile tracker](../../src/control/belief.rs)
can retain a jointly observed lamp and outbound hook through a brief
missing observation. A new high hook requires a unique lamp consistent
with measured travel and projectile motion. A missing hook clears the
settlement sequence. Schema 6 estimates vertical travel and its spread
from the same set of measured transfer legs. The initial grapple has a
steeper angle. Pooling its legs into the transfer model would make the
forecast depend on the proportion of each type of shot. The [motion tests](../../tests/unit/control/belief.rs)
exercise competing targets, repeats, missing measurements and clutter.

### Version 3 hazard and contact review

The [scene label file](../../src/calibration/hazard_scenes.csv) records
the center frame and three visual labels at offsets −5, 0 and +5.
The symbols `-`, `l`, `r` and `o` denote clear, laser, rabbit and
low obstacle. `b` means laser and obstacle together. `d`, `t` and `x`
denote a double low obstacle, triple low obstacle and triple rabbit.
`?` excludes an obscured sample from both classes.

In `report.json`, `hazards.review.uniform` and `directed` separate sampled
scenes from selected contacts. They report true positives, misses, false
positives and true negatives in that order for laser and obstacle presence.
An ID break means two visible samples had no common track ID. It can
include a missing detection. `entries` measures delay from the first
labeled positive sample after a labeled negative. The onset itself is
interval-censored. `contact_counts` adds an unmeasurable bin for missing
shoes or hazard geometry. See [the results](design-and-status.md#hazards-and-rewards).

### Version 2 observations

The [motion labels](../../src/calibration/contact_labels.csv) pair two
outbound frames with two settled frames from each of 20 visually
reviewed transfers. Only 14 earlier pairs per class enter the default
fit. The smoothed contact score estimates which motion pattern was
observed. It cannot predict the success probability of an unfired shot.
The [hazard labels](../../src/calibration/hazard_labels.csv) include
approach, proximity and damage frames. The fitter checks hazard presence
on the approach and obtains negative controls from the other scenes.
The sample is deliberately enriched for contact. Counts describe this
review set and do not establish general CUDA recall.

During an outbound shot the controller uses measured lamp displacement
and fitted step errors to assess motion after a duplicate. A healing
pickup can briefly obscure a released trajectory. Coasting preserves
that trajectory only while measured evidence remains recent. A new
shot still requires a current lamp and a measured descent.

The planner checks short-range descent support whenever current speed
leaves the full fit's operating range. Disagreement widens the landing
interval. An unsupported forecast is logged as `unsupported-speed`.
The shared ranking can advance a laser transfer, defer an unsupported
early shot or select one last gap rescue. A strict winner commits only
the current action. Later control always depends on a new observation.

## Schema 7 calibration and sensitivity

The [recovery fitter](../../src/calibration/fit/recovery.rs) emits
separate events for raw CUDA candidates, the historical controller's
selection, associated candidates, outward travel, settling and latch.
The first association uses measured motion and independently reviewed
geometry. Subsequent images used as evidence for a label are confined to
offline fitting. Missing or interrupted measurements remain unobserved.

Use `report.json` to distinguish dispatch-to-observation response
statistics from `decision_clock_us`. Only the latter clock sets the
controller's shot-age quantiles. The visibility coverage tables report
the actual denominators for healing and clear observations separately.
The [geometry sample](../../src/calibration/fit/hook_geometry.csv)
contains measured pigment interiors plus clipped controls. The detector,
ABI and scene cache are unchanged. Profiles through schema 7 keep their
prior interpretation when loaded. Refit the model from a complete import.

The following optional tests fork only causal state. Use new filenames
under `recordings/`. With no study manifest, the routine suite runs
the synthetic boundary cases instead.

```powershell
$env:RUSH_STRESS_MANIFEST = $manifest
$env:RUSH_STRESS_MODEL = "$version\model.json"
$env:RUSH_STRESS_OUTPUT = 'recordings\phase56\masked-v8.csv'
$env:RUSH_LAUNCH_OUTPUT = 'recordings\phase56\launch-v8.csv'
try {
    cargo test --release --locked --lib -- --ignored --nocapture control::visibility::pose_loss_and_timing_study control::planner::launch::launch_sensitivity
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST, Env:RUSH_STRESS_MODEL, Env:RUSH_STRESS_OUTPUT, Env:RUSH_LAUNCH_OUTPUT
}
```

[Pose masking](../../tests/unit/control/visibility.rs) removes face and
feet on already dispatched shots. It tests one or three observations,
hook X ±1 px, both clocks ±1 ms, target loss and contradictions. A
positive-HP copy isolates contact geometry in the live-36 zero-HP
example. The original gauge still triggers key-up.
[Launch sensitivity](../../tests/unit/control/launch.rs) measures changes
to a proposed press after perturbing the lamp, face, timing, preceding
image or missing observation. A changed action is a sensitivity flag.
It cannot establish a missed catch on the alternative trajectory.

### Schema 8 flight visibility study

Use the complete import and the schema 7 starting snapshot. The
[lifecycle test](../../tests/unit/control/lifecycle.rs) runs two
independent online controllers. It clones their states at corresponding
phase boundaries and masks the pose, the marker or the target. It also
tests a repeated image. Each fork stops at the first proposed press,
a landing, a safety stop or the end of the window. A missing reset
means that identity was retained to that point. Some trials end before
the requested number of masked frames. Only windows with a matching
initial state are included in the paired counts.

```powershell
$env:RUSH_STRESS_MANIFEST = $manifest
$env:RUSH_LIFECYCLE_BASELINE = 'recordings\live-40\run-01\snapshot.json'
$env:RUSH_LIFECYCLE_OUTPUT = 'recordings\phase56\lifecycle-v8.csv'
try {
    cargo test --release --locked --lib -- --ignored --nocapture control::lifecycle::mask_visibility control::blink::tests::blink_after_an_unchanged_healing_and_laser_prefix
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST, Env:RUSH_LIFECYCLE_BASELINE, Env:RUSH_LIFECYCLE_OUTPUT
}
```

The [blink test](../../tests/unit/control/blink.rs) preserves the
original no-transfer policy through 4176 to isolate the later gap.
During the full replay the first different action is the transfer at
4076. No alternate physical outcome is known beyond that frame.

## Schema 14 WAIT risk

Use the same verified manifest and a pinned schema 13 profile as the
incumbent. Repeat with schema 12 to identify older timing differences.
The strict audit includes checks against historical presses. Inspect
the differences relative to the chosen incumbent separately. The
journal can be verified even if a historical check fails.

```powershell
& $rush evaluate-model --manifest "$dir\history.json" --model src\model\default.json --incumbent "$dir\schema13.json" --output "$dir\wait" --strict
& $rush replay-batch --manifest "$dir\history.json" --journal "$dir\wait\journal.json"
$env:RUSH_STRESS_MANIFEST = "$dir\history.json"
try {
    cargo test --release --locked --lib control::planner::window::gap::tests::wait_projection -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST
}
```

The focused check captures the pre-press forecast at live-34 run 3
frame 10285 and live-38 run 3 frame 10989. The trace lists projected
world steps, advance class (0 for single, 1 for multiple), opportunity,
SHOT loss and bounds, WAIT loss and bounds, and unspent mass. It then
checks the actual hold through confirmation. A later HOLD has no new
comparison. Date the projections by distinct advances and keep them
separate from decisions on the recorded frames.

## Schema 12 gap comparison

Use the manifest, geometry profile, shot labels and release binary
described under [shot probabilities](#schema-11-shot-probabilities).
Use a fresh output directory. The four fits share the same observations.
`legacy` reproduces schema 11. `paired` enables P0, `forward` enables P1
and `both` is the default. Current fits with a gap policy use
[schema 14](numeric-rules.md#schema-14-wait-risk). For the original
[schema 12 comparison](numeric-rules.md#schema-12-gap-comparison), use
the archived schema 12 profiles in place of the three new fits.

```powershell
foreach ($variant in 'legacy','paired','forward','both') {
    & $rush calibrate-shots "$shots\labels.jsonl" --base "$dir\geometry\model.json" --gap-policy $variant --output "$dir\$variant.json"
}
$env:RUSH_STRESS_MANIFEST = "$dir\history.json"
$env:RUSH_RISK_BASELINE = "$dir\legacy.json"
try {
    foreach ($variant in 'paired','forward','both') {
        $env:RUSH_STRESS_MODEL = "$dir\$variant.json"
        $env:RUSH_RISK_OUTPUT = "$dir\$variant.csv"
        & $rush evaluate-model --manifest $env:RUSH_STRESS_MANIFEST --model $env:RUSH_STRESS_MODEL --incumbent $env:RUSH_RISK_BASELINE --output "$dir\$variant" --strict
        & $rush replay-batch --manifest $env:RUSH_STRESS_MANIFEST --journal "$dir\$variant\journal.json"
        cargo test --release --locked --lib control::risk_replay::paired_transfers -- --ignored --exact
    }
    cargo test --release --locked --lib control::risk_replay::late_gap_decisions -- --ignored --exact
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST, Env:RUSH_STRESS_MODEL, Env:RUSH_RISK_BASELINE, Env:RUSH_RISK_OUTPUT
}
```

Inspect live-42 run 4 frames 10168–10173, run 7 frames 11585–11590
and run 10 frames 10006–10011. The paired CSV forks the reference
controller immediately before each observation. It reports the
candidate's fatal probabilities and ranges given that history.
`independent_action` comes from the candidate run starting at frame
zero. After a new press, that controller holds the key while the
paired rows continue to ask what would happen if the shot were still
available. Rows with `unified=false` contain fallback values. Original
footage cannot confirm a catch after a changed press.

## Schema 11 shot probabilities

Start with the [schema 10 geometry](#schema-10-launch-geometry) and a
local file of adjudicated shot attempts. Each line of `labels.jsonl`
wraps one [prediction input](numeric-rules.md#offline-shot-validation)
under `shot` with three additional fields. `session` identifies the whole
recording group, `lag` is 1 through 3 or null and `hit` is true, false
or null. `queries.jsonl` contains just the nested input for each attempt.
Keep labels separate from pre-press features.

For each measured lag require two distinct outward hook positions with
simultaneous lamp motion during the hold. Subtract the hook slot inferred
from X from the elapsed world steps inferred from lamp travel. Both
samples must identify the same delay. Use confirmed held attachments
and observed misses only for the contact labels. Mark interrupted shots,
contact first seen after release and missing launch evidence as null.
Keep targetless shots in validation. They have deterministic predictions
and supply no fitted trajectory.

The fit uses live-23 through live-40 and manual-01 through manual-04.
It excludes live-41, live-42, manual-05 and flagged sessions. The
underlying geometry already used live-41 and live-42. These are
retrospective checks of the probability layer. The [numeric rules](numeric-rules.md#schema-11-shot-probabilities)
describe its inputs and how the planner uses them.

```powershell
$shots = 'recordings\projectile-validation-221949\probabilities'
& $rush calibrate-shots "$shots\labels.jsonl" --base "$dir\geometry\model.json" --output "$dir\probabilities.json"
& $rush predict-shots "$shots\queries.jsonl" --model "$dir\probabilities.json" --output "$dir\predictions.jsonl"
& $rush evaluate-model --manifest "$dir\history.json" --model "$dir\probabilities.json" --incumbent "$dir\geometry\model.json" --output "$dir\shot-comparison" --strict --ablations
& $rush replay-batch --manifest "$dir\history.json" --journal "$dir\shot-comparison\journal.json"
```

Compare delay distributions with the sum of squared errors over the
three classes. Compare hit probabilities with binary Brier scores on
visible targets. Report both directions of classification error and
keep manually recorded shots and flagged sessions identifiable.

## Schema 10 launch geometry

Use a fresh local directory and a release build. The first fit produces
the schema 9 reference. The second adds the [launch fit](numeric-rules.md#schema-10-launch-geometry)
over the full manifest and includes those sources in the training ID.
The `train_through` field applies to the original calibration components.
The launch fit records its own last session, attempts and sample count.

```powershell
$dir = 'recordings\phase56\launch-review'
New-Item -ItemType Directory -Path $dir
$rush = '.\target\release\rush.exe'
& $rush import-auto --through 42 --workers 5 --output "$dir\history.json"
& $rush calibrate-auto --manifest "$dir\history.json" --train-through 29 --output "$dir\reference"
& $rush calibrate-auto --manifest "$dir\history.json" --train-through 29 --launch-geometry --output "$dir\geometry"
& $rush evaluate-model --manifest "$dir\history.json" --model "$dir\geometry\model.json" --incumbent "$dir\reference\model.json" --output "$dir\comparison" --strict --ablations
& $rush replay-batch --manifest "$dir\history.json" --journal "$dir\comparison\journal.json"
$env:RUSH_STRESS_MANIFEST = "$dir\history.json"
$env:RUSH_STRESS_MODEL = "$dir\geometry\model.json"
$env:RUSH_RISK_BASELINE = "$dir\reference\model.json"
$env:RUSH_RISK_OUTPUT = "$dir\paired.csv"
try {
    cargo test --release --locked --lib control::risk_replay::paired_transfers -- --ignored --exact
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST, Env:RUSH_STRESS_MODEL, Env:RUSH_RISK_BASELINE, Env:RUSH_RISK_OUTPUT
}
```

Inspect `geometry/launch.csv` for measured endpoints, the reference
projection under local linear descent, the prediction with that session
excluded and the full fit. The split measures prediction errors for
observed shots only. Check the paired alternatives at live-42 run 4
frame 10168, run 7 frame 11585 and run 10 frame 10006. Also inspect
the full independent traces for earlier changes on the same lamp.

## Schema 9 transfer checks

Use a fresh local output directory. The original schema 8 snapshot
from the first live-41 attempt is the reference. The two live-41 runs
and ten live-42 runs bring the comparison to 78 attempts and 726,360
frames. These are inspected regressions. Keep the historical 47-attempt
Phase 5.5 comparison separate.

```powershell
$dir = 'recordings\phase56\transfer-review'
New-Item -ItemType Directory -Path $dir
$rush = '.\target\release\rush.exe'
& $rush import-auto --through 42 --workers 5 --output "$dir\history.json"
& $rush calibrate-auto --manifest "$dir\history.json" --train-through 29 --output "$dir\fit"
& $rush evaluate-model --manifest "$dir\history.json" --model "$dir\fit\model.json" --incumbent recordings\live-41\run-01\snapshot.json --output "$dir\comparison" --strict --ablations
& $rush replay-batch --manifest "$dir\history.json" --journal "$dir\comparison\journal.json"
$env:RUSH_STRESS_MANIFEST = "$dir\history.json"
$env:RUSH_STRESS_MODEL = "$dir\fit\model.json"
$env:RUSH_RISK_OUTPUT = "$dir\paired.csv"
try {
    cargo test --release --locked --lib control::risk_replay::paired_transfers -- --ignored --exact
} finally {
    Remove-Item Env:RUSH_STRESS_MANIFEST, Env:RUSH_STRESS_MODEL, Env:RUSH_RISK_OUTPUT
}
```

The [paired test](../../tests/unit/control/risk_replay.rs) evaluates the
candidate from the original controller state immediately before each
comparison. It also runs independently from frame zero on the protected
attempts. Both checks require waiting on the two high passes and preserving
the measured catches on neighboring lamps. The original images after a
changed launch cannot demonstrate a delayed catch.

## Compare and reproduce

```powershell
$out = 'recordings\phase56\comparison-v9'
$old = 'recordings\live-40\run-01\snapshot.json'
& $rush evaluate-model --manifest $manifest --model "$version\model.json" --incumbent $old --output $out --strict --ablations
& $rush replay-batch --manifest $manifest --journal "$out\journal.json"
& $rush replay-batch --manifest $manifest --journal "$out\journal.json" --session 33 --run 2
cargo test --release --locked -- --include-ignored --test-threads=10
```

The [evaluator](../../src/calibration/evaluate.rs) runs four fresh
controllers against the same images. It checks key balance and limits,
compares actions and records the first difference per run. Strict mode
fails on displaced or missing previously confirmed shots and changed
stationary stops. Review every changed sequence, including unconfirmed
presses. A test pass cannot demonstrate what the game would have done
after different input.

`--ablations` adds three isolated carryover histories and the experimental
primary route objective. See [the carryover guide](carryover.md) for
the six calibrated modes, guard cases and separate sensitivity test.
`objective.json` and `objective-actions.csv` compare the experimental
route objective with online control on the same starting profile.
The experiment is scored independently of the strict acceptance checks.
A failed experimental objective cannot replace the active one.

By default the reference is Phase 5.5. For the original 47-attempt
comparison, pass a manifest imported through live-33 and omit
`--incumbent`. For all 66 attempts the command above compares each mode
to the same mode of the earlier model with independent batch histories.

A detector change also calls for a comparison with the **original**
executable on its own pixel measurements. For example, in live-36 run 2
the frozen schema 5 model vetoes its 5130 shot when given a newly
visible projectile. The original executable fired at 5130. Compare
both references before attributing that difference to the new policy.

Matching modes also matters on live-34 run 3. Phase 5.5 proposes frame 7114 while the
verified live press at 7115 caught at 7123. Both comparisons keep the
same strict checks. The report saves the model identities in
`baseline.json`.

- `changes.csv` records divergent actions, original clocks and the
  incumbent's confirmation status. `events.csv` includes shots, releases,
  forecast coverage, uncertainty, the old recommendation and the final
  ranking. Live-33 includes every frame for detailed review.
- `metrics.json` separates `rush_releases`, `ending_releases`,
  `tap_pose_losses` and `confirmed_pose_losses`. An unconfirmed
  projectile interrupted by a transition counts toward `censored_shots`.
  The file also contains per-run counts, timing error, decision latency
  and update disposition. `groups.json` gives grouped results, approximate
  run-level uncertainty and session means. Lower multiclass Brier loss
  means better forecasts of the next visible progress class.
- `journal.json` contains starting snapshots, deterministic decision and
  event digests, block statistics, proposals, rejections and rollbacks.
  Chronological replay regenerates the updates in order. Selecting one
  attempt checks the recorded starting snapshot and decision trace.

### Inspect one attempt

```powershell
$run = 'recordings\live-33\run-02'
& $rush replay "$run\frames.rush" --phase56 shadow --focus-log "$run\frames.csv" --scene-cache recordings\.cache\live-scenes\live-33-run-02.zst --decisions recordings\shadow-33-02.csv --learning-log recordings\candidate-33-02.csv
```

The shadow decision file contains Phase 5.5 actions. The learning log
contains candidate actions and reasons, deadline, observed timing class,
forecast probabilities, repeat budget, motion and pose residuals, target
ranking and uncertainty. Join on the frame and both clocks. Use the
[review matrix](README.md#live-33-acceptance-matrix) to check neighboring
successes, ambiguity and failures. A preliminary rope contact stays
distinct from a visually verified catch.

## Batch behavior

The [play loop](../../src/session/play.rs) keeps the existing focus,
F12, watchdog, score, attempt and authorization checks. Each attempt has
its own fresh controller, gate and writer. Only an explicit Phase 5.6
mode creates a learner. The annotation worker records `learning.csv`
and groups up to 120 eligible timing observations per block. The
controller scores each prediction before the outcome updates its state.

A fully recorded attempt saves `snapshot.json`, `attempt.json` and
`update.json`. After the key is released and the workers finish, a
[batch learner](../../src/model/batch.rs) can propose a change from a
chronological prefix. It scores the candidate on the later observations
and checks development contexts independently. An uncertain or harmful
candidate leaves the next snapshot unchanged. Drift can restore the
offline prior. No attempt contributes twice, and a terminal attempt
cannot authorize a new run.

In version 2 the worker also retains bounded normalized scenes, focus
and both clocks in memory. [Between-run validation](../../src/model/validation.rs)
replays the actual online estimator after key-up. It compares cadence
Brier loss, scroll error quantile loss and absolute marker offset error.
The first half of the blocks proposes changes. The remaining blocks
score them. Each parameter needs at least four paired blocks and a
reduction in loss larger than the estimated uncertainty. The learner
filters the three parameter families separately and replays their combination.
The combined update must preserve the decision, stop, confirmation and
deadline trace on this attempt and the previous eligible attempt when
available. The player checks focus and cancellation between blocks.
Session logs contain the validation results. The in-memory observations
are reconstructed from the recordings during chronological replay.

### Reproduce a saved batch

Use the session directory to check the recorded starting snapshots,
decision digests, scores, final key state and model updates in order.
This check needs the original archives and logs. It sends no game input.

```powershell
.\target\release\rush.exe replay-batch --journal recordings\live-35
```

For live-35, expect three reproduced attempts. Run 1 changed the
scroll error estimate from 2.2641 to 2.2424 px. Run 2 kept that value
and run 3 ended the batch. See the [learning logs](../play/data.md#phase-56-learning-logs)
for the decision and validation fields. For a single attempt pass
its `snapshot.json` to [decision replay](../PLAY.md#phase-56-calibration-and-replay)
with the same mode. Readers check model schema, detector identity,
numeric bounds and distributions before control starts. A rejected
external model stops startup. Refit incompatible models instead of
editing the detector identity.

## Current limits

- The controller keeps the existing beam and calibrated flight curves.
  The shared shot comparison can overrule the incumbent on supported
  decisions. Overlapping or unsupported alternatives retain the incumbent
  as a tie-break. The attachment interval only describes the historical
  firing policy within each shot type.
- The fitted payout ratio, HP reserve, passive drain, observed pickup
  heights and estimated hazard margins break ties after the established
  route and immediate-launch priorities. Replacing the main route
  utility outright displaced confirmed presses. Magnet and Rush yields
  are observational proxies. They do not measure causal item value.
- Only validated estimator parameters can carry into another attempt. There is
  no automatic promotion of a learned profile or persistent privileged
  process. Online learning and batch learning are separate opt-ins.
- Offline timings exclude Windows capture and dispatch. In live-35 the
  armed processing p99 was 2.798 ms with full recording. Schema 3
  corrects the [release at 10986](../play/results.md#live-35-healing-release)
  on replay. Its effect on a new attempt is unknown.
  The three live attempts cannot isolate the effect of the model update
  on the score.

## Version 2 checkpoint

The version 2 profile (`427953cde`) was refitted from the complete
manifest through live-35. Keeping training through live-29 and
development on live-30 reproduced the embedded profile byte for byte.
The strict comparison against the initial live-34 model (`08fab975e`)
covered 53 attempts, 464,064 observations and 8,354,110 detections.
Chronological replay reproduced all 53 attempts.

Each of frozen, online and batch mode changed 42 action rows compared
with its own earlier version. The two displaced presses were unconfirmed
laser decisions moved one observation earlier. No confirmed press or
subsequent confirmation was lost and no stationary stop changed.

| Attempt | First change | Changed rows in batch mode | What to review |
| --- | ---: | ---: | --- |
| Live-26 run 5 | 4372 | 6 | Additional closing transfer over a shielded laser |
| Live-34 run 1 | 3983 | 23 | Earlier laser responses and the retained hook at 7060 |
| Live-34 run 2 | 7599 | 5 | Transfer after a healing marker restored height evidence |
| Live-34 run 3 | 10582 | 8 | Last opportunity identified by short descent |

The [live-35 batch](../play/results.md#phase-56-training-results) has no
changed action rows in this comparison. Both versions reproduce the
early healing release. Use that incident as a recovery case even though
the comparison passes. The original 47-attempt comparison with Phase 5.5
also retained all 3,387 confirmed shots and all stationary stops.

## Version 1 retrospective results

The first [strict comparison](../../recordings/phase56/final/report.md)
covered 404,661 observations in 47 attempts. All 3,387 shots with a
Phase 5.5 confirmation retained their press and a subsequent confirmation.
All 47 stationary stops and final key states matched. In live-33, shadow
mode reproduced the incumbent's decision CSVs byte for byte.

| Forecast model | Live-31 and live-32 | Live-33 |
| --- | ---: | ---: |
| Phase 5.5 | 0.203135 | 0.146422 |
| Frozen Phase 5.6 | 0.250769 | 0.171613 |
| Online Phase 5.6 | 0.192977 | 0.138451 |
| Batch Phase 5.6 | 0.192963 | 0.138455 |

Each column gives mean multiclass Brier loss over eligible next-step
forecasts. The later sessions favor within-attempt adaptation over
the frozen profile. Carrying evidence between attempts added little.
The incremental effect changed sign on live-33. Keep the modes separate
for future evaluation. The three Phase 5.6 variants chose the same
actions on these recordings, despite different probability estimates.

The score fit recovered 100 points per metre, 50 per gold coin and 5
per silver coin. It matched 45 of 46 available verified scores using
the final readable counters. Live-27 run 2 differed by 100 points.
The [fit report](../../recordings/models/phase56/report.json) retains
that residual and the original split assignments.
