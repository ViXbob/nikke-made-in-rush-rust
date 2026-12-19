# Phase 5.5 · Recovering a confirmed swing during healing

**Implemented recovery.** The [swing transition](../../src/control/flight/continuity.rs)
now handles confirmed holds in both policies. The
[pending-shot handler](../../src/control/flight/grapple.rs) ends at the
measured catch. The sections below describe the live-32 failure, the
design and its verification targets. During rotation,
healing can hide both the face and feet. The controller needs to decide
whether an existing swing is still credible as the visible evidence
changes. Choosing when to fire at the next chandelier is a separate problem.

## What happened in live-32

Run 4 shows the failure **after confirmation**. These times use the
observation clock in the [frame log](../../recordings/live-32/run-04/frames.csv).
Positions use 960 × 740 reference pixels. Smaller Y means higher on screen.

| Frame | Evidence | Controller response |
| --- | --- | --- |
| 6313–6314 | HP rose from 53 to 63 one frame after dispatch. | Grapple at 6313. |
| 6319–6321 | Last full pose at 6319. Distinct hook motion confirmed the catch at 6321. | Held Space and tracked the swing. |
| 6340–6342 | Hook X moved 241 → 229 → 223 near Y 288. The healing marker rose from Y 503 to 493 to 482. | At [6342](../../recordings/live-32/analysis/run-04/frame-6342.png) the hook still read `Confirmed`, but the controller issued `Release / lost-player`. |
| 6343 | The hook left view and the marker rose to Y 471. | The controller had already cleared the swing. |
| 6376–6394 | The next lamp passed over a gap. HP dropped from 62 to zero as Ade fell. | The controller waited at [6376](../../recordings/live-32/analysis/run-04/frame-6376.png). |

At 6342 the [diagnostics](../../recordings/live-32/run-04/diagnostics.csv)
gave the swing a weight of 0.942046. The [actual key release](../../recordings/live-32/analysis/review-actions.csv)
came **275.028 ms before the planned deadline**. The recording cannot
establish whether a later release would have prevented the fall.

### Why the hold ended

The [live-32 build](../../recordings/live-32/analysis/session.json) split
recovery across several paths in [the controller](../../src/control/mod.rs).
At 6342 they left a gap in coverage.

- The former `Flight::occluded_hold` allowed `tracking-hook` for 350 ms after
  confirmation. The elapsed time was 353.958 ms.
- [`Flight::healing_height`](../../src/control/flight/healing.rs) required the hook to have disappeared.
  The hook was still visible.
- The clipped-hook path in `Flight::bridge` required estimates for
  both feet and healing markers. The last full pose was 383.354 ms old.
  [Pose history](../../src/control/history.rs) expires after 70 ms. The
  [recent-heal flag](../../src/control/belief.rs) had also expired after 200 ms.
- The `lost-player` path released Space and cleared `Flight` and the
  three recent frames. This discarded confirmation, the fitted trajectory
  and the deadline. `Belief` persisted, but its mode weights depend in
  part on `Flight`. A high weight alone cannot prove attachment.

In run 1 at [3801](../../recordings/live-32/analysis/run-01/frame-3801.png),
the hook had already left view. The shield was recently detected and the
markers were rising over a laser. Space released 194.422 ms early without
immediate HP loss. Extending the 350 ms limit alone would still leave
recovery dependent on which measurements happen to be visible at expiry.

The [live-31 regression](../../tests/unit/control/phase55.rs) at run 4 frames
6444–6445 covers a duplicate **before confirmation**. In the [paired
live-32 replay](../../recordings/live-32/analysis/policy-comparison.csv),
the only input sequence that changed from `502497e` was the skipped
1% Rush jump in run 2 at 3190. All healing actions stayed the same.

## 1. One transition function, three independent dimensions

Use [the shared contract](README.md#shared-contract). One
causal transition function owns recovery and the current physical state.
The estimator supplies measurements and uncertainty. The planner may
suggest an earlier release or a new shot in a legal state. Only the
session gate changes the Windows key.

| Dimension | Representation | What can change it |
| --- | --- | --- |
| Physical | Grounded, jumping, grappling, attached swing, released flight, falling | Motion, measured contact, observed release, landing and contradictions |
| Visibility | Simultaneous face, feet, healing marker, hook and lamp observations, or temporarily hidden | New measurements, clipping, age and uncertainty |
| Input | Released, jump tap, grapple held, each with the relevant time | Accepted logical press or release, safety cancellation and gate reconciliation |

Keep hook progress (idle, flying, settling, confirmed, gone) as a
measurement history, distinct from the physical phase. An attached
swing can have an offscreen hook. A released flight can still have a
visible rope during response latency. A manually observed swing while
input is up never grants permission to press or hold on its own.

### Ownership and lifetime

| State | Contents and lifetime |
| --- | --- |
| Flight | Monotonic flight ID, launch reference, measured airborne status, previous release, attempt availability and last credible trajectory. Start a new ID on a verified new flight. |
| Shot | Shot ID, action, target identity at dispatch, start time, projectile stage, settling observations and timeout. Repeats and dropouts cannot create another shot. |
| Swing | ID of the shot that caught, physical confirmation time, separate curve reference time, fit and support flags, attachment evidence, last unclipped hook bounds, apex, release deadline and expiry. |
| Evidence | Per-source value, observed time, last distinct time, age, quality, uncertainty, provenance and track identity. Keep a bounded history of simultaneous measurements. |
| Context | Healing, damage blink, shield, Rush and terrain. These explain visibility and risk. They cannot independently authorize a latch or a hold. |

`Belief` owns measurement association, residuals and motion estimates.
Read the previous flight as a prior, then update once from this frame.
Use the resulting evidence to reduce the previous state to the next
state. Never feed the resulting mode back into the same observation.
Track the **attached lamp** independently from the **next target**.
The current forward-target selector drops a lamp left of X 387.
Recovery must still associate that lamp near the clip edge.

`Flight` owns transition history and deadlines. A new transfer attempt
keeps a copy of the departing trajectory for pose prediction until
confirmation or expiry. It consumes the attempt even if attachment
fails. A new measured catch establishes a new swing. Losing visibility
does not refresh the attempt, reset its clock or restore a spent attempt.

### Transitions

| Current condition | Required event | Physical transition | Input consequence |
| --- | --- | --- | --- |
| Grounded | Valid takeoff cue | Jump pending, then jumping on measured takeoff | Existing bounded jump tap |
| Jumping or released flight | Legal shot selected | Grappling, preserve incoming trajectory | Start one hold |
| Grappling | Fresh measured settling confirms the same shot | Attached swing, freeze reference and deadline | Continue only a hold already owned |
| Grappling | Timeout or contradicted projectile | Return to credible incoming flight or falling | Release, no retry |
| Attached swing | Pose obscured with continuing support | Remain attached with changed visibility | Hold until release is due or evidence fails |
| Attached swing | Planned release, expired support or detachment | Released flight when supported, otherwise falling | Release once |
| Released flight | Hook or sprite remains visible briefly | Keep the release time, reject the old latch | Wait through key-up interval |
| Any airborne phase | Confirmed landing on measured support | Grounded, retire prior flight and shot | Release if held |
| Any phase | Session safety stop | Suspend or end, invalidate unsafe history | Release owned input, block new commands |

A release is an input event. Measured flight history may outlive it.
A held key is also insufficient evidence that the hook ever caught.
These invariants prevent two opposite errors, deleting an established
swing during healing and manufacturing a new swing from a long press.

## 2. Evaluate the evidence before deciding on input

### Preserve the overlap

At each fresh observation collect all visible sources before any
`lost-player` reset. Record the raw measurements even when only one
height contributes to the pose filter. In particular, track crosses
while the face, feet or hook are **still visible**. A new cross cannot
reconstruct past overlap once those observations have been discarded.

- Keep independent ages for face, feet, cross, hook and attached lamp.
  In run 4 at 6342 the logged pose `age_ms` was zero because a cross
  was fresh. The feet were 383.354 ms old. A single age cannot answer
  both questions.
- Learn the cross-to-pose offset from overlapping measurements within
  the same healing event. Track spread by swing phase and rotation.
  Preserve an offset as a noisy calibration, never a fresh position.
  On marker-only frames allow larger uncertainty. A stale foot estimate
  cannot veto current hook motion or renew a vanished marker.
- Prefer measured feet, then a trustworthy face, then aligned crosses
  for the body residual. Model them as correlated views of one sprite.
  Compare independent hook and lamp motion separately. Never multiply
  face, feet, marker and swing weights as independent probabilities.
- Repeated images age every deadline. Update a source only when the
  source actually changed. A moving cross is useful for pose continuity
  even when the world is stationary. It must not reset the stationary
  counter or count as a distinct hook contact.

### Follow the full hook component through clipping

Compare each distinct hook displacement to the same lamp's motion.
Away from the edge require compatible row, relative offset, direction
and travel. Near the edge, clipping biases the measured center. Shift
the last *unclipped* bounds by the lamp's measured travel, intersect
with the visible playfield, and compare the remaining width and visible
edge. Do not shift an already clipped center as if it were the whole hook.

In the [run 4 object log](../../recordings/live-32/run-04/objects.csv)
the hook bounds changed from X 212–247 at 6341 to X 209–237 at 6342.
The lamp moved 12 px left. Translating the full prior bounds predicts
200–235, of which about 209–235 remains visible. That explains why
the detected center shifted only 6 px. On 6343 the lamp moved another
13 px. Only a narrow fragment would remain. A missing hook in that
situation is weak evidence for detachment.

Classify visibility as fully measured, partially clipped, expected
exit or unexplained loss. Require a previously confirmed swing and
recent coherent motion for an expected exit. If the attached lamp
also disappears, use the last reliable world shift to explain at most
the bounded transition. Never promote that prediction into a measured
hook. An unexplained loss in clear view should reduce confidence faster
than an expected exit. A different lamp or purple pickup cannot refresh it.

Remember an expected exit on this swing even when the full body
remains visible for several more frames. The exit explains an absent
hook. It supplies no new attachment evidence. After exit, only fresh
consistent measurements of body or marker motion can renew support.
Clear the exit classification at detachment, landing or a new shot.

### Compare the body with the swing

Use the fitted curve at its original time reference. For each distinct
height observation calculate the innovation before updating the filter.

```text
expected_y = curve.feet_y(observed_time − fit_time) + prior_residual
error      = aligned_measured_y − expected_y
variance   = model_variance + pose_variance + alignment_variance
distance   = abs(error) / sqrt(max(variance, variance_floor))
```

Check both height and direction over distinct samples. During ascent,
coherent markers normally move up. Around the apex, compare against
the fitted change in direction and allow a flat interval. On descent
require a plausible downward continuation. Permit a brief marker gap
only while uncertainty remains bounded. Compare a returning marker to
the last measured overlap and intervening motion before accepting it.
A cross that jumps to a different object must start a new association.

Fit residual limits and missing-observation durations from reviewed
examples by source and phase, with pooled limits for sparse groups.
Hold out whole runs. A curve outside its calibrated range cannot alone
bridge a hidden swing. Fresh measured attachment may still justify a
bounded hold using the existing unsupported-swing deadline.

## 3. Decide whether to hold, release or coast

Use a single priority order. A veto from the session gate always wins.
The following rules apply to an existing, confirmed swing. The pending
projectile follows its separate bounded rules until confirmation.

| Priority | Test | Action |
| --- | --- | --- |
| 1 | F12, focus loss, stale or out-of-order capture, unknown screen, overflow, missing terrain, stationary stop, result, run limit or watchdog | Follow the existing safety path immediately. Do not enter recovery. |
| 2 | Credible landing, observed detachment or a physically incompatible trajectory | Release owned Space. Ground only on measured support. Retire invalid attachment evidence. |
| 3 | No owned hold, planned release is due, or the ordinary planner chose a valid earlier release | Never re-press to maintain the swing. Release once if needed. Preserve credible airborne motion. |
| 4 | Distinct attached-hook motion agrees with the lamp or its partially clipped bounds | Continue the existing hold. Missing feet alone cannot veto it. |
| 5 | Expected hook exit and continuing measured body or marker motion agree with the flight | Continue while support is current and the trajectory is credible. Preserve the same deadline. |
| 6 | All sources briefly hidden after strong direct evidence | Coast on that evidence only inside its fixed grace interval, with growing uncertainty. No new action can start. |
| 7 | Evidence expired, strongly contradicted or never established | Release safely, report why, retain only defensible flight history. |

### Bound the first shadow version

Start with explicit conservative rules that can be inspected in replay.
Treat the proposed limits as hypotheses to validate in replay.

- Require the existing distinct settling observations for the same shot
  before entering attached recovery. Repeated hook coordinates never
  add a contact. Keep the pre-confirmation path unchanged, including
  the 135 ms healing bridge and the 210 ms timeout with its existing
  settling exception up to 260 ms.
- Retain the 70 ms age limit for direct pose extrapolation. Use up to
  three distinct marker positions within 80 ms to establish continuous
  marker motion. Require either overlap with a measured pose or a
  transition from confirmed, lamp-relative hook tracking into a
  supported fitted swing. Use the existing 55 px per-step marker
  guard as an initial outer bound, then check the motion residual.
  An HP increase can corroborate the event. Neither its presence nor
  the 200 ms flag's expiry decides the hold.
- Begin with the last three distinct hook measurements spanning at
  most 80 ms. Use the established row and lamp-relative tolerances
  away from clipping. Check projected visible bounds at the edge.
  A duplicate cannot move the last-support timestamp.
- If every source disappears, allow at most one nominal tick from
  the last *accepted measurement* in the initial shadow experiment.
  Require a previously strong track and no contradiction. This grace
  cannot restart on another prediction or cross the release deadline.
  Without a supported curve or expected occlusion, release on complete
  evidence loss. Compare against immediate release as an ablation.
- Treat a single noisy sprite box as ambiguous. A measured landing on
  a continuous floor, verified break in rope motion with separating
  body motion, or repeated incompatible residuals invalidates the
  corresponding support. Do not infer landing from foot height above
  an open gap. Invalidate a bad marker without discarding an independently
  visible attachment.

### Freeze the original release schedule

Keep three timestamps distinct. The press starts the input clock.
The curve reference can come from an earlier measured settling sample.
Confirmation occurs when the required distinct evidence is available.
`Swing::fit_time` stores the earlier fit reference and `latched_at`
records confirmation. They appear as `fit_us` and `latched_us` in
[`flight.csv`](../play/data.md).

For a fitted non-Rush swing, initialize the ordinary deadline in seconds
using [the existing hold calculation](../../src/control/flight/swing.rs).

```text
hold_seconds = clamp(fit_time − press_time + fitted_duration − 0.462,
                     0.450, 0.820)
release_by   = press_time + hold_seconds
```

Keep the 455 ms Rush and 640 ms unsupported-swing schedules where
applicable. Do not restart the clock at pose loss, edge exit, a new
cross, a repeat or reacquisition. A normal earlier release or a safety
stop may shorten a hold. A context change may never extend it. Keep
the absolute 820 ms cap, 100 ms jump tap, 60 ms key-up spacing and
the [session watchdog](../../src/session/play/keyboard.rs).

On the first callback at or after the effective deadline, propose
release before evaluating another hold. Log the actual dispatch time
and any callback lateness. A stalled callback still belongs to the
watchdog. `apex_flash` supplies evidence to the shared transition.
The Phase 5 comparison policy permits up to two ticks of apex grace
within the absolute hold limit. Phase 5.5 grants no extra ticks.
The live-24 run 01 regression checks both schedules and the same
subsequent transfer at 11990.

### Worked decisions

**Run 4, frame 6342.** Space is held for the original shot. The hook
is partially clipped but consistent with the same lamp, and the
marker continues upward. The previous confirmation is still valid.
Return **Hold** under priority 4 even though 353.958 ms have elapsed.
The original deadline is 33,181,766,005 µs on the observation clock.
The logged observation was at 33,181,488,548 µs. The actual release
was at 33,181,490,977 µs. This distinction accounts for the difference
between the remaining decision time and the 275.028 ms early key-up.

At 6343 an expected edge exit can transfer support to measured crosses
at Y 493, 482 and 471. Continue only if the new evidence passes the
motion check. A valid release preserves the departing arc and attempt
eligibility after cooldown. At 6376 the [transfer planner](transfers.md)
can evaluate a fresh measured target if the flight is still supported.
Never queue a transfer at 6376. The original trace diverges at 6342.

**Run 1, frame 3801.** The hook had already exited and the body was
measured through 3800. The [image](../../recordings/live-32/analysis/run-01/frame-3801.png)
shows the shield, rising sprite and rope over a laser. The crosses
moved from Y 448 to 440 to 432 while the recent feet and markers
overlapped. Evaluate priority 5 even though the shield detector
dropped out. The desired action is **Hold** with the unchanged
32,678,555,656 µs deadline, subject to fresh support on later frames.
A shield observation alone cannot confirm a catch or a safe landing.

**Negative control.** If the same hidden pose has no previously
confirmed shot, the post-confirmation rules are unreachable. With
a confirmed shot but contradictory detachment, priority 2 releases
even if the mode weight remains high. A stale image with a moving
marker still loses to priority 1.

## 4. Implementation boundaries and verification

### Migrate without competing decision paths

1. In [belief.rs](../../src/control/belief.rs) and
   [history.rs](../../src/control/history.rs), expose per-source ages,
   distinct observations, original bounds, clipped extent, marker
   alignment and residuals. Keep raw detector marks and exports intact.
2. In [flight.rs](../../src/control/flight.rs), reduce evidence and previous
   state into one physical transition, allowed inputs, release deadline
   and reason. Initially log this beside the legacy decision. Keep
   `Controller::step` as the deterministic entry point. Do not add
   another independent controller or send input from this module.
3. Turn `occluded_hold`, `bridge`, `healing_height`, `apex_flash` and
   blink recovery into evidence producers or retire their overlapping
   checks. They must not independently mutate a swing, reset history
   or issue a key action. Migrate pre-confirmation behavior separately
   and compare each step with the current policy.
4. Keep planning downstream of the transition. A returned full pose
   reconciles with the existing flight before enabling another action.
   Reset on a verified landing, true stop or expired flight. Distinguish
   a local visibility dropout from a scene change. Preserve the existing
   gate's handling of preview, arming, focus and input faults.

### Diagnostics

For every disputed hold, log frame and clocks, flight and shot IDs,
phase before and after, input state, gate result, hook ID and lamp ID,
raw and projected bounds, visibility, distinct sample count, ages by
source, normalized errors, clipping classification, contradiction,
chosen priority, reason for each rejected alternative, original
deadline and actual key edge. Keep these in a separate optional local
trace. Distinguish an unsupported fit, a stale foot, expired marker
motion, expected clipping, true detachment and deadline expiry.
`lost-player` alone is insufficient for this analysis.

### Acceptance matrix

| Case | Expected behavior |
| --- | --- |
| Same valid measurements at 349, 350 and 354 ms after confirmation | Same hold decision while before the original deadline. |
| Fresh hook, coherent crosses, feet older than 70 ms | Keep a valid attachment. Feet remain stale in diagnostics. |
| Hook clips at X 209, then disappears | Use the projected visible extent. Require continuing body or marker evidence after exit. |
| Unexpected loss, contradictory markers, unrelated purple object, real detachment | Do not create a catch or renew support. Release on contradiction or expiry. |
| Duplicate, marker-only motion, complete dropout, no supported fit | No new latch or deadline. Grace expires against the last real observation. |
| Planned release, landing, F12, focus loss, stale capture, terrain loss or watchdog | One safe release if held, no queued press, no late extension. |
| Live-31 run 4 at 6444–6445 | Preserve the existing pre-confirmation hold and fresh third contact. |
| Live-32 run 4 at 6313–6394 | Preserve dispatch and latch. Hold at 6342. Evaluate 6343 edge exit and later flight separately. |
| Live-32 run 1 at 3789–3801 | Preserve the confirmed swing over the laser through the pose transition. |
| Live-32 run 3 at 3323 and run 5 at 11132 | Preserve safe release during the Rush wipe and game ending. |
| Live-27 run 1 at 4933–4937 and live-28 run 2 at 3626 | Preserve successful mixed-pose handoffs and the original planned release. |

Use the [live-32 case index](../../recordings/live-32/analysis/regression-cases.csv),
[report](../../recordings/live-32/analysis/report.md) and
[paired evaluation plan](README.md#evaluation-order).
Measure premature releases on independently supported swings, false
holds after detachment, maximum overrun, lost confirmed dispatches and
how often a legitimate transfer remains available after key-up.
Keep the safety tests invariant. Report changed decisions separately
from any future live survival or score.
