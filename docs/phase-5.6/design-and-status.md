# Phase 5.6 design and implementation status

**Schema 14 · future transfer opportunities**

The [WAIT comparison](numeric-rules.md#schema-14-wait-risk) now charges
the chance of reaching the fatal coast without an executable shot.
Online and Batch recover the recorded transfers in live-34 run 3 at
10285 and live-38 run 3 at 10989. The controller holds through the
recorded latches at 10296 and 10999. Frozen recovers the first and
already fired at the second. The overlap rule keeps the existing
window-transfer proposal in both cases. Schema 12 timing protections
remain disabled.

Against schema 13 the [78-run check](workflow.md#schema-14-wait-risk)
found no displaced presses, lost confirmations or changed stops in
any mode. Ten historical guard failures persist across modes, all
present in schema 13. Relative to schema 12, Online and Batch still
displace 11 confirmed press frames each and Frozen displaces six.
The strict historical check therefore remains unsuccessful.

**Schema 13 · transfer timing**

The [current comparison](numeric-rules.md#schema-13-transfer-timing)
can advance an upcoming launch or defer an existing one. Independent
last-resort and marginal rescues retain their reasons when the models
agree. The fitted probabilities and forward landing check are unchanged.

The 78-run strict comparison against schema 12 **failed**. Online and
Batch each displaced 13 confirmed press frames, with 10 earlier shots
and three deferrals. Frozen displaced seven. There were no changed
stops. In Online replay, live-34 run 3 and live-38 run 3 still had no
replacement press at the original confirmation frames 10296 and 10999.
In live-33 run 3 the earlier press released one frame before the
recorded confirmation. The recorded hook can still appear after a
different input, so it cannot validate the new timing. The three
live-42 rescue decisions below remain unchanged from schema 12.

**Schema 12 · paired gap risk and forward landings**

The [paired comparison](numeric-rules.md#schema-12-gap-comparison)
uses the same delay and trajectory variations for both choices.
The forward landing check excludes negative travel. In the
[78-run comparison](workflow.md#schema-12-gap-comparison), the first
transfer in each six-frame sequence was as follows for Online and Batch.

| Variant | live-42 run 4 | Run 7 | Run 10 |
| --- | ---: | ---: | ---: |
| Schema 11 | None | None | None |
| Paired only | 10169 | 11585 | 10006 |
| Forward only | None | 11586 | None |
| Both | 10169 | 11585 | 10006 |

All three variants preserved every previously confirmed catch and stop
in Frozen, Online and Batch. Frozen already fired at 10006 in run 10.
The paired variants also restored the recorded catch at 10689 in run 1
for Frozen. The original footage shows no shot at the three new rescue
times. Contact and survival there require new live evidence.

**Schema 11 · response and attachment probabilities**

The [shot predictor](numeric-rules.md#schema-11-shot-probabilities) and
the measured fatal-gap comparison use the same probability model.
The [retrospective check](workflow.md#schema-11-shot-probabilities)
includes the five manual runs. Among the 6,755 scored shots, false
MISS predictions fell from 27 to 1 and false HIT predictions rose
from 11 to 13. Only 19 recorded misses had a visible lamp. These
estimates describe selected shots and have limited support for shots
the historical controller declined.

All 78 complete automatic controller replays retained the same actions
as schema 10. At live-42 run 6 frames 13018 and 13253, nominal SHOT loss
fell from 100% to 6.71% and 4.50% respectively. Both were held catches.
The overlap rule still selects WAIT at the three late opportunities
in runs 4, 7 and 10. No new live score was measured.

**Schema 10 · launch geometry**

The [launch calibration](numeric-rules.md#schema-10-launch-geometry)
uses all 78 attempts through live-42. Leaving out one session at a time
reduced the 95th percentile of maximum endpoint error from 8.58 to
4.52 px versus the previous projection. The [decision checks](workflow.md#schema-10-launch-geometry)
still show WAIT in live-42 runs 4, 7 and 10. The uncertainty ranges
overlap at the critical decisions. Improved trajectory accuracy alone
did not recover these opportunities.

**Schema 9 · transfer risk**

The [fatal-gap comparison](numeric-rules.md#schema-9-transfer-risk)
uses measured world-step response times and compares a shot now with
waiting for another usable observation. The [replay checks](workflow.md#schema-9-transfer-checks)
cover the high passes at live-41 run 2 frame 12329 and live-42 run 8
frame 9248. Both recordings show the hook passing above the lamp while
Space remains down. The candidate waits at both frames. A later catch
and its effect on the score remain unobserved.

**Schema 8 checkpoint · offline comparison through live-40**

The [released-flight and damage-blink changes](#live-40-follow-up)
use the existing CUDA detector and calibration coefficients. The
[threshold review](threshold-review.md#schema-7-follow-up) records the
preceding changes. The original 63 attempts through live-38, the two
live-39 cases and the newest live-40 recording total 587,111 observations.

The goal at this checkpoint was **700,000 points**. The [verified record](../play/results.md#training-record)
was **671,975**. [Live-40](../play/results.md#live-40) used schema 7.
Phase 5 remains the default.
See the [full design](README.md), [offline commands](workflow.md) and
[earlier checkpoint](#evidence-at-the-checkpoint).

[Live-40](#live-40-follow-up) · [Live-39](#live-39-follow-up) · [Live-38](#live-38-follow-up) · [Live-37](#live-37-follow-up) · [Live-36](#live-36-follow-up) · [Earlier findings](#status-by-finding) · [Architecture](#system-design) · [Decisions](#how-a-frame-becomes-a-decision) · [Batch updates](#between-attempts) · [Schema 3 validation](#schema-3-validation)

## Live-40 follow-up

The original run scored 157,940. The controller released at its
scheduled observation 4059 and discarded the swing at 4060 while the
crosses were still visible. A linear extrapolation from two rising shoe
positions overshot the apex. Waiting for a forward chandelier before
accepting evidence also excluded the frame just before it entered view.

[Schema 8](../../src/control/flight/visibility.rs) follows the measured
healing marker across key-up using the current swing and the calibrated
timing interval. The original swing, the last distinct marker and
whether Space is held all have separate clocks. An unavailable pose can
end an unsupported hold without discarding the cooldown or replenishing
a spent attempt. A prediction alone permits waiting only. Actual
descending measurements on a current lamp enter the normal planner.

| Recording | Decision in replay |
| --- | --- |
| [4059–4065](../../recordings/live-40/analysis/run-01/review-3980.csv) | Release as scheduled. Preserve the swing across the apex while waiting for the next measured lamp. The repeated marker at 4064 supplies no new motion. |
| [4076](../../recordings/phase56/fix40/live40-diag.csv) | Propose a transfer with the marker at Y 378 and lamp at X 603 above the laser. No response to this new shot exists in the archive, so release safely at 4080. |
| [4181–4194](../../recordings/live-40/analysis/run-01/frame-4194.png) | Track the moving lip during the damage blink. The first chandelier appears at 4189. Two matching observations support jumping at 4190. Release the tap at 4194 without assuming takeoff. |

The two changes are tested independently. A second replay retains the
original schema 7 decisions through 4176 and then checks the new blink
logic on that state. No recorded key transitions are used as policy
inputs. The timeline after 4076 is evidence about controller behavior
on historical images. An alternate catch, landing or score remains
unverified. See the [offline evaluation](../../recordings/phase56/fix40/report.md).

Across 4,312 paired release windows, hiding the body for three
observations reduced losses of swing identity from 4,103 to 438.
In the unmodified 66 attempts, the changed controls were the two
live-40 opportunities, another late-lamp jump at live-28 run 2 frame
3761 and a one-frame delay at live-33 run 2 frame 1114. The preceding
key-up in that last replay was only 59.284 ms earlier. Honoring the
60 ms spacing moved the tap to 1115. No earlier confirmed catch or
stationary stop was lost.

## Live-39 follow-up

Each press creates one [pending trajectory](../../src/control/flight/shot.rs).
The controller updates it before branching on pose visibility. It tracks
the original action, clock and lamp plus the last distinct hook and
lamp pair. An outbound hook can cross the lamp row while still moving
toward its target. An occluded or repeated observation consumes time
without supplying a motion sample. A measured triple on a consistent
moving lamp is required for a new latch. A rejected pending shot cannot
fall through to the old height-only recovery.

| Original event | Schema 7 replay |
| --- | --- |
| Run 1, transfer at 5989 with only two markers by 5990 | Retains the measured projectile and confirms at 5996. Rush appears at 5998. The observed wipe ends the hold at 6005. |
| Run 2, confirmed swing and first marker at 2358 | The prior ascent and fitted curve support continuity. Both projected landing spans are clear on the measured floor. The key goes up at the original time as a planned release and the recorded landing at 2390 is preserved. |
| Run 2, grapple at 5801 | Holds at 5804 despite the missing pose. The hook is still moving right and upward. It settles at 5806 and confirms at 5808. With no support remaining on the old trajectory it releases at 5826. |

The original key-ups at 5990 and 5804 remain the first input differences
for their respective runs. The later confirmations describe how the
controller interprets the same historical pixels. A different landing,
survival time or score requires new gameplay.

The [reviewed labels](../../recordings/phase56/fit40/review.md)
trace every delayed high-hook sample to the first measured projectile.
The median transfer response stayed at 23.805 ms. Its p99 changed
from 59.008 ms to 38.495 ms measured from dispatch. Decision bounds
use observation-to-observation timing instead. The [workflow](workflow.md#schema-7-calibration-and-sensitivity)
describes both clocks and the masked-pose study.

## Live-38 follow-up

Run 6 lost two different forms of support while healing hid the
player. Both observations were pixel-identical to their predecessors.

| Observation | Cause | Correction |
| --- | --- | --- |
| [2889](../../recordings/live-38/analysis/run-06/frame-2889.png) | A clipped component moved only three pixels before repeating. The old short motion test required five pixels across three observations. The repeated component counted as missing and key-up came 284.3 ms early. | The [attachment estimator](../../src/control/belief/attachment.rs) recognizes an unchanged measured hook on the same lamp after verified motion. The 13.577 ms repeat consumes support time. It cannot renew contact or advance a latch. |
| [2979](../../recordings/live-38/analysis/run-06/frame-2979.png) | An outgoing projectile crossed the lower search boundary during a heal. The next image repeated 12.518 ms later. A pending shot required another lamp advance, so Space went up after 33.221 ms. | The [launch check](../../src/control/flight/grapple.rs) can retain an existing press through its first repeat with a measured lamp advance since launch, consistent markers and the original latency bound. Only ordinary settling observations can confirm the shot. |
| [Training card](../../recordings/live-38/analysis/run-06/post-run.png) | On the second leading 1 the middle column contained 11 lit rows where the original test required 13. | A narrow digit can also qualify through a top flag with two adjacent uninterrupted right stem columns. The title, button, result stability and focus checks still apply. |

The [CUDA detector](../../kernels/scene.cuh) now measures hook components
across the [whole playfield](../play/controller.md#hook-recognition-across-the-playfield).
The body on 2978 and 2979 occupied 28 × 26 px, but the old search saw
only 20 × 11 px. The recovered center (363, 350) uses the same object
type and geometry as the later measurements. Run 2 also has genuine
hooks at (363, 389) and (363, 403), entirely below the old boundary.
The [pixel regressions](../../tests/integration/hook.rs) cover all
three cases, separate candidates, clutter and missing evidence.

The [tracker](../../src/control/belief.rs) checks the launch time and
pose, lamp association, measured displacement and fitted spread. An
outgoing projectile can support an existing shot. A repeated observation
consumes the original time budget without providing independent motion.
Neither a prediction nor an outbound measurement can establish contact.
The controller needs distinct settling observations at the lamp.
At entry, a projectile can still approach by one measured horizontal
step. The final pair must move left with compatible lamp-relative
displacement. A visible lamp moving away contradicts a catch even
if all three hook centers land on the expected row. A Rush streak can
obscure the lamp after a measured contact. Predicted marks cannot
supply that measurement.

Replay keeps the first swing to its scheduled release at 2907. For
the second shot it observes further travel at 2980 and three
distinct settling samples at 2981–2983. After the visible hook, pose and
healing marker disappear on the old trajectory, it releases at 2999.
The actual inputs first diverge at 2889. Later observations can test
the controller's response to this image sequence, but cannot show how
long a different hold would have kept Ade alive.

### Detector and calibration checks

The fresh comparison covers 10,180,986 objects. It preserved all
10,083,034 non-hook marks and all 95,029 previously detected hooks.
The full-component search added 2,923 hook observations and shifted
604 centers to account for previously clipped pixels. The [Rush
review](../../recordings/phase56/fix38/rush-check/README.md) covers
nine observations where a horizontal streak obscured part of the hook.
Live-30 run 4 frame 4445 provides a different check. The hook was
already on the lamp row but still 221 px from the lamp horizontally.
The tracker recognizes outbound motion and waits until 4453 to confirm.

Restoring early measurements changed the mixture of observed shots.
Pooling grapples and transfers estimated a rise of 35 px per tick.
The [transfer fit](../../src/calibration/fit.rs) uses only transfer legs
whose horizontal travel agrees with the measured speed. Their median
rise is 26 px per tick with a 5 px residual allowance. Tracking uses
this estimate. The [intercept simulation](../../src/physics/projectile.rs)
already has a pose-specific slope. Applying the change in pooled median
again delayed the successful frozen-policy transfer at live-38 run 4
frame 5523. Schema 6 retains the conditional slope.

A second check compares decisions with the original binary on its
own raw measurements. Live-38 run 5 briefly lost the lamp association
as the projectile snapped to the row. The tracker now retains a lone
measured lamp for checking settlement even after it has moved behind
the firing range. The repeat at 9371 contributes no motion. The next
distinct position confirms the shot at 9372.

In live-37 the online estimate now agrees with frozen mode at 6719,
two observations earlier than the previous online estimate. The three
distinct measured lamp-minus-hook offsets were 52, 53 and 53 px during
Rush. Frames 6717 and 6720 repeated. The eventual deadline and every
action in the attempt stayed the same.

In live-36 run 2 the recorded policy fired at 5129. Frozen had waited,
so the replay showed one unassociated projectile near the launch origin
at 5130. The [planner](../../src/control/planner/rank.rs) preserves
eligibility only for a distinct measured descent, with full pose,
an unused transfer and an unambiguous current lamp. It rejects a rising
pose such as live-35 run 2 at 8040, an active hook, conflicting geometry
or multiple candidates. The candidate cannot create a new opportunity.
Online and batch still fire at 5129 and hold through 5130.

The GPU returns a single measurement for each coin counter. The
[offline review](workflow.md#detector-migration) covers every readable
and missing count. All 61 independently recorded totals match the
calibrated score equation. The two sessions with a missing total
remain excluded from this count. There were no changed counter readings
in live-37 or live-38. The eight earlier counter decreases detailed
[below](#counter-readings-and-transitions) remain visible in the report.

The [offline report](../../recordings/phase56/fix38/final/report.md)
records 284 passing routine tests, 415 passing protected checks and
exact replay of the 63-attempt journal. No previously confirmed shot
or stationary stop was lost. Compared with the original executable
and original measurements, frozen and online policies each changed
40 action rows, all in the two run 6 healing intervals. With both models
on the new detector, frozen also restores 49 rows of the live-36
transfer described above. No fresh live outcome has been measured.

## Live-37 follow-up

The last grapple latched at 7049 and released at 7085. The controller
tracked the approaching lamp but the ordinary transfer cue never
opened. At [7103](../../recordings/live-37/analysis/run-01/frame-7103.png)
a delayed shot still had core coverage. At
[7105](../../recordings/live-37/analysis/run-01/frame-7105.png)
the lamp had moved another 29 pixels after a repeated image. Both
alternatives had only marginal coverage. The old comparison added
the unresolved weight of both actions to its uncertainty, so the
overlap fallback kept waiting. After another repeated image the lamp
moved 29 pixels again. No simulated interception remained at 7107.

The [gap forecast](../../src/control/planner/window/gap.rs) now keeps
the set of first-visible response ticks that intersect for each
candidate delay. The [ranker](../../src/control/planner/rank.rs)
may override an undecided wait only on a measured fatal gap after
a multi-tick advance with a supported full descent. There must be
no core alternative, no unsupported immediate continuation and no
response time that a later shot recovers. After allowing for motion
error, immediate coverage must exceed half the response weight and
every delayed shot must retain less than half. This is a policy
preference for preserving opportunity. Coverage does not estimate
attachment probability.

At 7105 the immediate shot retained 94.25% of the response weight.
Even the best later launch retained only 41.07%. The cadence-weighted
waiting average was 32.67%. The controller now proposes one
`marginal-transfer` at 7105, holds through the repeat at 7106 and
does not retry. The old recording has no projectile for the new
shot, so replay cannot establish whether it would have caught.

The [annotation tracker](../../src/tracking.rs) also had a separate
identity problem. Projecting the last velocity across repeated images
shifted associations by one coin in the moving grid. An independent
scroll estimator now measures translation on the current frame before
matching. The forward lamp keeps one annotation ID across 7098–7107.
The controller uses its own tracking history throughout.

## Live-36 follow-up

All 245 routine tests and 240 protected checks passed. Fresh CUDA
replay covered 498,095 frames and 8,984,912 objects. The only changed
actions against schema 3 were five holds and one release in live-36
run 3. Every previous press, confirmation and stationary stop was
preserved. The 56-attempt chronological replay and the three recorded
live-36 snapshots reproduced exactly.

### Healing with no supported swing fit

In [run 3](../../recordings/live-36/run-03/flight.csv), the controller
fired at 3306 and confirmed at 3313. Raw speed was 536 px/s, below the
584 px/s lower limit for a fitted swing. The online correction gave
646.71 px/s. Subsequent hook and chandelier motion covered 212 px in
317.386 ms. This supports a local speed estimate near 668 px/s, but
those observations were unavailable at confirmation. Substituting the
later speed would also change the release schedule.

HP rose from 81 to 91 at 3324. After the hook exited, two distinct
observations showed Ade's face, feet and healing crosses rising together.
At [3339](../../recordings/live-36/analysis/run-03/frame-3339.png)
the visible crosses kept rising while both body measurements disappeared.
With no curve to compare against, the old alignment check failed.
The floor started at X 277 and the fallback for an exposed gap could
not apply. Actual key-up came 82.483 ms early.

The [measured recovery](../../src/control/flight/continuity.rs) retains
the two observations independently of the optional fit. It applies
only after a confirmed, owned swing and measured hook exit. Fresh
crosses must keep rising within the fitted movement budget. An unchanged
image can consume the grace period once without refreshing the last
observation. Weak or conflicting support ends the hold. This evidence
cannot supply a landing, a target or a new shot.

On replay the controller holds at 3339, uses grace at 3340, holds
through 3343 and releases at 3344. That is the first observation after
the original 640 ms deadline. In the recorded run Ade landed at 3379
without immediate damage. Testing the alternate hold's actual outcome
requires new play.

### Counter readings and transitions

The [CUDA reader](../../kernels/hud.cuh) checks the center crossbar,
open sides and continuous stems in the observed digit columns. The
old silver reconstruction added 40 points because it read 1,530 as
1,538 after frame 11491. Run 2 exposed a narrow 3 resembling 1.
Inspection of temporary gold reversals also found a wide 1 resembling
3 and a closed 8 resembling 6. The score-card reader remains independent.
[Full-resolution checks](../../tests/integration/gameplay.rs) cover both
plates and all three final totals.

At the live-36 checkpoint, all 55 available verified scores agreed with
the revised final counters.
In live-36, the number of decreases between adjacent readable counter
values fell from 276 to zero. Across the whole corpus it fell from
3,926 to eight. The remaining two gold and six silver decreases occurred
in live-25 and live-26. The [counter audit](workflow.md#prepare-the-corpus-and-fit)
is a consistency check. Correct final totals cannot verify every digit
in intermediate frames.

The [gauge filter](../../src/control/gauge.rs) treats a returning HP
bar as unknown until the upward sweep stops on distinct observations.
This excludes the transient readings beginning at run 1 frames 4262
and 8143, run 2 frame 9779 and run 3 frame 6900. The stabilized values
were 66, 37, 16 and 57. The clip trigger and offline labels use the
same rule. Raw gauge values remain available in the frame logs.

The [independent controls](../../src/calibration/evaluate/guards.rs)
preserve the run 2 gap intercept at 5129, its confirmation at 5138,
the run 1 jump tap ending at 7629 and the original key-up timing at
Rush entry and game end. The frozen controller retains its own launch
at 5130. A verified ending censors the final unconfirmed shot in
run 1. HP equal to zero alone cannot terminate play or label a miss.

## Status by finding

| Priority | Finding | Schema 3 implementation and evidence |
| --- | --- | --- |
| P0 | [High-speed model selection](#landing-at-high-speed) | Fitted full swings from 13 earlier flights. All 11 development and 12 later supported landings were covered. Seven later flights were outside support. |
| P0 | [Projectile tracking](#projectile-progress-and-contact) | Retain joint hook and lamp observations, match measured displacement and abstain on ambiguity. All ten competing-lamp and clutter controls passed. |
| P0 | [Flight through healing](#two-different-healing-failures) | Paired marker residuals before clipping support an owned hold. Live-35 run 2 holds through 11001, releases at 11002 and keeps the later jump taps separate. |
| P1 | [First-action ranking](#choosing-the-first-action) | Compare jump, grapple, transfer, release, hold and wait alternatives with separate danger, HP, uncertainty and visible pickup estimates. Protect later launches with supported continuations. |
| P1 | [Attachment confidence](#projectile-progress-and-contact) | Estimate a pooled interval by shot type from a weighted review of dispatches. The 94 labels include only three definite misses. |
| P1 | [Learning across attempts](#between-attempts) | Six matched histories and a separate visibility stress test. Motion carryover reduced later scroll loss by 1.99% on live-31–35. No ordinary visibility proposal earned promotion. |
| P1 | [Gameplay protection](#protecting-gameplay) | Four independent in-process probes and 26 reviewed checks for each of six offline modes. All 156 checks passed. |
| P2 | [Hazards and rewards](#hazards-and-rewards) | Reviewed 300 sampled frames and 48 directed frames, fitted body contact allowances and rejected the experimental primary reward policy after it displaced 272 confirmed launches. |

The [numeric rule audit](numeric-rules.md) covers policy, physics and
kernel consumers. A future live score and the generalization of these
estimates to untouched sessions remain unmeasured.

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
| live-33–38 | Inspected regression examples | Reproduction, changed decisions and failure analysis |
| Future untouched sessions | Prospective evaluation | Whether a frozen change improves survival and score |

The [model loader](../../src/model/mod.rs) checks schema, detector
identity, 960 × 740 geometry, bounds and distributions before control
starts. The [migration](workflow.md#detector-migration) recognizes the
original detector for schemas 1–3 and the revised counter detector for
schemas 4–5. Schema 6 requires the unified detector. The training digest
includes calibration and development inputs.
Later labels enter the report only. A full refit reproduced the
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

The original [swing model](../PHYSICS.md#motion-model) covers
584–977 px/s. The [extended model](../PHYSICS.md#full-high-speed-swings-in-phase-56)
fits time and height residuals across the entire flight, with measured
support above 977 through 1,006.39 px/s. Hook X must be 347–471 and
the planned release must fall inside the observed range. The fit
assumes a 640 ms hold from dispatch and excludes Rush. The beam cannot
advance this release. A contradiction or a safety stop can end a hold.

The [short forecast](../../src/physics/descent.rs) separately estimates
time to floor from three distinct descending poses, measured chandelier
travel and a lookup by foot height. It supports speeds up to about
1,002.90 px/s. The [gap evaluator](../../src/control/planner/window/gap.rs)
rechecks current speed and widens the landing interval to include both
supported forecasts. It requires measured terrain. A missing forecast
cannot prove a fatal gap.

The [original 25](../../src/calibration/landings.csv) and
[18 additional landings](../../src/calibration/swing_labels.csv)
supply 43 reviewed flights. Among 19 later flights, 12 met the full
fit's conditions. All 12 were within 25.87 ms of the measured landing
and within the 49.72 px bound on each flight's 95th-percentile foot
error. Report the seven abstentions alongside this coverage. A transfer
that interrupts the flight leaves its landing censored.

### Projectile progress and contact

The [hook tracker](../../src/control/belief.rs) carries the last
joint measurement through a brief missing lamp or hook. The
[association step](../../src/physics/projectile.rs) compares competing
lamps against measured translation, elapsed time and fitted scroll
uncertainty. An unresolved identity supplies no new settled contact.
A missing component cannot count toward confirmation. See the
[ten reviewed controls](../../src/calibration/lamp_labels.csv).

For live-34 run 1, frames 7058 and 7059 showed the same hook at
`(453, 244)`. At 7060 the lamp had moved from X 537 to X 522.
At 717 px/s that motion rounds to one tick. The schema 6 outbound step
of `(+38, −26)` predicts the measured hook at `(491, 218)` and supports
holding. Replay confirms settling at 7063.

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

The [dispatch review](workflow.md#version-3-motion-review)
found 79 visible attachments, three misses, six ambiguous outcomes and
six interruptions. One visual hit lacked controller confirmation.
No definite miss was confirmed by the controller. The action-specific
priors and their uncertainty bounds reflect the historical shot selection.
The planner keeps marginal geometry and unknown outcomes unresolved.
A prior can never create a latch. An unfired shot has no observed outcome.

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

**The held swing failed in the recorded live-35 batch.** Run 2 exposed a gap in how evidence passed from the visible hook to healing markers.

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

**Schema 3 replay.** The [handoff](../play/controller.md#phase-56-handoff-from-hook-to-healing-markers)
requires two distinct observations of a marker while the hook is
visible. After a measured exit it compares the new marker against the
paired residual and trajectory. Repeats age the existing support. A
full pose supersedes stale marker evidence. Missing, expired or
contradictory evidence cannot renew the hold. The released trajectory
can still be used for a bounded coast through healing or a blink.

The controller now holds at 10986, releases at 11002 and proposes a
transfer at 11017. It releases that additional shot at 11028 on the
original images. The jump taps at 11098 and 11147 remain separate.
The actions agree through 10985. The new
shot and any effect on laser damage need a prospective run.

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

The [schema 3 comparison](../../src/control/planner/first.rs) scores
immediate action, delay until the next usable observation, and coast.
For an existing hold these mean voluntary key-up, holding to the next
observation and holding to the deadline. Mandatory stops, contradictions
and fixed schedules take precedence. Each first action stays fixed under
all scenario weights. Repeats feed a conditional distribution of one,
two or three-or-more ticks. Unknown mass remains in the comparison.

The ranker compares fatal exposure, HP loss, then surviving visible coin
points. A hidden shoe or unsupported continuation widens uncertainty.
An overlapping comparison retains the existing beam preference. During
development an aggressive mean-risk comparison displaced up to five
confirmed launches per mode. A gap with a supported delayed continuation
now keeps that alternative. The held-out release checks also ruled out
using the extended swing fit to justify a new release schedule.

### Hazards and rewards

The [scene labels](../../src/calibration/hazard_scenes.csv) come from
100 distinct windows across live-23–35. For each session's first and
last attempt, four evenly spaced centers were selected independently
of the detector from the interval excluding 500 initial and 150 final
frames. The review used the center and frames five observations to
either side. Live-24 has only one attempt and contributes once.
Twelve obscured samples were excluded. The remaining 288 contained
46 laser and 32 obstacle positives. The raw detector found 46 and 30
respectively, with zero false positives for either class. Both missed
obstacles entered from the right. The next detections followed 21.333
and 30.579 ms later with 423 and 426 px of travel remaining.

A separate 48-frame review targeted overlaps, blinks and contacts.
It found 27 of 27 laser and 16 of 21 obstacle positives. The five
misses were late in the contact or exit sequence. Overlapping groups
are assessed by covered span and shared track IDs across observations.
See [the review code](../../src/calibration/hazards.rs) for the per-session
counts. These small, correlated samples cannot establish universal
detector recall. The CUDA kernels and raw annotations are unchanged.

From [14 labeled damage sequences](../../src/calibration/hazard_labels.csv),
the training fit measures the 95th percentile of the horizontal and
vertical gaps between the root, visible shoes and nearest hazard at
impact. The resulting 16 × 1 px allowances expand the sweep used in
the ground comparison. Missing feet count as unmeasurable. The later
contact sample has only two measurable positive contacts and one false
positive among the proximity controls. The estimates cannot replace
measured terrain or authorize a blind jump.

Score reconstruction gives 100 points per metre, 50 per gold coin and
5 per silver coin. It matched 51 of 52 available score rows. Live-27
run 2 differed by 100 points. The [route model](../../src/control/planner/world.rs)
counts a pickup once and uses calibrated values for HP reserve, drain,
pickup height, magnet and Rush yield. Magnet and Rush estimates are
observed associations. Their causal value is unresolved.

The [offline primary objective experiment](../../src/calibration/evaluate/objective.rs)
runs an independent online controller with calibrated value as its
first objective. It displaced 272 previously confirmed launches across
53 attempts. The active beam retains the established route utility and
uses fitted points for ties. Each pickup is counted once per route.
Adjacent hazard boxes share a damage interval. The reports isolate
HP, fatal mass, unresolved mass and visible coin point differences.
They cannot provide an alternate score.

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
2. **Propose from earlier data.** Use the first half of the timing blocks
   for cadence and motion. Propose marker alignment from completed earlier
   attempts and validate it on separate episodes of the current attempt.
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
| Healing alignment | Median of per-episode feet-to-marker offsets on previously verified attempts | Absolute offset error across later episodes |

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

In schema 3 [independent probes](../../src/model/validation/guards.rs)
also require correct behavior on hidden poses, missing targets, a
projectile without confirmation and focus loss. The
[offline checks](../../src/calibration/evaluate/guards.rs) protect
successful recoveries, deliberate waits and the reviewed failure
windows. A repeated mistake on both sides of a comparison can fail
these checks.

## Schema 3 validation

The 229 routine tests passed, including the 44 fixed and nine
supplementary runs. Strict paired comparison against schema 2 preserved
every prior press, every confirmed shot and every stationary stop.
Frozen, online and batch each changed 29 action rows in live-35 run 2.
All 53 candidate journal entries reproduced chronologically. The
original live-35 journal also reproduced with its three recorded
snapshots. The separate 47-attempt Phase 5.5 comparison retained all
3,387 previously confirmed shots and all stops.

For the 14 subsequent attempts in live-31–35, lower loss is better.
The [carryover study](carryover.md) compares the same observations.
The counts are 124,717 timing forecasts, 113,404 scroll steps and
31 marker episodes.

| Mode | Timing Brier loss | Scroll quantile loss | Marker MAE in pixels | Action changes versus online |
| --- | ---: | ---: | ---: | ---: |
| Frozen | 0.211717 | 0.112849 | 17.398 | 86 |
| Online only | 0.164072 | 0.094657 | 17.862 | 0 |
| Timing carryover | 0.164072 | 0.094657 | 17.862 | 0 |
| Motion carryover | 0.164072 | 0.092777 | 17.862 | 0 |
| Visibility carryover | 0.164072 | 0.094657 | 17.862 | 0 |
| Combined | 0.164072 | 0.092777 | 17.862 | 0 |

The motion update reduced quantile loss by 1.99%. No ordinary marker
update passed the evidence requirements. Marker error was slightly
higher online than frozen. A [separate controlled study](carryover.md#visibility-sensitivity)
perturbed only the starting alignment. The learner improved error in
three subsequent episodes under that imposed bias. This is limited
evidence of error correction. Improved survival remains unverified.

The following tables preserve the historical schema 2 comparison.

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

## What still requires new evidence

- Check the new hold through the first outbound repeat during a future
  authorized attempt. Record whether it reaches a stable catch and a
  safe landing. The screenshot verified the score reader on a still
  image. The original sequence of result-panel callbacks is unavailable.

- Test the live-37 transfer on a fresh gap. Check for an actual latch,
  safe continuation and any displacement of successful shots.

- Test the live-36 run 3 release at frame 3344 under new inputs.
  The recording shows a safe landing under the original policy only.
- Test the release at 11002, the possible transfer at 11017 and the
  later laser on fresh authorized runs. Only a real attempt can establish
  its score or whether Ade stays alive.
- Review more naturally occurring marker errors, definite misses and
  clipped obstacles. Keep the current abstentions and by-session counts
  visible when comparing expanded support.
- Retain the existing action objective until a challenger preserves
  successful launches and shows a benefit on independent attempts.
- Review new thresholds against the [numeric catalog](numeric-rules.md).
  The inventory records each consumer's units, evidence, fallback or
  constraint, and regression case.

### Reproduce or review a change

- [Offline workflow](workflow.md) covers import, fitting, matched evaluation and journal replay. The [fixture catalog](../FIXTURES.md) explains the difference between routine tests and the full history.
- [Flight and learning logs](../play/data.md#phase-56-learning-logs) describe the clocks, model IDs and decision fields. Start the live-35 investigation with the [release timeline](../play/results.md#live-35-healing-release).
- [Controller cases](../../tests/unit/control/phase56.rs), [model and rollback tests](../../tests/unit/model.rs) and [recording tests](../../tests/integration/phase56.rs) cover the implemented behavior.
- The schema 3 reports are under `recordings/phase56/next35/`. Read `refit/report.json`, `validation/metrics.json`, `validation/changes.csv`, `validation/objective.json` and `validation/journal.json`. The earlier checkpoint is under `recordings/phase56/checkpoint35/`. The original [live-35 session](../../recordings/live-35/runs.csv) and reports stay local.
- A future live test needs a fresh request. The [project workflow](../../AGENTS.md#workflow) keeps persistent model selection, a normal gameplay commit and a local checkpoint separate.
