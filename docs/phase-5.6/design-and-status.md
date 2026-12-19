# Phase 5.6 design and implementation status

**Checkpoint `adc26bd` · model schema 2 · through live-35**

Phase 5.6 learns from recorded gameplay, adjusts estimates during a run
and can carry a validated correction into the next attempt in the same
process. All three paths are working. The remaining gameplay work is to
keep a confirmed swing through healing, compare all legal actions on the
same basis and show that better predictions improve survival.

The goal is **700,000 points**. The [training record](../play/results.md#training-record)
is **671,975**. The best of the three [live-35 attempts](../play/results.md#phase-56-training-results)
was **536,805**. This is a checkpoint of an opt-in controller. Phase 5
remains the default.

Use the [full design](README.md) for long-term requirements and the
[workflow](workflow.md) for commands. This document describes the code at
the checkpoint, the evidence behind it and the work still needed.

[Status](#status-by-finding) · [Architecture](#system-design) · [Decisions](#how-a-frame-becomes-a-decision) · [Batch updates](#between-attempts) · [Results](#evidence-at-the-checkpoint) · [Next steps](#remaining-work-in-priority-order)

## Status by finding

| Priority | Finding | Implemented at the checkpoint | Remaining work |
| --- | --- | --- | --- |
| P0 | [High-speed model selection](#landing-at-high-speed) | Recheck current speed, evaluate short descent independently and report unsupported speed. | Fit the entire swing at higher speeds and test uncertainty on new landings. |
| P0 | [Projectile tracking](#projectile-progress-and-contact) | Estimate outbound progress from lamp travel across repeated images. | Handle competing lamps and partial observations with independently tested identity estimates. |
| P0 | [Released flight](#two-different-healing-failures) | Carry an already released trajectory through a short healing occlusion. | Generalize beyond this case. The separate held-swing failure at live-35 frame 10986 is open. |
| P1 | [First-action ranking](#choosing-the-first-action) | Compare immediate and delayed shots over supported gaps and lasers. A clear winner constrains the first beam action. | Include ordinary grapples, marker-only transfers, jumps, holds and releases in a common comparison. |
| P1 | [Attachment confidence](#projectile-progress-and-contact) | Fit two observed motion classes from reviewed contacts. | Estimate the chance of a future catch using independently labeled successes, misses and ambiguous shots. |
| P1 | [Learning across attempts](#between-attempts) | Validate timing, scroll error and marker alignment separately and support rollback. | Demonstrate a useful visibility update and measure next-attempt benefit beyond online adaptation. |
| P1 | [Gameplay protection](#protecting-gameplay) | Replay the current and previous eligible attempts and check development timing contexts. | Add independent protected cases for rare failures and successful recoveries. |
| P2 | [Hazards and rewards](#hazards-and-rewards) | Fit lead margins, pickup geometry, score arithmetic and secondary route value. | Measure detector recall, fit body contact and validate changes to the primary route objective. |

## System design

### What changes and when

| Lifetime | Owner | Inputs | Output |
| --- | --- | --- | --- |
| Offline | [Importer](../../src/calibration/corpus.rs), [fitter](../../src/calibration/fit.rs) and [reviewed examples](../../src/calibration/reviewed.rs) | Whole recordings, actual dispatch edges, independent labels and verified scores | A versioned profile, evidence counts, event windows and a fit report |
| One attempt | [Player and online estimator](../../src/control/learning.rs), [Controller](../../src/control/mod.rs) | Starting snapshot, current scene, capture and observation clocks, original focus and the controller's own history | Updated state and one proposed action per observation |
| One authorized batch | [Play loop](../../src/session/play.rs), [BatchLearner](../../src/model/batch.rs) and [validation](../../src/model/validation.rs) | Verified attempt report, bounded observation history and previous accepted statistics | Retain, update or restore the snapshot for an already authorized next attempt |

```text
Full automatic archives + labels
            |
     import and fit
            |
    validated offline profile
            |
            v
    immutable attempt snapshot <----------------------------+
            |                                                |
scene + clocks + focus                                       |
            |                                                |
  estimate motion and visibility                             |
            |                                                |
  reconcile flight and owned input                           |
            |                                                |
  rank eligible actions and plan                             |
            |                                                |
  one proposal --> session gate --> Space or stop            |
            |                                                |
  annotation worker --> attempt report and observations      |
            |                                                |
  key up, workers finished, verified result                  |
            |                                                |
  authorized successor? -- no --> finish                     |
            | yes                                            |
  propose, replay, validate, retain or roll back              |
            |                                                |
  recheck focus, cancellation and verified restart ----------+
```

The [keyboard gate](../../src/session/play/keyboard.rs) owns dispatch.
Focus, F12, freshness, terrain, screen recognition, key spacing, maximum
hold and the watchdog remain authoritative. A profile cannot change
these controls, grant another attempt or persist elevated privileges.

**Mode selection.** `--phase56 frozen` keeps calibration fixed while
tracking the scene. `online` also adapts during the attempt. `batch`
adds validated carryover. In `shadow`, Phase 5.5 controls input while an
independent candidate learns and logs its proposals. For every mode,
a new attempt starts with a fresh controller, gate and workers. The
program never writes a learned snapshot back into the built-in profile.

### Offline calibration

The importer opens full RUSH0003 archives, joins `frames.csv` by frame
and both timestamps, and checks ordering, completeness and comparable
detector outputs. It records archive, observation and scene digests.
The [scene cache](../FIXTURES.md#scene-cache) stores detections. It
contains no learned controller state. Overlapping clips are useful for
inspection and contribute no extra training observations.

`capture_us` orders images. `observed_us` drives control and deadlines.
The importer reconstructs actual input edges from `key_down` and
`last_key_us` and checks cleanup against `runs.csv`. Those edges can
label a response offline. The policy never receives recorded actions,
key states, future images or final scores.

| Sessions | Role | What can be learned |
| --- | --- | --- |
| live-23–29 | 29 training attempts | Motion, timing distributions, reviewed contacts, health and score arithmetic |
| live-30 | Development | Cadence decay, prior strength, timing checks and short-descent support |
| live-31–32 | Later historical validation | Prediction error and coverage on whole attempts |
| live-33–35 | Inspected regression examples | Reproduction, changed decisions and failure analysis |
| Future untouched sessions | Prospective evaluation | Whether a frozen change improves survival and score |

The [model loader](../../src/model/mod.rs) checks schema, detector
identity, 960 × 740 geometry, bounds and distributions before control
starts. It can read the original schema 1 profile for comparison.
Refitting through live-35 with the split above reproduced the
[built-in profile](../../src/model/default.json) byte for byte.

### Online adaptation

For each eligible observation the estimator first scores the preceding
forecast. It then updates the evidence used for subsequent decisions.
There are 12 timing contexts from two speed bands, ordinary or Rush play,
and three classes of preceding progress. Each predicts four outcomes
for the next observation, namely repeat, one tick, two ticks or at least
three ticks.

```text
recent counts *= exp(-elapsed_seconds / decay_seconds)
recent counts[previous context, observed progress] += 1
forecast = (prior_strength × offline_distribution + recent counts)
           / (prior_strength + sum(recent counts))
```

The profile's speed split is about 691.37 px/s, with six-second decay
and a prior strength of one. These values belong to the current fit.
A repeat informs cadence without creating another pose or confirmation.
Ambiguous progress breaks the forecast sequence. A Rush transition
resets the local estimates.

For a reliable positive advance, compare measured scroll with
`speed × ticks / 60`. Bounded residuals correct the local speed and
noise estimates. Distinct observations showing face, feet and crosses
can refine the feet-to-cross offset from its 20 px prior. A marker-only
estimate cannot train itself. The local offset resets when the marker
disappears.

## How a frame becomes a decision

### Landing at high speed

A fit created when the hook latched can lose support during descent.
The full [swing model](../PHYSICS.md#motion-model) covers 584–977 px/s.
The [short forecast](../../src/physics/descent.rs) estimates remaining
time to floor from three distinct descending poses, measured chandelier
travel and a lookup by foot height. It requires matching motion, a
visible face and validated high-speed support. Its current upper speed
is about 1,002.90 px/s.

The [gap evaluator](../../src/control/planner/window/gap.rs) considers
the short forecast independently when the full fit is missing or the
current speed is outside its range. If both supply landing intervals,
the controller widens the uncertainty to cover both. It still needs a
measured surface or gap. If neither forecast supports the speed, the
diagnostic is `unsupported-speed` before target checks.

The [25 reviewed landings](../../src/calibration/landings.csv) comprise
nine training, nine development and seven later examples. The interval
covered all nine development and all seven later landings. This limited
sample supports the short descent only. A future full swing fit needs
independent high-speed launches, release times and visible landings.
Transfers that interrupt the landing leave that outcome unobserved.

### Projectile progress and contact

The [hook tracker](../../src/control/belief.rs) uses displacement of a
single unambiguous moving chandelier to test rising projectile candidates.
It estimates elapsed game ticks from lamp displacement, then checks
scroll and projectile residuals against the fitted spread. Wall time
still ages the shot and enforces deadlines.

For live-34 run 1, frames 7058 and 7059 showed the same hook at
`(453, 244)`. At 7060 the lamp had moved from X 537 to X 522.
At 717 px/s that motion rounds to one tick. The learned outbound step
of `(+38, −28)` predicts `(491, 216)`. The measured hook at
`(491, 218)` supports holding. Replay confirms settling at 7063.

For visible contact, [the fitted classifier](../../src/model/measured.rs)
compares two distinct hook observations relative to their lamp.

```text
relative_x = hook_x - lamp_x
error = hypot(change in relative_x, change in hook_y)
contact evidence = (settled_count + 0.5) / (settled_count + flying_count + 1)
```

Each of [20 reviewed transfers](../../src/calibration/contact_labels.csv)
contributes one outbound and one settled pair. Fourteen transfers entered
training, two development and four later checks. The training separator
was 2.236 px of relative motion. The two bins yield smoothed settled
frequencies of 96.7% and 3.3%. Row, width, offset, direction and target
checks still apply in recovery. A hit in the simulator or a high
classifier score cannot establish a fresh latch by itself.

A future attachment model needs separate outcomes for dispatched hits,
misses, obscured contacts and interrupted shots. Include wrong lamps,
projectiles crossing the lamp row, and persistent ropes after release.
An unfired shot has no observed success label.

### Two different healing failures

The recovery code distinguishes physical flight, visibility and the
state of Space. These two cases exercise different paths in
[flight continuity](../../src/control/flight/continuity.rs).

| State at loss of pose | Evidence available | Current authority |
| --- | --- | --- |
| Already released | Owned swing, prior measured exit, recent healing, unexpired fit and recent full pose | `coast_hidden` can preserve flight by waiting. New measured height and a visible target are required to evaluate another shot. |
| Still holding a confirmed swing | Measured hook, expected clipping, cross motion, previous support, pose and original deadline | `reconcile` and `continue_swing` can maintain the existing hold, release or reject recovery. A failed recovery can still clear flight history. |

**The released-flight case passes in live-34 replay.** Run 2 lost the pose
at 7587. Replay coasts through 7587–7588 and uses descending crosses to
propose a transfer at 7599. The alternate attachment remains unverified.

**A held swing still fails in live-35.** Run 2 exposed a gap in how
evidence passes from the visible hook to healing markers.

| Frame | Measured evidence | Recorded response |
| ---: | --- | --- |
| 10967 | HP rises from 21 to 31 | Healing begins during the jump |
| 10984 | Hook clips at X 223, marker is rising | Hold |
| 10985 | Same hook position repeats | Hold without another confirmation |
| 10986 | Hook exits, fresh rising marker remains aligned, feet last seen 163 ms ago | `Release / lost-player` |
| 11025 | Laser visible, HP falls from 30 to 20 | Damage recorded |

At 10986 the swing weight was 0.958229. The marker was distinct and
aligned, but the overlap flag was false. While the hook is visible, the recovery path can
return immediately without establishing marker continuity. After exit,
the recorded evidence failed the conditions for using the marker.
[Controller recovery](../../src/control/mod.rs) then suspended control
and cleared the flight. The decision preceded the scheduled deadline by
254.311 ms and the actual key-up by 252.393 ms. The swing weight shares
history with the flight state, so treating it as independent proof
would overstate confidence.

**Proposed next change.** Accumulate distinct marker evidence while the
hook remains visible. Keep its age and residuals independent of which
measurement currently justifies the hold. On expected clipping, combine
that history with measured exit, trajectory support and contradictory
evidence. Only preserve an existing owned action within its original
deadline. Keep a plausible released trajectory when support for holding
expires. Log which evidence failed. Require safe release on contradiction,
expired evidence, deadline or a gate stop. No recording can establish
whether a longer hold would have prevented the later damage.

### Choosing the first action

[Flight](../../src/control/flight.rs) checks the current input, launch
history, cooldown, target and flight evidence. For eligible transfers,
[the simulator](../../src/physics/projectile.rs) sweeps the hook relative
to the moving lamp. It checks immediate and delayed launches under the
same distribution of response times. The profile assigns approximately
41.1%, 53.2% and 5.7% of the first visible responses to ticks 1, 2 and 3.

The [ranker](../../src/control/planner/rank.rs) distinguishes core
coverage, possible coverage and unresolved continuation. Core coverage
requires a well-supported interception and compatible continuation.
Possible coverage includes marginal contacts. Misses retain their
weight. Waiting includes the next distinct observation after repeats
and the remaining opportunity to launch.

```text
value = core coverage - cost of missing × (1 - possible coverage)
```

This is the initial comparison for supported gaps and lasers. The
ranker discounts launches outside learned support and accounts for
position error and unresolved contact geometry. A clearly better wait
can veto an ordinary launch. A last plausible shot can win over a
measured fatal gap when waiting leaves no remaining opportunity.
Overlapping evidence generally preserves the ordinary recommendation.

| Replay case | Immediate | Delayed | Decision |
| --- | ---: | ---: | --- |
| Live-34 run 1, 3983 over laser | 94.25% core | 29.98% core | Advance transfer by one observation |
| Live-34 run 3, 10582 over fatal gap | 41.07% possible, zero core | Zero possible | Spend the last legal attempt |

These are weighted geometric scenarios. Neither percentage predicts
the actual catch rate. The eight-wide, two-second
[beam search](../../src/control/planner.rs) respects a decisive first
shot and avoids charging the same missed opportunity twice. Each new
observation starts another decision.

**Remaining design.** Generate candidates from actual legality before
applying predicted utility. Bring ordinary and healing transfers, first
grapples, jumps, holds and releases into the same comparison. For each
possible first action, keep that action fixed across scenarios until a
new observation permits branching. Track fatal risk, damage, unresolved
outcomes and surviving reward separately. Preserve the current fallback
when evidence cannot distinguish alternatives. Compare changes against
both successful catches and deliberate waits.

### Hazards and rewards

The [hazard review](../../src/calibration/hazard_labels.csv) contains
14 damage sequences. Training checks found eight laser and five obstacle
examples with 17 and 20 negative controls respectively. Both fitted lead
margins are 16 px. The controller uses the margins to assess risk near
arrival. In live-34 run 1 it can also evaluate a laser jump at 4106
after two compatible grounded observations during a blink.

These samples were selected around contact. They cannot measure general
detector recall. The CUDA segmentation kernels are unchanged. A new
review should include independently sampled clear frames, missed
obstacles, overlapping rabbits, lasers, shielded contacts, blinks and
Rush transitions. Evaluate onset time and track identity as well as
per-frame presence.

Score reconstruction gives 100 points per metre, 50 per gold coin and
5 per silver coin. It matched 51 of 52 available score rows. Live-27
run 2 differed by 100 points. The [route model](../../src/control/planner/world.rs)
counts a pickup once and uses calibrated values for HP reserve, drain,
pickup height, magnet and Rush yield. Magnet and Rush estimates are
observed associations. Their causal value is unresolved.

The primary route utility and immediate-launch priority still come
first. The calibrated value breaks ties. An earlier experiment that
replaced the primary utility displaced **638 previously confirmed
presses** across 50 recordings. Before trying another replacement,
evaluate changes in survival, HP use, timing and additional pickups
separately, with matched decisions and neighboring successful shots.

## Between attempts

### Proposed changes and acceptance

The [annotation worker](../../src/session/play/annotations.rs) keeps
normalized scenes, both clocks and focus in a bounded in-memory history.
It records separate timing blocks of up to 120 eligible observations.
The implementation caps history at 38,400 frames and timing statistics
at 320 blocks. Raw frame archives remain on disk for later replay.

The learner requires a complete stationary result, verified score,
released key, valid summary and another authorized attempt. The caller
also checks focus and cancellation. Reports arrive in order and can
only be submitted once. A terminal attempt still produces a report.

1. **Measure the active model.** Replay the attempt causally after
   key-up. If an earlier update is active, compare it with the offline
   prior. Supported deterioration can restore the prior and clear the
   accumulated evidence.
2. **Propose from the prefix.** Use the first half of the timing blocks.
   Limit each run's influence, retain accepted sufficient statistics and
   recompute from the original prior. This prevents feeding a posterior
   back into its own training data.
3. **Score on later blocks.** Run the same estimator as live play.
   Compare candidate and active losses on paired blocks. Remove changes
   without independent support, then replay the combined candidate.
4. **Check behavior.** Reject changed protected traces and harmful
   changes to supported development timing contexts. Keep the incumbent
   if evidence is uncertain. Save the accepted or retained snapshot ID.
5. **Recheck authorization.** A valid update cannot initiate play.
   Each repeat still needs focus and the same verified training result.
   A fresh controller receives only the new starting snapshot.

| Parameter family | Proposal statistic | Loss on later blocks |
| --- | --- | --- |
| Cadence | Bounded counts by context and progress | Multiclass Brier loss of the previous forecast |
| Motion uncertainty | 95th percentile of absolute scroll error | Quantile loss at 0.95 |
| Healing alignment | Median feet height minus marker height on measured overlap | Absolute offset error |

For each metric, compute the mean paired block loss difference
`candidate − active`. The current rule requires four or more paired
blocks and `mean + 1.96 × standard_error < 0` for improvement. A
combined change needs supported improvement with no supported worsening.
The interval is an approximate screening rule. Adjacent blocks from
one run can be correlated. Independent whole runs are still needed for
claims about generalization.

### Protecting gameplay

[Validation](../../src/model/validation.rs) regenerates proposals from
the active and candidate snapshots with no recorded key inputs. It
checks press and release balance, latched hold deadlines, event counts
and a digest of action, state, confirmation, reason and deadline.
A promising candidate must preserve the trace of the current attempt
and, when available, the previous eligible attempt in the batch.

This design can accept a better estimate while preserving behavior on
known trajectories. It has two limits. A repeated mistake can pass,
and a useful action change on a protected frame is also rejected.
The live guard does not load the entire historical corpus. An
independent set of reviewed successes, known failures and negative
controls is still needed for policy changes.

Keep any relaxation of trace equality in offline evaluation first.
Separate cases that must remain identical from cases with a permitted
range of actions. Label the permitted behavior before running the
candidate. Confirm a real gameplay improvement on new authorized runs
before making a performance claim.

## Evidence at the checkpoint

### What the tests establish

| Check | Scope and result |
| --- | --- |
| Routine tests | 201 passed, including the 44 fixed recordings and six supplementary live-33 and live-34 CLI replays |
| Historical Phase 5.5 comparison | 47 attempts through live-33, all 3,387 confirmed shots and all stationary stops preserved |
| Version 2 against version 1 in the same mode | 53 attempts, 464,064 frames, 8,354,110 detections. Each mode changed 42 action rows, displaced two unconfirmed presses and preserved confirmed shots and stops |
| Chronological replay | All 53 attempts reproduced. The actual three live-35 starting snapshots and model transitions also reproduced |
| Live-35 | 488,775, 536,805 and 434,810 points. All 282 shots received controller confirmation. One held swing ended prematurely. The gate recorded 498 balanced press and release pairs |
| Runtime | With recording enabled, 31,530 armed live-35 observations had a pooled processing p99 of 2.798 ms. This measures observation to processing completion, excluding upstream capture latency |

The two comparisons protect different decisions. At live-34 run 3,
Phase 5.5 proposes a press at 7114. The live Phase 5.6 press was at 7115
and confirmed at 7123. The [comparison procedure](workflow.md#compare-and-reproduce)
retains the earlier reference for the original 47 attempts and compares
the corresponding Phase 5.6 modes over all 53.

The first changed rows in batch mode were live-26 run 5 at 4372 and
live-34 runs 1–3 at 3983, 7599 and 10582. At 4372 the candidate attempts
an extra transfer over a shielded laser. Its outcome needs verification.
Both versions reproduce the live-35 early release. Strict replay guards
previous confirmations and stops, with no guarantee that every release
or new press is correct.

### Does learning help?

The [evaluator](../../src/calibration/evaluate.rs) scores the preceding
distribution against measured progress on eligible observations. The
table gives pooled multiclass Brier loss for the version 2 comparison.
Lower is better. This measures timing accuracy only.

| Sessions | Forecasts per mode | Phase 5.5 | Frozen | Online | Batch |
| --- | ---: | ---: | ---: | ---: | ---: |
| live-31–32 | 84,682 | 0.203135 | 0.250769 | 0.192977 | 0.192977 |
| live-33 | 26,120 | 0.146422 | 0.171613 | 0.138451 | 0.138451 |
| live-34 | 23,487 | 0.235205 | 0.267118 | 0.223245 | 0.223245 |
| live-35 | 27,522 | 0.254159 | 0.305027 | 0.241683 | 0.241683 |

**Online adaptation improved timing on every group shown.** Frozen
Phase 5.6 scored worse than Phase 5.5. Carrying calibration across
attempts produced no additional timing gain on these sessions.
Motion uncertainty is evaluated with a different loss.

In the 53-attempt chronological simulation, 37 updates were accepted.
All 37 adjusted motion uncertainty, three also adjusted cadence and
none promoted a visibility change. There were 12 terminal attempts,
two uncertain outcomes, one ineligible result and one rollback.
The learner resets at each new session. These counts describe offline
simulation of one policy over historical images.

In the actual [live-35 batch](../play/results.md#phase-56-training-results),
run 1 improved the scroll quantile loss on 40 later blocks with no
changed decisions. Its update took 178.252 ms after key-up. Run 2
started with the updated scroll error of 2.2424 px, down from 2.2641 px.
It retained that estimate after a 302.095 ms check, and passed the same model to run 3.
Neither timing nor marker alignment changed. The higher score in run 2
alone cannot establish a benefit from the update.

## Remaining work in priority order

| Order | Change | Evidence needed to call it complete |
| --- | --- | --- |
| 1 | Preserve credible marker evidence through a clipped hook exit. | Address live-35 run 2 at 10986 without extending the original deadline. Keep the separate jump-tap cases at 11098 and 11147, genuine detachment, absent markers, repeats and previous successful releases as controls. |
| 2 | Extend measured motion and visibility coverage. | Review new high-speed landings, competing lamps, failed contacts and occlusions by pose. Report coverage, abstentions, false confirmations and error by session. |
| 3 | Finish first-action ranking. | Compare the same legal alternatives under shared scenarios. Audit every earlier press, skipped opportunity and changed release. Verify that a predicted target alone cannot fire. |
| 4 | Validate each source of adaptation. | Compare frozen, online-only, timing carryover, motion carryover, visibility carryover and the combined model on later whole attempts. Report both next-run loss and behavior changes, including rejections and rollback. |
| 5 | Improve hazard detection and route value. | Measure misses and false positives on independent scenes, then compare survival and score separately. Preserve confirmed shots and ensure pickups and damage are counted once. |
| 6 | Audit the remaining numeric rules. | Trace each gameplay threshold to labels, a fitted parameter or an explicitly justified fallback. Keep safety rules, layout contracts, unit conversions and engineering budgets outside model control. |

The [inventory generator](../../src/calibration/inventory.rs) lists numeric
expressions for review. It cannot decide which are justified. Examples
still needing review include pose eligibility in [Flight](../../src/control/flight.rs),
the [marker handoff](../../src/control/flight/continuity.rs), the
[projectile envelope](../../src/physics/projectile.rs) and primary
[route preferences](../../src/control/planner/world.rs).

### Reproduce or review a change

- [Offline workflow](workflow.md) covers import, fitting, matched evaluation and journal replay. The [fixture catalog](../FIXTURES.md) explains the difference between routine tests and the full history.
- [Flight and learning logs](../play/data.md#phase-56-learning-logs) describe the clocks, model IDs and decision fields. Start the live-35 investigation with the [release timeline](../play/results.md#live-35-healing-release).
- [Controller cases](../../tests/unit/control/phase56.rs), [model and rollback tests](../../tests/unit/model.rs) and [recording tests](../../tests/integration/phase56.rs) cover the implemented behavior.
- The local checkpoint reports are under `recordings/phase56/checkpoint35/`. Read `refit/report.json`, `comparison/metrics.json`, `comparison/changes.csv` and `comparison/journal.json`. The original [live-35 session](../../recordings/live-35/runs.csv) and reports stay local.
- A future live test needs a fresh request. The [project workflow](../../AGENTS.md#workflow) keeps persistent model selection, a normal gameplay commit and a local checkpoint separate.
