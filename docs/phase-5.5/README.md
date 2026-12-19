# Phase 5.5 · Probabilistic tracking and planning

**Opt-in implementation.** See [usage and diagnostics](../PLAY.md#phase-55-replay-and-diagnostics).
The comparison baseline is `4e5f0a6fa33f9ce921c91836379774258e4f1ba4`
on `phase-5-predictive-planning`. This is a local checkpoint of the
[live-27 build](../../recordings/live-27/analysis/session.json), with a one-time exception
for the early release and the lower score. Live-28 later reached
[**589,045**](../play/results.md#phase-55-training-results). The goal is
**700,000 points in one run**.

Links to live evidence require the matching local, Git-ignored
directories under `recordings/`.

## Live-32 design proposals

The opt-in controller now implements the two recovery paths below.
The design notes also cover future refinements and the original
checkpoint `4617c13`. The
[live-32 results](../../recordings/live-32/analysis/report.md) describe
the behavior that prompted both proposals.

| Decision | Owner | Design and primary regressions |
| --- | --- | --- |
| Should Ade fire, wait or coast? | Transfer planner | [Projectile interception and last-resort shots](transfers.md) · run 1 at 8959 and run 2 at 6564 |
| What is Ade doing while the pose is hidden, and should Space stay down? | Flight state machine | [Confirmed swings during healing](healing.md) · run 4 at 6342 and run 1 at 3801 |

### Implemented behavior

The [attachment tracker](../../src/control/belief/attachment.rs) follows
the original lamp beyond forward targeting range. It projects the last
full hook bounds through clipping, tracks independent marker and foot
ages, and checks three distinct crosses against the fitted arc.
Both policies use [one transition](../../src/control/flight/continuity.rs)
for visible and hidden confirmed holds. A pending shot hands off on
the frame of the catch. Hook movement can sustain a hold through the
planned deadline regardless of the time since confirmation. Repeated
crosses can use one tick of grace from the last accepted measurement.
When the healing flash overlaps the release deadline, the flight can
survive key-up without another hold.

The [gap comparison](../../src/control/planner/window/gap.rs) requires
a supported coast entirely inside a measured gap. It compares launches
from the next usable observations with an immediate
[swept intercept](../../src/physics/projectile.rs). The first outward
point includes response delay. The model uses 452 non-Rush gap transfers
with usable outgoing motion and subsequent settling in live-23 to live-30.
It pools timings across three response classes. It treats a swept-only
crossing or an unsupported subsequent landing as marginal. Coverage
measures geometry, and cannot establish the chance of a catch.

The implementation preserves ordinary transfers when coverage overlaps.
It preempts waiting only when delayed core coverage is zero and even
delayed possible coverage falls more than eight percentage points short
of the current core, or when the last supported opportunity is about to
expire. It never creates another attempt from a repeated frame.

In paired offline checks against `678b2df`, both changes preserved all
5,674 existing presses and 44 stationary stops. On live-32 the planner
preferred waiting at 8959 and 6564, then proposed one last-resort shot
at 8960 and 6566. Retaining the swing at 6342 also made a transfer
possible at 6375. These changed decisions cannot prove attachment on
the recorded path. See the [additional trace](../play/data.md).

### Shared contract

The state machine owns the current flight and legal input transitions.
The planner ranks alternatives for that state. Only the session gate
owns the Windows key. Each callback produces at most one decision.

```mermaid
flowchart TD
    A[Current CUDA observations and clocks] --> B{Scene and session valid?}
    B -->|No| S[Safety release or stop]
    B -->|Yes| C[Update belief and reconcile flight]
    C --> D{Existing hold?}
    D -->|Yes| E[Resolve evidence and release deadline]
    D -->|No| F{Eligible transfer?}
    F -->|Yes| G[Compare fire now, wait and coast]
    F -->|No| H[Ordinary legal actions]
    E --> I[One decision]
    G --> I
    H --> I
    I --> J[Session gate checks and dispatch]
    S --> J
```

1. Check safety and update measured tracks and their ages once. Use
   `capture_us` for frame identity and ordering, `observed_us` for elapsed
   time and the Space timeline. Keep the two clocks separate.
2. Reconcile the previous action with new evidence. Publish a read-only
   snapshot containing the flight and shot IDs, phase, measured target
   IDs, pose sources and ages, motion uncertainty, landing support,
   held key, cooldown, remaining attempt and deadline.
3. When Space is down, resolve the existing tap or hold. A release
   consumes the decision. When Space is up, offer only legal new actions.
   A predicted intercept may support a proposal. Only later measured
   evidence can confirm a catch.
4. Apply the chosen transition once. A rejected command, input fault or
   safety stop cannot leave a fictitious held key or a queued retry.
   In replay the controller advances from its own decisions. Recorded
   key edges are evaluation data only.

Use a logical key state in the pure controller. In armed play, reconcile
the command with the gate's accepted transition before another action.
A mismatch cancels control. Preview cannot take ownership of a key.
The gate retains its final checks and may always force key-up regardless
of the proposed decision.

In run 4 the controller lost its swing at 6342. By 6376 the transfer
planner lacked the history needed to consider the next lamp. Correct
the state transition first. In runs 1 and 2 the controller still had
the swing history, so the shot-selection problem can be isolated.

### Evaluation order

Freeze the [live-32 build and inputs](../../recordings/live-32/analysis/session.json).
The [review index](../../recordings/live-32/analysis/regression-cases.csv)
contains 27 cases. Run the baseline, each change alone, then both.
Within the transfer change compare the intercept model with and without
the last-resort rule. First evaluate proposals alongside baseline actions,
then replay each candidate with its own action history. Report the first
divergence and whether a different decision came from changed evidence,
legality or ranking. Treat subsequent observations as the recorded path.

Preserve the current CSV and recording formats. Put additional diagnostics
in optional local files joined by run, frame, both timestamps and decision
ID. Check [all 44 full live runs](../FIXTURES.md) from live-23 through
live-32. Require balanced input, unchanged safety stops and a review of
every displaced confirmed shot. Track controller time separately
from GPU work, logging and dispatch. Keep the 4 ms processing p99 target
with recording enabled. Live scores require a separately requested test.

The first release should answer three questions on every critical frame.

1. How much of the scene can we trust right now?
2. Which physical states are consistent with Ade's motion and the last action?
3. What can we lose by waiting until the next useful observation?

Keep the shared NVRTC detector, Rust controller and current width-eight,
two-second beam search. Introduce uncertainty only where it could change
an immediate decision. No CPU vision fallback or neural network is planned.

## 1. Establish the timing contract

Live-27 averaged 59.99 observations/s. The p99 observation interval was
28.483 ms and p99 processing time was 3.564 ms with recording enabled.
[Timing data](../../recordings/live-27/analysis/timing.csv) distinguishes the two.

On consecutive armed, non-Rush images from live-27, select the same
chandelier track with integer center X 400–730 in both images and
previous speed at least 800 px/s. Of 2,216 pairs, 162 moved left by more
than 1.5 times the previous speed divided by 60. Of these, 130 arrived
within 25 ms and 32 lacked a measured scroll step. All 32 were in the
shorter interval group. Another 210 of the 2,216 pairs kept the same X.
Track association and sample selection affect these counts. Use them
to motivate the design and estimate scenario weights on independent runs.

In [run 5](../../recordings/live-27/analysis/run-05/verification.csv), the chandelier
moved 29 px between frames 7157 and 7158 in 18.425 ms. The next observation
repeated. Wall-clock cadence alone would miss this sequence.

| Quantity | Meaning | Use |
| --- | --- | --- |
| `capture_us` | Capture order and image timestamp | Reject stale or reordered samples. Match archives to logs. |
| `observed_us` | Controller observation clock | Update deadlines, elapsed time and prediction age. |
| Actual key timestamp | Gate dispatch time in the observation clock | Evaluate historical latency after the run. |
| Scene progress | Distribution over zero, one, two or three-plus ticks | Move the lamp, the terrain and Ade consistently in a scenario. |

Begin with the fitted 20.247 ms observation-to-effect delay. Split the
fit into observation-to-dispatch and dispatch-to-visible-response only
when both components can be estimated consistently. Never charge both
the original total and its components. Account for intervals where the
first visible response is between sampled images.

Estimate progress from independent landmark agreement, previous speed,
terrain, motion residuals and recent timing. Apply measured translation
once. Unknown translation stays unknown. Distinguish a repeated image
from a moving sprite on stationary terrain. Repeats advance safety
clocks and uncertainty, and cannot strengthen a latch or add an
independent velocity sample. Retain plausible alternatives when cues
conflict.

## 2. Observe before deciding

The live annotation tracker runs after dispatch. Keep the causal estimator
in [Controller](../../src/control/mod.rs), before the lost-player reset.
Share pure association helpers with [tracking.rs](../../src/tracking.rs).
The raw CUDA scene, object CSV and archive stay measured and compatible.

| Stage | Inputs | Output |
| --- | --- | --- |
| Observe | Raw scene, clocks and prior policy action | Current evidence, state probabilities, predicted tracks and uncertainty |
| Propose | State and current measurements | Physically plausible actions that satisfy hard constraints |
| Evaluate | Legal alternatives and common weighted scenarios | One action, diagnostic estimates and reason |
| Apply | Decision and existing gate checks | Focus-checked Space transition or safe stop |

Use a small, fixed-capacity collection of tracks. Each critical track
stores its identity, position, velocity, error covariance, existence,
last distinct measurement and evidence source. Keep the physical flight
state separate from the requested key state. Only the session gate sends
input.

### Motion and identity

- Extend the [scroll estimator](../../src/physics/motion.rs) with
  uncertainty from reliable residuals. Establish one-to-one associations
  using kind, translated bounds, height, measured motion and uncertainty.
  Downweight magnet-driven pickups and beam edges split by Ade.
- Maintain competing lamp associations briefly while a transfer is
  ambiguous. A prediction cannot create a new target, landing surface,
  collected pickup or confirmed catch. Count pickup value once per route.
- Model grounded running, airborne jump, attached swing and released
  flight, with ascent and descent where appropriate. Model the hook
  separately through idle, projectile, settling, confirmed and gone.
  Track healing, damage blink, shield and Rush as context that changes
  visibility.
- Predict motion from the previous action and calibrated curves.
  Fit small residuals around each curve. Use scalar or small-matrix
  Kalman updates for locally linear motion such as a traveling hook.
  Preserve covariance across predictions and add model error with age.
- Weight hypotheses by the likelihood of fresh evidence, normalize,
  and bound the age of unsupported tracks. Include measurement and model
  error in residual gates. Estimate spreads by class, pose, visibility and
  horizon, pooling rare cases. Learn relative cross-to-pose offsets on
  overlap frames. Treat correlated face, feet and glow measurements jointly.
  CUDA quality is a feature until its reliability is measured.

For a simple isolated track with prior existence `r`, conditional
detectability `d` and no clutter, a missed observation updates existence
to `r × (1 − d) / (1 − r × d)`. Guard degenerate values and model
contradictions separately. A clipped or obscured track has lower
detectability than a clear one. Predictions cannot refresh their own
timestamp. Expire at hard limits. A stale frame, overflow, invalid scene
or focus loss overrides every estimate.

## 3. Recover the evidence

### Hook travel and healing

The [healing recovery design note](healing.md) traces the
live-32 early releases and proposes how to preserve a confirmed swing
when the pose disappears. It covers existing shots and holds only.

First extend the static CUDA hook search above Y 238 within the recorded
ascent region. In [run 2](../../recordings/live-27/analysis/run-02/hook-colors.csv)
the hook spanned Y 219–244 at 6139 and 195–220 at 6140. Keep the regular
search active. Filter components by size and appearance, then rank them
against the projectile path and target in Rust. Include true negatives
with purple clutter and cases where no projectile appears.

Static detection keeps live and replay pixels comparable. If new device
fields are needed, synchronize [terrain.h](../../kernels/terrain.h),
the native bridge and [vision.rs](../../src/vision.rs). Any later
feedback to CUDA needs a shared causal hint generator and an exact
history restoration rule for seeking.

Separate rightward rising projectile motion from a hook moving left
with a lamp. Exiting a search region removes visibility. Combine the
last distinct projected component bounds, lamp motion and the clip
boundary to infer an edge exit. Require fresh measured settling motion
before confirming a catch. Preserve a credible airborne trajectory
through a scheduled release. Handle mixed pose-plus-cross observations
and marker-only observations explicitly.

A temporary hold is eligible only on an existing dispatched shot with
credible progress. Respect the existing stage deadlines, maximum hold,
key-up interval and hardware watchdog. Release when evidence is
insufficient. A hidden target cannot authorize a new shot.

### Health

Measure connected red, orange and blue fill from the left gauge edge
over several rows. Separate a visible empty bar from unreadable HP,
Rush and transition wipes. Compare against [red gauge samples](../../recordings/live-27/analysis/red-gauge.csv).
Estimate likely drain, gains and abrupt damage with uncertainty. Pass a
conservative HP interval to [world.rs](../../src/control/planner/world.rs)
so an unknown or zero reading cannot silently grant 100 HP. Keep the
result card and score verifier independent. Defer general counter OCR.

## 4. Model the cost of waiting

The [transfer proposal](transfers.md) specifies the moving
target model, candidate generation and fallback when coasting is fatal.

Separate physical legality from timing preferences in
[route.rs](../../src/control/route.rs) and [flight.rs](../../src/control/flight.rs). A new shot
requires credible airborne history, a measured target, valid terrain
and cooldown. Allow realistic early shots to reach the planner even
when the current heuristic favors waiting.

At a contested decision compare firing now, waiting for another usable
observation, continuing an existing hold, releasing and coasting as
applicable. Evaluate every candidate over the same small deterministic
set of joint scenarios. Include a repeat and a two-tick advance, with
weights estimated from cadence and residuals. Project Ade, lamp,
scroll and hook together through the input delay. Waiting must include
both the time to the next decision and that decision's response delay.

For nonnegative scenario weights summing to one, estimate three quantities.

| Estimate | Definition | Decision use |
| --- | --- | --- |
| Fatal risk R(a) | Sum of weights of fatal scenarios | Reject consistently fatal choices and prefer materially safer ones. |
| Window loss W(a) | Sum of weights in which the last opportunity expires | Explain timing decisions. Avoid a duplicate penalty already reflected in risk or utility. |
| Surviving value V(a) | Sum of weight times survival indicator times utility | Break close risk comparisons using HP, shield, pickups, Rush and hazard effects. |

Keep failed scenarios in the denominator. Apply a common first action
in every scenario. Later actions can depend only on observations available
at that future decision. Replan on each real observation without an input
queue. A favorable scenario does not justify choosing its action
independently of the others.

Separate physical reach, window survival, confirmed attachment and score.
Start with empirical window survival and conservative reach bounds.
Report uncertainty over held-out runs. A fitted swing speed above
977 px/s needs observed high-speed flights and measured landings.
Keep unsupported samples flagged and never silently clamp speeds.
Defer latch probabilities until independently labeled attempts support
a calibrated estimate.

## 5. Calibration and shadow testing

1. Freeze the checkpoint, raw archives and regression labels. Record
   build hash, source run, frame ranges, timing basis and label quality
   in versioned local calibration output. Deduplicate overlapping clips.
2. Decode complete RUSH0003 files with `rush::recording::Replay`.
   Join the original `frames.csv` by frame and verify both timestamps.
   Use its focus column. Automatic archives have no manual Space samples.
   Replay from frame zero. Use clips to review a local event with its
   surrounding full-run evidence.
3. Label incoming and outgoing poses, projectile visibility, relative
   latch motion, landings, damage, shields and falls independently of the
   detector under test. Mark ambiguity. An unfired shot has no observed
   outcome, and a transition can censor a fired shot.
4. Split by whole sessions and runs. Inspected cases are regressions.
   Reserve untouched runs for evaluation after freezing the model.
   Live-27's 345 confirmed shots out of 349 dispatched attempts are a
   selected sample. Start with pooled priors, reliability plots, Brier
   scores and interval coverage by phase and visibility.
5. In shadow mode, run the new estimator against decisions produced by
   the checkpoint controller. Separately run the candidate policy on its
   own prior actions and report the first divergence. Future frames
   cannot prove the outcome of a changed input. Keep recorded key events
   and future observations out of control.
6. Export optional diagnostics for ages, probabilities, uncertainties,
   scenario weights, rejection reasons, risks, old and new decisions and
   deadlines. Preserve default CSV layouts. Freeze deterministic tie breaks
   and parameters for reproducibility.

## 6. Regression contract

Use the [report](../../recordings/live-27/analysis/report.md), [review](../../recordings/live-27/analysis/review.md),
[case list](../../recordings/live-27/analysis/regression-cases.csv), [verification](../../recordings/live-27/analysis/verification.csv)
and [decision differences](../../recordings/live-27/analysis/comparison-differences.csv).
The 11 preservation cases and 18 review rows include overlapping incidents.
Establish independent expectations before converting review rows to tests.

| Run | Preserve | Investigate or measure |
| --- | --- | --- |
| 1 | Safe landings after 2170 and 2801. Transfers at 9316 and 9722. | Mixed pose at 4933 must support holding through 4934 and release at 4937 on this trace. Evaluate 9882 at 984 px/s against measured model support. |
| 2 | Transfer dispatch at 6135 and bounded holds. | Detect the hook near Y 233 and 208 at 6139–6140. Check relative motion from 6141. Include absent hooks, clutter, timeout and the separate damage blink near 6256. |
| 3 | Scheduled release at 9599, safe landing after 8102, Rush transitions. | Hook at X 241, repeated image and 33 px lamp shift. Keep credible flight at 9600 and evaluate the approaching lamp before descent closes. |
| 4 | Jump at 8837, clearance at 8854 and transfer at 9912. | Read about 14% at 8837 and 13% at 8925, then an empty gauge. Preserve the genuine stationary stop during sprite motion. |
| 5 | One action per decision and no retry on repeated 7159. | Compare immediate action with a two-tick advance at 7157, X 685 and Y 399. One tick projects Y 425 while 7158 already shows Y 427. No outcome label exists for the unfired shot. |

Cover duplicates, missing targets, conflicting terrain, overflow, stale
capture, focus loss, F12, key balance and time limits under `tests/unit`
and `tests/integration`.

## 7. Delivery and release criteria

1. Freeze paired replay and timing diagnostics. Isolate hook recall
   and red HP in independently testable changes.
2. Run cadence and critical-track estimation in shadow. Check prediction
   errors, swaps, false tracks and invariance to duplicate observations.
3. Evaluate bounded healing, latch and edge-exit recovery against the
   checkpoint and successful recordings.
4. Evaluate scenarios only near contested decisions. Keep the existing
   beam elsewhere. Compare timing alone, tracking alone and both together.
   Bound buffers and search. Avoid per-frame training.
5. Run [all 44 automatic histories](../FIXTURES.md#run-the-checks),
   formatting, Clippy, locked release tests and targeted fixtures.
   Measure capture age, GPU synchronization, policy time and dispatch
   separately. Compare recording-enabled p99 against 3.564 ms and
   aim for 4 ms processing. Live-28 measured 3.624 ms at p99.

Keep new decisions disabled by default until evidence and latency support
activation. The session gate, F12, focus, freshness, terrain, watchdog,
key and batch safeguards take priority. A live test requires a fresh
explicit request. This plan authorizes no live input, UAC prompt, commit
or push.
