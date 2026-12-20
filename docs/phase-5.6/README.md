# Phase 5.6 · Data-driven calibration and learning across attempts

**Start with [schema 14 WAIT risk](numeric-rules.md#schema-14-wait-risk)**
and the [replay workflow](workflow.md#schema-14-wait-risk). See the
[schema 13 timing policy](numeric-rules.md#schema-13-transfer-timing),
[schema 11 shot probabilities](numeric-rules.md#schema-11-shot-probabilities),
[schema 10 launch geometry](numeric-rules.md#schema-10-launch-geometry),
[schema 9 transfer comparison](numeric-rules.md#schema-9-transfer-risk),
schema 8 [flight and blink changes](design-and-status.md#live-40-follow-up), earlier fixes and the
[outcomes requiring new evidence](design-and-status.md#what-still-requires-new-evidence).
This document retains the long-term specification and acceptance cases.

**Design and acceptance criteria.** The objective is **700,000 points in one run**.
[Phase 5.5](../phase-5.5/README.md) at checkpoint `02bb9f6` is the
comparison baseline. See the [training record](../play/results.md#training-record)
and the [implementation and offline workflow](workflow.md)
for the opt-in modes and the [live-35 checkpoint](../play/results.md#phase-56-training-results)
for the measured results. The [remaining limits](workflow.md#current-limits)
include uncertainty in rare misses, marker offsets and live outcomes
after a changed action.
The existing [play commands](../PLAY.md) remain in effect.
The sections below describe the complete design, including longer-term
work on probability calibration and detector profiles.

| Design question | Sections |
| --- | --- |
| What can the system learn, and from which runs? | [Scope](#1-objective-and-scope) · [Evidence](#2-evidence-and-limits) · [Parameter inventory](#3-replace-hardcoding-at-the-point-of-use) |
| How do measurements become a model? | [Offline pipeline](#4-offline-calibration-pipeline) · [Model components](#5-what-to-fit) |
| What can change during a run or between attempts? | [Online state](#6-online-adaptation-within-one-run) · [Shot decisions](#7-one-planner-for-all-shot-decisions) · [Batch learning](#8-continuous-learning-within-one-uac-batch) |
| How can a change earn trust? | [Acceptance and rollback](#9-two-approval-levels-for-model-updates) · [Reproducibility](#10-reproducibility-and-interfaces) · [Validation](#11-required-validation-and-acceptance-cases) · [Delivery](#12-delivery-order) |

## 1. Objective and scope

Replace hand-tuned gameplay thresholds with measured quantities, fitted
relationships and explicit uncertainty. A reviewer should be able to
reconstruct a decision from the observations available at that instant,
the model version, the legal alternatives and the reason for choosing one.

Keep the shared [CUDA detector](../../src/vision.rs), the
[NVRTC build](../../build.rs), a deterministic [Rust controller](../../src/control/mod.rs)
and the [current beam search](../../src/control/planner.rs) as the starting
point. The controller proposes at most one Space action per observation.
The [session gate](../../src/session/play/keyboard.rs) alone owns the key.

### Three learning timescales

| Layer | Lifetime | Updates | Authority |
| --- | --- | --- | --- |
| Offline model | Versioned across batches | Fit full recordings and reviewed labels, then validate on separate attempts | Supplies calibrated priors, supported operating ranges and a frozen policy |
| Online state | One attempt | Update from causal frame and track evidence and completed events | Corrects estimates and uncertainty for subsequent decisions |
| Batch calibration | One elevated process | Consolidate eligible evidence after verified attempts | May initialize the next attempt with a validated, bounded adjustment |

The starting snapshot stays immutable throughout an attempt. Its
per-run estimators can adapt. Every attempt gets a fresh controller,
input gate, tracks and workers, even when the batch learner retains
eligible statistics. A later attempt can benefit from an earlier one
without inheriting a held key, a pending shot or a release deadline.

## 2. Evidence and limits

The original Phase 5.5 comparison covers 47 attempts through live-33.
The complete history through live-35 covers **53 automatic attempts
and 464,064 frames**. Keep the evaluation groups separate.

| Group | Attempts | Frames | Use |
| --- | ---: | ---: | --- |
| [Live-23 through live-32](../FIXTURES.md#required-files) | 44 | 375,651 | Fixed Phase 5, Phase 5.5 and online Phase 5.6 regressions |
| [Live-33](../../recordings/live-33/analysis/report.md) | 3 | 29,010 | Phase 5.5 acceptance cases, also checked by the CLI tests |
| [Live-34](../../recordings/live-34/analysis/report.md) | 3 | 27,406 | First batch profile and supplementary CLI tests |
| [Live-35](../play/results.md#phase-56-training-results) | 3 | 31,997 | Version 2 batch and separate chronological replay |

Check every subsequent complete run separately until it is formally
admitted to the fixed suite. Retired manual and partial recordings are
unnecessary. Clips are views of existing observations and count only
once. Links into `recordings/` require the local Git-ignored data.

### Why a single repeat timeout is fragile

At [live-33 run 2 frame 1097](../../recordings/live-33/analysis/run-02/frame-1097.png),
the rope was still visible over a laser. The pixels repeated after
17,101 µs, exceeding the one-tick allowance by 434 µs. The controller
released 472.3 ms before the scheduled deadline. The
[pre-migration comparison](../../recordings/live-33/analysis/migration.csv)
held through frame 1109 and released at 1110. The recorded HP decrease
at 1116 cannot establish the outcome of the other release timing.

| Sample and selection | Observations | Longer than 16,667 µs |
| --- | ---: | ---: |
| Unique consecutive pixel-identical pairs in live-33 clips, deduplicated by run and frame | 160 | 15 |
| Zero-progress observations with unchanged, present hook coordinates after confirmation, with Space held on entry, across 26 attempts with diagnostics | 2,847 | 293 |
| Observations in the preceding row also missing a full pose | 12 | 1 |

The one long observation in the last row was frame 1097. The
[clip comparison](../../recordings/live-33/analysis/run-02/clip-repeats.csv)
checks pixels. The wider diagnostic screen uses measured hook coordinates,
progress and prior input state. These populations answer different
questions. Event-selected clips cannot estimate the whole game's repeat
rate. Twelve incomplete poses provide little support for a global cutoff.

### High speed and contact labels

The [current swing fit](../../src/physics/reference.rs) covers 584–977 px/s
and hook X from 359 through 523 in reference pixels. The diagnostic logs
contain 123 first non-Rush controller confirmations above 977 px/s.
Counting the first confirmation of each held shot avoids counting a
continuous latch repeatedly.

A stricter screen retained **25 candidate landings across seven
attempts**. It required a hook within the historical X range, a release,
no intervening new press or Rush transition and three consecutive
grounded frames. Two other sequences crossed into Rush before landing.

| Session | Run and number of candidate landings |
| --- | --- |
| Live-28 | Run 3 (7) |
| Live-29 | Run 1 (2) |
| Live-30 | Run 3 (4) and run 4 (5) |
| Live-31 | Run 4 (1) and run 5 (1) |
| Live-32 | Run 3 (5) |

Review the original pixels and verify timing before fitting. These
counts alone cannot establish a new speed limit.

The [live-33 shot log](../../recordings/live-33/analysis/shots.csv)
contains 243 controller confirmations in 245 dispatched shots. The
controller selected those shots, and there are too few observed failures
for a detailed catch-probability model. A rope can remain visible after
an early key-up. A missing confirmation leaves the outcome unresolved
unless other evidence establishes a miss. Preserve the distinction between
geometric reach, measured contact, actual attachment and survival.

## 3. Replace hardcoding at the point of use

Inventory every gameplay literal, repeated range, lookup table, score
weight and categorical veto in `src/control/`, `src/physics/` and the
relevant CUDA kernels. Record its name, unit, source, consumer and location,
classification, proposed replacement and regression case. Include constants
hidden in branch conditions. Review each use of a duplicated value because
one use may express a safety rule and another a measured relationship.

| Classification | Examples | Treatment |
| --- | --- | --- |
| Measured game behavior | Motion, timing, association, visibility, contact geometry, HP, pickup effects, route costs and forecast errors | Estimate from reviewed data, validate uncertainty and generate the parameter bundle |
| Verified game or layout specification | Reference dimensions, visible bounds, key mapping, file formats, unit conversions and verified rules | Derive geometry from one layout. Check game rules independently. Preserve the external contracts. |
| Safety constraint | Focus, F12, freshness, terrain and screen recognition, verified entry and result screens, input balance and limits | Keep enforcement in the existing gate and safety logic, outside model authority |
| Engineering budget | Latency, memory, beam width and deterministic tie-breaking | Set explicitly, document and benchmark |
| User objective or preference | Score goal, survival priority, accepted risk and authorized batch limits | Record explicitly and use in ranking or session control as appropriate |

Require evidence or a documented rule for every new gameplay cutoff.
Moving an unverified value into TOML leaves its calibration unresolved.
Share the [reference layout and motion conventions](../PHYSICS.md#motion-model)
across calibration, replay and play.

Fit ordinary holds, settling times and release schedules inside the hard
limits. Freeze a shot's deadline once established. Evidence may shorten
a hold and can never extend it. Keep key-up spacing, maximum hold, the
watchdog, verified menus and results, attempt limits and score behavior
authoritative. Learning cannot grant input permission or modify an
emergency stop.

## 4. Offline calibration pipeline

### Build a manifest for full archives

1. Identify the session and attempt, source digests, game and build versions
   when known, detector identity, source and normalized dimensions, clocks,
   upgrades and mode. Mark unknown fields explicitly. A missing reading
   must stay distinguishable from a measured zero.
2. Open each complete RUSH0003 archive with
   [`rush::recording::Replay`](../../src/recording.rs). Join
   [`frames.csv`](../play/data.md#per-frame-annotations) by exact frame
   index, `capture_us` and `observed_us`. Check ordering, matching end of
   file, HUD readings and object counts wherever detector versions are
   comparable. Record mismatches and the reason for any exclusions.
3. Reuse validated [raw CUDA scenes](../FIXTURES.md#scene-cache) during
   controller iteration. Refresh the original pixels after a detector,
   decoder or environment change. Keep each clip linked to its source
   frame range so an event cannot enter twice.

### Separate measurements, labels and decisions

Keep the existing [manual calibration command](../PHYSICS.md#refit-and-validate)
compatible. It expects Space edges in the recording. Automatic recordings
carry actual gate transitions in `frames.csv` and final release status in
`runs.csv`. Give them a separate importer.

In calibration and evaluation, reconstruct accepted transitions from
changes in `key_down` and `last_key_us`. Deduplicate repeated dispatch
timestamps. Identify failed dispatches and intervals whose start or end
is unobserved. Reconcile the final held state with session cleanup.

Only causal scene measurements, the two clocks and original focus enter
`Controller::step`. The controller can remember its own logical decisions.
Keep recorded actions, key states, dispatch timestamps, earlier reason
strings, future frames and final scores out of its decision inputs.

### Extract and label event windows

Cover takeoff, first visible projectile, last outbound sample, first
settled contact, confirmation, clipped exit, healing, release, landing,
shield use, damage, falls, Rush transitions and game end. Preserve raw
boxes, clocks, observability, quality and alternate associations when
lamp identity is ambiguous. Give each label provenance and confidence.

Review difficult contacts on raw images independently of the detector
being evaluated. Include misses, false positives, safe landings and
neighboring successful examples. Later observations may provide offline
outcome labels. An unfired shot has no observed result. A transfer
interrupts the incoming landing trajectory, so record that landing as
censored. Keep a visually ambiguous contact separate from a verified
failure.

### Split before fitting

Use chronological development and validation folds grouped by session
and whole attempt. Fit feature normalization, priors and hyperparameters
only on training groups. Estimate uncertainty at the level of independent
sessions and runs. Keep overlapping clips with their source attempt.
Live-33 has already informed the design. Reserve future untouched runs
for prospective evaluation.

Replay adaptation in timestamp order. When scoring a prediction, expose
only the attempt prefix that existed when the prediction was made.
A later attempt can never improve the recorded predictions of its
predecessor.

### Export a reproducible model

Write immutable local artifacts under `recordings/models/<version>/`.
Include the source manifest and a reproducible build command. Each
version records units, coefficients, covariance or quantiles, feature
definitions, source and label lineage, effective sample counts, supported
operating regions, fallback hierarchy, split identities and validation
results. Ensure deterministic serialization and stable version identities.

Prefer a validated built-in default for ordinary builds. Load only data.
Validate schema and detector compatibility, finite numbers, dimensions and
bounds before use. Reject invalid or incompatible bundles and retain the
last known-good version. Reject executable plugins and model-provided
commands.

## 5. What to fit

Start with robust regression, low-dimensional splines, empirical
conditional distributions and small state filters. Pool rare contexts
toward broader priors. Report errors by horizon and context with explicit
counts of missing labels. The previous policy chose when to fire, so
its sample of shots is subject to selection bias.

| Component | Measurements and model | Runtime use |
| --- | --- | --- |
| Timing and repeats | Estimate elapsed callback intervals and visible progress jointly, conditioned on speed, mode, last distinct displacement and recent cadence. Include repeat lengths and time to the next distinct observation. Fit dispatch-to-response for jumps, grapples, transfers and releases separately. | Predict the next usable observation and count response latency once. Track measurement age separately from game progress. |
| World motion | Fit robust translation and speed from multiple landmarks with residual covariance, class reliability and uncertainty about identity. | Correct local speed and uncertainty. Downweight magnet-dragged coins and preserve competing associations. |
| Jump and swing | Jointly fit landing time, horizontal travel and vertical trajectory from speed, hook position, phase, motion history and release timing where identifiable. Use pooled residual curves and grouped prediction intervals. | Predict a distribution of coast contact, including high-speed tails. Flag weak support. Never clamp speed silently or infer a floor from the fit. |
| Projectile and attachment | Fit launch origin and response together, then outward horizontal and vertical motion, contact relative to the moving lamp, settling and confirmation. Use relative velocity, offset stability, hook width, clipping, row, flight stage and alternative lamps. | Sweep the relative path, apply scroll once and stop before the visible snap. Preserve missed and unknown branches. Confirm only from fresh measurements. |
| Visibility and healing | Fit cross-to-pose offsets from overlap, residuals by rotation and phase, clipping, blink, occlusion duration and reappearance likelihood. Account for correlation among face, feet and crosses. | Track each source's age. Preserve a confirmed swing while support is credible. Shields affect expected damage and terrain affects route utility. Neither proves attachment or detachment. |
| Hazards and health | Estimate detection reliability, track persistence, body and hazard extents, contact uncertainty, HP drain, shield consumption, healing and damage distributions. | Intersect the moving body with hazards along the trajectory. Require measured landing surfaces and keep unknown HP and ambiguous hits explicit. |
| Value | Verify score arithmetic against result cards. Estimate survival, damage and future score conditional on HP, speed, Rush, inventory and shield. Regularize where the data support a model. | Prefer materially safer routes, then expected surviving score. Count a pickup's value once. A final score alone cannot assign credit to a single press. |

Keep probability calibration separate from geometric reachability.
Until there are enough independently labeled failures, use conservative
coverage and uncertainty. Report measured support, including how often
the model abstains. Avoid assigning an attachment probability to an
intersection solely because the path is plausible.

## 6. Online adaptation within one run

Start each attempt with a fresh controller and a frozen model snapshot.
Keep `Controller::step` deterministic and free of operating-system input.

1. Apply the existing scene and session safety checks.
2. Update evidence once from the current measurements and previous
   logical action. Reconcile the physical phase, visibility and owned
   input through the [swing transition](../../src/control/flight/continuity.rs).
3. Generate legal actions and evaluate them against a shared set of
   timing and motion scenarios.
4. Emit one proposal. The gate dispatches or stops. Cancel control on a
   mismatch between a proposed and accepted input transition.
5. Replan on the next observation. Do not queue predicted key events.

### Keep the clocks distinct

Use `capture_us` for ordering and identity diagnostics. Use `observed_us`
for elapsed age, control time and deadlines. Actual dispatch timestamps
belong to evaluation and post-run timing calibration. Online decisions
can use previous logical actions, measured responses and the frozen
latency distribution. Reproduction must work without knowing the recorded
dispatch time.

### Preserve evidence through repeats

Track distinct playfield motion and per-object motion separately.
A repeated image consumes time without adding a latch observation,
velocity sample or independent confirmation. It cannot renew the last
real support timestamp. Missing scroll remains unknown. A changing
marker can update the pose while stationary landmarks continue to
advance the stationary counter.

For a confirmed swing, combine recent distinct measurements, expected
hook clipping, time since measured support, motion residuals and
contradictions. The 17.101 ms duplicate at live-33 frame 1097 should
preserve credible flight history. A repeated image or predicted marker
cannot sustain an unsupported hold indefinitely. Real detachment, a due
release or a safety stop takes precedence.

### Update only from completed evidence

Use a robust filter for current speed and offsets, decaying conditional
counts for cadence, and bounded residual updates for high-quality visible
events. Score each prediction before updating from its observed outcome.
Apply a completed event once. A frame that reveals a landing can inform
only subsequent decisions.

Reset invalid tracks after scene changes, stops and focus loss. Reset or
switch contexts at Rush transitions. On drift, poor evidence, impossible
timing, contradictory identity or numerical faults, freeze learning and
fall back to the validated prior. Rollback cannot move a hard key deadline
later.

## 7. One planner for all shot decisions

### Separate legality from ranking

Keep legality in [Flight](../../src/control/flight.rs) and the input gate.
Require verified airborne history, a current measured target and terrain,
an unused attempt, no conflicting hook, valid cooldown and a distinct
observation for any new shot. A prediction cannot supply permission.

The [current ranking](design-and-status.md#choosing-the-first-action)
uses alignment, a closing window and the earlier timing comparison as
a reference. It can override that reference for supported transfers.
Complete the migration by applying the same comparison to every legal
initial grapple and transfer before beam pruning. Preserve the earlier
recommendation in the logs for review.

### Compare a common first action

For each legal choice, use the same bounded deterministic set of joint
timing, motion and response scenarios. A given candidate must take the
same first action across all scenarios. A later decision may branch
only when the player could observe a difference. Avoid choosing a
different continuation based on hidden future motion.

| Alternative | What the simulation must retain |
| --- | --- |
| Fire now | Project the launch at input effect, sweep the projectile against the moving lamp and branch on contact, miss and uncertainty. A miss spends the attempt. A catch still has an uncertain landing. |
| Wait | Forecast time and travel to the next usable observation, including conditional repeat duration and multi-tick advances. Add that decision's response delay once. Consider the possibility of losing the window. |
| Coast | Follow the current trajectory to the contact interval. Distinguish safe floor, exposure to a hazard, a fatal measured gap and an unknown landing. |
| Hold or release | Evaluate only for an owned input. Honor confirmation, evidence age, cooldown and the original deadline. |

Keep failed and unresolved scenarios in the denominator. Accumulate
geometric coverage, known fatal consequences, unresolved mass and
surviving utility separately. When evidence supports a probability model,
calibrate it against independent labels. The
[intercept design](../phase-5.5/transfers.md) describes the swept path
and the [current comparison](../../src/control/planner/window/gap.rs)
provides a reference for core and possible coverage.

If coasting is demonstrably fatal and the last physically plausible
rescue is now, allow one legal shot. If waiting retains a materially
better opportunity, wait. An unknown coast or an incomplete search
cannot prove death. Keep the beam for longer routes and remove any
fixed missed-window penalty where the same consequence is already
represented by the scenarios.

### Handle high speeds explicitly

Combine the supported full-trajectory model with a separately validated
short-horizon estimate of descent using current feet, vertical velocity,
measured scroll, root position and actual floor and gap spans. Widen the
contact interval or abstain when the estimates disagree. Report each
estimate's support. Demonstrate coverage on independent landings before
enabling extrapolation. Retain the existing 977 px/s calibration boundary
until evidence supports a new fit.

## 8. Continuous learning within one UAC batch

The [play loop](../../src/session/play.rs) owns a single `BatchLearner`
for the authorized attempts in one process. Each `play_once` receives
an immutable `Arc<ModelSnapshot>` when learning is enabled, constructs
a fresh controller, gate and workers, and returns an `AttemptReport`
and a bounded observation history. The [current validation procedure](design-and-status.md#between-attempts)
uses these after key-up. Keep that privilege boundary and the existing
cleanup and error handling.

### Proposed control flow

```text
accepted = load_validated_model()
batch = new_batch(accepted)
for each authorized attempt
    snapshot = batch.active_snapshot()
    report = play_once(snapshot, fresh_controller, fresh_gate, fresh_workers)
    if cancelled, safety stop, unverified training result, score limit reached or no attempts left
        finish without another start
    candidate = batch.propose_from_new_evidence(report)
    batch.keep_or_adopt(candidate, validation)
    recheck_interrupt_focus_and_the_same_training_card()
```

Inside `play_once`, release owned input, drain and finish the workers,
verify the result and record the report before returning. Preserve the
last attempt's evidence for offline review even when no further attempt
is authorized. An orderly end to gameplay with a verified training card
can proceed through the normal restart checks. A cancellation or safety
stop ends the batch.

Keep callback work to small deterministic filters. Aggregate bounded
event statistics on the [annotation worker](../../src/session/play/annotations.rs)
after dispatch, or use a dedicated bounded worker. Return compact
aggregates through the worker join. Never train, read a full archive,
wait for the learner or write a model while holding the input mutex.
If adaptation is unavailable or over budget, skip the candidate and
keep the current model. Recording failures still follow the normal
session error path.

### State that may cross the attempt boundary

| State | Treatment |
| --- | --- |
| Timing distributions, response residuals and measurement uncertainty scales | Eligible first, within independently validated bounds |
| Conditional offsets and trajectory residuals | Eligible only after separate validation |
| HP, score as a decision feature, inventory, tracks, velocity, flight, key state, IDs, cooldowns, deadlines, terrain and random generator state | Reset for every attempt |
| CUDA kernels, input permissions, safety limits, policy structure and supported calibration range | Outside the batch learner's authority |

### Retain evidence without double counting

Maintain weighted sums, counts and residual moments by context. Estimate
effective sample sizes and shrink toward the offline prior. For a timing
distribution, normalize the prior counts plus accepted distinct-event
counts. For a scalar offset, use a weighted residual mean with offline
pseudo-counts.

```text
p[k] = (prior_count[k] + accepted_count[k])
       / sum_j(prior_count[j] + accepted_count[j])

offset = (prior_weight * prior_mean + sum_i(weight[i] * residual[i]))
         / (prior_weight + sum_i(weight[i]))
```

Keep raw accepted statistics separate from the prior and deduplicate
event and attempt IDs. Incorporate each prior and run once. Recompute
from those components instead of averaging adapted snapshots back into
their own evidence. Estimate prior strength, decay, robust loss and
allowed changes through chronological held-out prediction. Cap influence
per correlated event and per run.

For example, run 1 may improve the launch-delay estimate used by run 2.
Run 2 may improve the repeat-duration estimate used by run 3. The
unconfirmed 84 px offset in live-33 creates a review case. It cannot
automatically widen the contact envelope. Demonstrate a rejected
candidate whose successor starts with the unchanged snapshot as well
as an accepted adjustment that affects the next attempt.

## 9. Two approval levels for model updates

### In-memory acceptance during a batch

Only previously validated adaptation algorithms and parameter types may
change the starting snapshot for the next attempt. Use a chronological
prefix for learning and an untouched later block for comparison, or
score each prediction before updating the estimator from its outcome.
Use a fixed, preloaded set of independent checks covering earlier
successes, real misses, negative controls and safety.

1. Evaluate the incumbent and candidate on identical inputs. Check
   version compatibility, finite values, parameter bounds and sufficient
   independent evidence.
2. Check prediction accuracy, calibrated uncertainty and adverse changes
   in protected cases. Reject new unexplained failures and any adjustment
   whose uncertainty still admits material degradation. Set tolerances
   through offline validation.
3. Keep the incumbent when evidence is inadequate. A run's final score
   alone cannot justify the model change it generated.
4. Measure predictive error on the next attempt. Quarantine harmful
   evidence or roll back the adjustment at a safe boundary. Never
   replace the policy globally during a hold.

### Persistent acceptance after a batch

Evaluate persistent candidates outside the elevated player. Require
whole-session validation, all 44 fixed replays and all newer complete
runs, review of action differences, detector checks when applicable,
latency measurements and future explicitly authorized live validation.
Report distributions of scores, survival, damage and unsuccessful
attachments with uncertainty.

Save candidate artifacts, decisions and rejection reasons locally.
Choose the previous known-good version on failure. Never silently replace
the production default. Model acceptance and the
[gameplay commit rule](../../AGENTS.md#workflow) are separate decisions.
A regular gameplay commit requires regression clearance and a verified
live score above the [documented record](../play/results.md#training-record).

### Authority and cancellation

Keep one normal UAC launch for the authorized batch. Preserve the
[one-to-five attempt limit, per-attempt time and score behavior](../PLAY.md#batch-limits-and-score-cutoff).
Preserve the distinction between [automatic START](../PLAY.md#start-from-the-event-menu),
where the first attempt may affect rankings, and
[training-only Restart](../PLAY.md#automatic-training-restart).
Recheck the same verified training score and the stable Restart button
before every subsequent attempt.

Poll F12 and foreground ownership during work between runs. A stop,
cancellation, unrecognized result card, ranked result, capture failure
or input failure takes precedence over learning and restart. A batch
cannot install a resident service, retain elevated privileges, launch a
later batch automatically or request another UAC prompt.

## 10. Reproducibility and interfaces

### Proposed ownership

| Location | Responsibility |
| --- | --- |
| `src/calibration/` | Automatic-run importer, labels, grouped splits, fitting, evaluation and artifact export. Preserve the existing manual `calibrate` command. |
| `src/model/` | Immutable typed model data, support metadata, schema validation, lookup and serialization |
| [`src/physics/`](../../src/physics/mod.rs) | Trajectory forecasts and [projectile simulation](../../src/physics/projectile.rs) |
| [`src/control/`](../../src/control/mod.rs) | Causal estimators shared with replay, unified flight transitions and common action scoring |
| [`src/session/play.rs`](../../src/session/play.rs) | Batch learner lifetime, snapshot assignment, attempt reports and verified restart loop |
| [Session worker](../../src/session/play/annotations.rs) | Event aggregation, real dispatch labels and logging after input |
| [`src/session/replay/`](../../src/session/replay/mod.rs) | Deterministic pinned-snapshot replay and chronological batch evaluation |
| [`tests/unit/`](../../tests/unit/) and [`tests/integration/`](../../tests/integration/) | Model, estimator, session, safety, CLI and end-to-end checks |

The [CLI workflow](workflow.md) covers calibration, evaluation against
an incumbent, chronological replay and the four opt-in Phase 5.6 modes.
In shadow mode Phase 5.5 controls input while the candidate logs its
proposals. Phase 5 remains the default.

### Versioned records and privacy

Preserve the [RUSH0003 archive and CSV schemas](../play/data.md).
Write optional local session and attempt manifests, starting snapshots,
accepted and rejected deltas, calibration events and decision diagnostics
under `recordings/`. Store parent version, build and detector identities,
mode, evidence counts, attempted and accepted changes, risk and uncertainty,
gate disposition, rollback reason and wall times.

Key each event by session, run, frame, event identity and both clocks.
Save all decision-relevant numeric state, or the exact sufficient
statistics and deterministic seed needed to reconstruct it. Fix
tie-breaking and the order of accumulation. Keep account images,
recordings, logs and generated reports local. Only reviewed, validated
model data are eligible for a built-in default.

### Two replay modes

| Mode | Reconstruction | Required checks |
| --- | --- | --- |
| Exact run | Load the saved starting snapshot, reset per-attempt state and replay causal measurements in order. Start from frame zero or an exact state snapshot. | Match actions, reasons, deadlines and learning events. Check gate timing separately. |
| Chronological batch | Start with the accepted prior. Replay the attempts and rebuild each report, proposed adjustment and adoption decision in order. | Match event IDs, proposed and accepted deltas, rejection and rollback reasons, and every successive snapshot identity. |

Recorded dispatch times are confined to calibration and evaluation.
For measurement quality, compare estimators on a fixed history. For
policy changes, also run each policy with its own logical actions and
report the first divergence per attempt. After a changed input, later
recorded observations describe the original run. Stop attributing
factual outcomes to the alternative at that point. Replaying a frozen
opponent on the same images is a diagnostic comparison and yields no
new score.

### Cache boundaries

Cache only raw normalized CUDA scenes and original sample metadata.
Keep motion, controller decisions and learned estimates outside the
[scene cache](../../src/vision/cache.rs). Include the identity of a fitted
detector profile in the cache key whenever it changes detections.
Invalidate and rebuild affected entries in that case. A controller-only
model update should reuse the existing detector cache.

## 11. Required validation and acceptance cases

### Matched comparisons

Evaluate each configuration on the same eligible inputs. Test the
benefit of batch learning on the next whole attempt with no access to
that attempt's future.

| Configuration | Question |
| --- | --- |
| Current Phase 5.5 | Which actions, successful sequences and failures does the incumbent reproduce? |
| Frozen calibrated Phase 5.6 | What does offline fitting change with adaptation disabled? |
| Phase 5.6 with online updates only | Do causal within-run corrections improve predictions over the frozen model? |
| Phase 5.6 with online and batch updates | Do accepted statistics improve the next attempt beyond its own online filter? |

Use fixed-history comparisons for measurement quality and independent
action histories for policy differences. Report first divergence per
run, displaced successful presses, correct and false holds, confirmed
losses of attachment, confirmation recall, early releases, landing and
travel errors, interval coverage, identity switches, timing calibration,
risk ranking and component ablations. Record support, rare-event
denominators, missing labels and abstentions. Separate false holds
from confirmed losses. Estimate intervals grouped by run and session.

### Live-33 acceptance matrix

Use the [review index](../../recordings/live-33/analysis/regression-cases.csv),
[replay verification](../../recordings/live-33/analysis/verification.csv),
[decision differences](../../recordings/live-33/analysis/migration.csv),
[shot history](../../recordings/live-33/analysis/shots.csv),
[gap alternatives](../../recordings/live-33/analysis/gaps.csv),
[releases](../../recordings/live-33/analysis/releases.csv) and original
archives. The [session report](../../recordings/live-33/analysis/report.md)
links the measurements and screenshots to the verified results.

| Run and frames | What to demonstrate | Negative or comparison case |
| --- | --- | --- |
| Run 1, 7745–7781 and run 3, 6242–6284 | Preserve the [clipped hook at 7764](../../recordings/live-33/analysis/run-01/frame-7764.png) and [scheduled release at 6284](../../recordings/live-33/analysis/run-03/frame-6284.png). | Recovery must preserve the original deadline even when crosses remain visible. |
| Run 2, 1083–1116 | Keep the confirmed hold through the [identical image at 1097](../../recordings/live-33/analysis/run-02/frame-1097.png) while recent evidence remains credible. Check adjoining repeats and eventual key-up. | Contradictory motion, real detachment and stalled capture must end unsupported tracking. Never substitute 17,101 µs as a new cutoff. |
| Run 2, [1607](../../recordings/live-33/analysis/run-02/frame-1607.png) and [8876](../../recordings/live-33/analysis/run-02/frame-8876.png) | Preserve credible marker continuity over an unshielded laser and a partial gap. Score any deliberate early release separately from estimated attachment. | Reject unrelated and weak crosses. A change in shield visibility or terrain alone cannot break a confirmed swing. |
| Run 1, [8493–8500](../../recordings/live-33/analysis/run-01/frame-8500.png) and [8553](../../recordings/live-33/analysis/run-01/frame-8553.png) | Preserve the last-resort catch. At 8553 rank the ordinary closing proposal and the forecast for waiting together. Log the selected action and uncertainty. | The recording cannot prove whether delaying would have caught the chandelier. |
| Run 2, [9458](../../recordings/live-33/analysis/run-02/frame-9458.png)–9518 | Examine the catch at 994 px/s and the 32 px lamp advance at [9503](../../recordings/live-33/analysis/run-02/frame-9503.png). Evaluate the short-horizon estimate and report its support. | Make a decision or explain abstention before the opportunity closes. An unsupported full fit cannot establish a fatal coast. |
| Run 3, 10841–10855 | Evaluate the stable 82–84 px relative offset through [pose loss at 10849](../../recordings/live-33/analysis/run-03/frame-10849.png). Review the [visible rope at 10855](../../recordings/live-33/analysis/run-03/frame-10855.png) independently. | Include fly-bys, wrong lamps and rope persistence after release. Keep the contact ambiguous pending independent review. |
| Run 1, [6648](../../recordings/live-33/analysis/run-01/frame-6648.png) and run 2, 1116 and 1203 | Test incomplete poses during jump taps separately. Preserve the bounded tap and measured takeoff when supported. | A short pose dropout cannot extend the tap, manufacture takeoff or authorize another press. |

Retain the [live-32 checks](../../tests/unit/control/phase55.rs) for
run 4 frames 6342–6359 through hook clipping, run 1 frame 3801 during
healing, and gap rescues at run 1 frame 8960 and run 2 frame 6566.
Preserve live-31 run 4 frames 6444–6445 through a repeat during settling,
plus successful neighboring transfers and Rush catches. Retain the
[earlier swing cases](../phase-5.5/healing.md#acceptance-matrix)
and the [full regression contract](../FIXTURES.md#how-the-regression-works).

### Live-34 and live-35 review cases

The [live-34 CLI tests](../../tests/integration/phase56.rs) exercise
version 2 decisions on older recordings. A changed decision can be
tested offline. Its effect on the game requires a new observation.

| Run and frame | Evidence to check |
| --- | --- |
| Live-34 run 1, 3983 and 4106 | The earlier laser transfer and takeoff each advance one observation. |
| Live-34 run 1, 7058–7063 | The repeated hook position adds no progress. Preserve the rising hook at 7060 and require measured settling. |
| Live-34 run 2, 7587–7599 | Preserve released flight through the initial hidden observation. Only measured marker descent can support the subsequent healing transfer. |
| Live-34 run 3, 7115 and 10582 | Keep the successful press at 7115. At 10582 the short descent supports one possible escape over a gap. |
| Live-35 run 2, 10967–11025 | [Open recovery issue](../play/results.md#live-35-healing-release). The hook exits while the crosses are rising. Examine the lost hold at 10986 alongside successful releases and cases of genuine detachment. |

Use [saved batch replay](workflow.md#reproduce-a-saved-batch) to reproduce
the live-35 trace exactly. The early release is a failure to investigate
when evaluating a future policy.

### Safety, faults and performance

- Test balanced keys, low HP, missing landing surfaces, conflicting
  measurements, stale or out-of-order clocks, loss of focus, F12, full
  queues, the watchdog, failed input, timeouts and restart limits.
- Test rejected models, invalid snapshots, version mismatches, duplicate
  events, out-of-order attempts, interrupted training, isolation between
  runs and deterministic rollback. Include a rejection followed by an
  unchanged starting snapshot.
- Require current measured evidence before starting any new action.
  Reject unexplained regressions in safety or previously successful
  sequences.
- Target **armed callback p99 at or below 4 ms with full recording**.
  Measure capture age, GPU synchronization, estimation, planning,
  dispatch, logging and between-run updates separately. Bound work by
  deterministic operation counts and use fixed-capacity storage in the
  hot loop. Separate wall time from work limits so replay is reproducible.

## 12. Delivery order

1. **Freeze the baseline and data.** Pin the tested build, detector and
   corpus manifest. Inventory parameters, prepare independent labels and
   candidate review windows, and establish chronological evaluation.
2. **Calibrate visibility and timing.** Deliver the offline profile,
   replayable per-attempt filters, and tests for repeats and occlusions.
   Begin in shadow mode.
3. **Learn between attempts in shadow.** Add the batch learner and worker
   summaries. Demonstrate influence from attempt N to N+1, isolation,
   rejection, rollback and exact chronological replay. Validate timing
   and noise adjustments first and restrict activation to approved types.
4. **Refit motion and unify shot ranking.** Evaluate high-speed physics,
   attachment and projectile models. Replace competing launch decisions
   with the shared comparison. Review every changed action and preserve
   the existing input gate.
5. **Calibrate the remaining components.** Fit hazards, damage, rewards
   and detector reliability. Evaluate held-out forecasts and run the
   entire regression corpus. Enable live learning only on a future
   explicit request.

Success means that each gameplay parameter has a traceable basis, each
decision change can be explained and later independent attempts show
measurable predictive improvement while safety checks hold. A higher
score must still be observed and verified in live play.
