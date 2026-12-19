# Phase 5.5 · Recovering a confirmed swing during healing

**Design proposal.** The [Phase 5.5 controller](phase-5.5-design.md)
can release Space while the hook is still attached. During rotation,
healing can hide both the face and feet. The controller needs to decide
whether an existing swing is still credible as the visible evidence
changes. Choosing when to fire at the next chandelier is a separate problem.

## What happened in live-32

Run 4 shows the failure **after confirmation**. These times use the
observation clock in the [frame log](../recordings/live-32/run-04/frames.csv).
Positions use 960 × 740 reference pixels. Smaller Y means higher on screen.

| Frame | Evidence | Controller response |
| --- | --- | --- |
| 6313–6314 | HP rose from 53 to 63 one frame after dispatch. | Grapple at 6313. |
| 6319–6321 | Last full pose at 6319. Distinct hook motion confirmed the catch at 6321. | Held Space and tracked the swing. |
| 6340–6342 | Hook X moved 241 → 229 → 223 near Y 288. The healing marker rose from Y 503 to 493 to 482. | At [6342](../recordings/live-32/analysis/run-04/frame-6342.png) the hook still read `Confirmed`, but the controller issued `Release / lost-player`. |
| 6343 | The hook left view and the marker rose to Y 471. | The controller had already cleared the swing. |
| 6376–6394 | The next lamp passed over a gap. HP dropped from 62 to zero as Ade fell. | The controller waited at [6376](../recordings/live-32/analysis/run-04/frame-6376.png). |

At 6342 the [diagnostics](../recordings/live-32/run-04/diagnostics.csv)
gave the swing a weight of 0.942046. The [actual key release](../recordings/live-32/analysis/review-actions.csv)
came **275.028 ms before the planned deadline**. The recording cannot
establish whether a later release would have prevented the fall.

### Why the hold ended

The [live-32 build](../recordings/live-32/analysis/session.json) split
recovery across several paths in [the controller](../src/control/mod.rs).
At 6342 they left a gap in coverage.

- `Flight::occluded_hold` allowed `tracking-hook` for 350 ms after
  confirmation. The elapsed time was 353.958 ms.
- `Flight::healing_height` required the hook to have disappeared.
  The hook was still visible.
- The clipped-hook path in `Flight::bridge` required estimates for
  both feet and healing markers. The last full pose was 383.354 ms old.
  [Pose history](../src/control/history.rs) expires after 70 ms. The
  [recent-heal flag](../src/control/belief.rs) had also expired after 200 ms.
- The `lost-player` path released Space and cleared `Flight` and the
  three recent frames. This discarded confirmation, the fitted trajectory
  and the deadline. `Belief` persisted, but its mode weights depend in
  part on `Flight`. A high weight alone cannot prove attachment.

In run 1 at [3801](../recordings/live-32/analysis/run-01/frame-3801.png),
the hook had already left view. The shield was recently detected and the
markers were rising over a laser. Space released 194.422 ms early without
immediate HP loss. Extending the 350 ms limit alone would still leave
recovery dependent on which measurements happen to be visible at expiry.

The [live-31 regression](../tests/unit/phase55.rs) at run 4 frames
6444–6445 covers a duplicate **before confirmation**. In the [paired
live-32 replay](../recordings/live-32/analysis/policy-comparison.csv),
the only input sequence that changed from `502497e` was the skipped
1% Rush jump in run 2 at 3190. All healing actions stayed the same.

## Proposed transition model

Give one causal transition function ownership of physical state and
recovery. Use `Belief` as the shared estimate and track three dimensions
independently.

| Dimension | States | Information to preserve |
| --- | --- | --- |
| Physical state | Grounded, jumping, grappling, attached swing, released flight, falling | Confirmation time, attachment evidence, fitted trajectory and original release deadline |
| Visibility | Full pose, partial pose, healing markers, hook only, temporarily hidden | Source, timestamp, age and uncertainty of each measurement, including simultaneous observations |
| Input | Released, jump tap, grapple held | Current key state, press time and release time. Only the session gate sends hardware input. |

1. Update visibility from current measurements. Track the crosses while
   the hook is still visible so the two overlap. Healing, shield, damage
   blink and Rush affect what can be seen. A visibility change alone
   should preserve a confirmed swing.
2. Compare distinct hook motion with its lamp, expected clipping at the
   left edge, marker motion and residuals from the calibrated swing curve.
   Check for positive evidence of landing or detachment. Missing
   measurements age confidence. Repeats consume time without adding evidence.
3. Continue an existing hold only with credible support and time left.
   Release when evidence expires, contradicts attachment or reaches
   the original deadline. Preserve a plausible airborne trajectory after
   key-up. Predictions cannot establish a catch, terrain or a new target,
   or authorize another shot.
4. Keep focus, F12, capture freshness, unknown-screen, terrain, stationary
   and watchdog stops authoritative. Preserve maximum hold and key-up spacing.

## Verification for a future implementation

Log the precise reason each recovery path rejects a hold, measurement
ages, current state, planned deadline and actual release time. Check both
sides of 350 ms with visible and clipped hooks, stale feet, coherent and
contradictory crosses, duplicates, shield and laser overlap, genuine
detachment and complete loss of evidence. Assert that recovery never
moves the original deadline.

Preserve live-31 run 4 at 6444–6445. Add live-32 run 4 at 6313–6394
and run 1 at 3789–3801 from the [case index](../recordings/live-32/analysis/regression-cases.csv).
Compare all replayable histories and record the first changed action.
Only a subsequent live observation can verify the resulting catch or
survival. The [report](../recordings/live-32/analysis/report.md) and
linked recordings are local and Git-ignored.
