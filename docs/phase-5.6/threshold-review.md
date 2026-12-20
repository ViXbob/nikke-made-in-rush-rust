# Phase 5.6 threshold review

**Checkpoint `3c43d86` · schema 6 · evidence through live-39**

The most urgent issue at the checkpoint was a **60 ms limit on an already visible
outbound grapple**. In live-39 run 2, the tracker still saw the hook
approaching its lamp when the controller released Space at 60.654 ms.
A separate transfer lost its hold after only 19.660 ms of key-down. Changing a
single timeout cannot cover both incidents.

The [numeric rule catalog](numeric-rules.md) explains why rules exist.
This review traces where a threshold discards evidence, prevents an action
from being considered, or supplies a misleading calibration value.
The original findings below refer to schema 6. The follow-up records
the scope of the Rust changes and the remaining uncertainties. See the
[implementation status](design-and-status.md) and [offline workflow](workflow.md).

## Schema 7 follow-up

This revision keeps the CUDA kernels, the 3,132-byte scene layout, the
detector identity and the recording codec unchanged. The new model
uses the same raw measurements as the previous one. Schema 6 remains
available through saved snapshots for paired replay.

| Finding | Implemented in Rust | Evidence or remaining limitation |
| --- | --- | --- |
| 5804 and 5990 | [Owned shot state](../../src/control/flight/shot.rs) tracks waiting, outbound flight and settlement on every observation, even while Ade is visible. A marker count cannot veto an associated rising projectile. | The 60 ms maximum applies only to waiting for a first measurement. The 135 ms approach bound, 210 ms unresolved timeout and 260 ms upper limit remain independent. Visible and hidden poses check expiry before latch. |
| 2358 | [Swing continuity](../../src/control/flight/continuity.rs) evaluates a first cross after exit against recent ascent, original curve, direction and age. It checks early and scheduled landing spans separately. | Full clear floor permits the original release at 2358. Gap and laser variants hold. No alternate landing is inferred. |
| Hook geometry and timing | [Calibration](../../src/calibration/fit/recovery.rs) separates raw, associated, outbound, settling, controller-selection and confirmation timestamps. It uses the policy clock for decision bounds and actual dispatch for response measurements. | All [17 delayed labels](../../recordings/phase56/fit40/review.md) were independently inspected. Interior pigment width is 28 px on the training sample. The 35 px drawing box supplies neither contact reach nor motion uncertainty. |
| Masked poses | [Causal replay forks](../../tests/unit/control/visibility.rs) remove face and foot measurements on successful flights. They also check time jitter, shifted hooks, wrong lamps, missing evidence, repeats and the recorded post-heal cases. | The gates for zero HP, Rush transition, input ownership and contradictory motion still take precedence. A hold in replay is a decision, not proof of survival. |
| Descent and projection | [Descent evidence](../../src/physics/descent.rs) can expose a missed apex. [Continuation forecasts](../../src/control/planner.rs) compare measured timing and offset with the existing schedule on the same first action. [Shared physics](../../src/physics/forecast.rs) reports speed, hook and schedule exclusions. | On disagreement the controller retains supported prior choices and abstains on new proposals. The alternative timing study would have displaced successful launches. The 462 ms release tail and reward preferences remain unchanged. |
| Marker fits and clipping | [Attachment tracking](../../src/control/belief/attachment.rs) uses directional offsets and elapsed motion, distinct support clocks and separate height and movement errors. The [planner](../../src/control/planner/rank.rs) and tracker keep unassociated evidence separate from contact. | Fitted offsets describe overlap only. A cross cannot create a target or establish grounded state. Exact component extents at the edge remain unavailable with the unchanged detector. |
| Hazard history | Repeated scene positions no longer renew hazard history or consume an additional distinct miss. All three historical triple groups were fully visible at impact. The [contact review](../../recordings/phase56/fix39/hazards/contacts.csv) records pre-hit timing separately. | The seven raw obstacle misses remain. At the three post-hit examples, two independent moving detections preceded the damage by 367–369 ms. This is warning time to the observed hit, not an estimate of the last safe jump. No case justifies fabricating missing members. |
| HP, OCR, lasers and endings | The [gauge tests](../../tests/unit/control/gauge.rs) cover discontinuities, missing HP and recovery after a wipe. The [ending checks](../../tests/unit/session/ending.rs) cover a skipped 1% observation and both live-39 endings. The counter and hazard audits retain observed errors. | No new restart permission. The eight isolated historical counter reversals and detector risks during clipping remain visible. No raw laser misses in the reviewed sample. |
| Audit | [Rule fingerprints](../../src/calibration/expression_review.tsv) bind reviewed expressions to each consumer across controller, physics, kernels, model and selected session code. | Changes require an explicit [catalog review](numeric-rules.md#reviewing-a-change). Tests include a changed literal inside an existing function. |

The controller has no recorded key, future frame or score input. In
particular, an association inferred while labeling a temporarily hidden
lamp offline cannot substitute for a missing lamp during play. The
[original review](#findings-at-a-glance) and sample definitions are
preserved below for comparison.

### Verification at the Rust-only revision

The [offline results](../../recordings/phase56/fix39/report.md) separate
the 63 baseline attempts, two live-39 runs and the historical 47-run
comparison. Hiding Ade’s face and feet for one observation on 11,771
unambiguous advancing shots preserved the hold. The same cases also
held under independent ±1 px hook-X and ±1 ms clock changes. Three
consecutive hidden observations preserved 11,530 holds. The remaining
241 ended with rejected components, a missing lamp, no progress or a
gauge transition. Those cases still limit the recovery. The original
recording cannot verify a different outcome.

## Findings at a glance

Priority reflects the order in which to investigate and test changes.
An observed miss means a measurement or a decision was lost. It does
not establish that a different action would have improved the score.

| Priority | Finding | Evidence at this checkpoint |
| --- | --- | --- |
| P0 | [Owned grapple released during visible ascent](#outbound-grapple-at-5804) | Live-39 run 2, 5804. Hook still rising, same lamp, Space released just beyond 60 ms. |
| P0 | [Transfer recovery requires three marker observations](#transfer-at-5990) | Live-39 run 1, 5990. Two markers and a measured projectile were available. |
| P0 | [Hook width feeds back into calibration](#hook-width-and-contact) | All 91,115 interior hook boxes have width 35. The model uses that width as evidence. |
| P0 | [Y 238 still affects offline labels](#the-offline-y-238-cutoff) | The labeling controller skipped the first raw hook in 17 confirmed transfers. Seven are in the training split. |
| P0 | [Rabbit groups vanish when their bases split](#rabbit-groups-and-hazard-history) | Three damage clips reproduce the gap between the accepted single and triple widths. |
| P1 | [First marker arrives after the hook exits](#confirmed-swing-at-2358) | Live-39 run 2, 2358. Release preceded the scheduled deadline by 109.293 ms. The landing was safe. |
| P1 | [Pose and marker cutoffs disagree](#healing-pose-and-marker-limits) | The detector, attachment estimator and recovery paths use different height, offset and age limits. |
| P1 | [Transfer choices disappear before ranking](#transfer-eligibility-and-projectile-reach) | The observed apex gates every swing transfer. Other narrow checks affect only particular alternatives. |
| P1 | [Physics support differs by consumer](#physics-and-planner-consistency) | Latch prediction has a high-speed correction unavailable to several future-route calculations. |
| P2 | [Motion, laser, score and restart boundaries](#other-boundaries-to-monitor) | Most are conservative fallbacks or visibility risks. Some have no measured failure yet. |
| Resolved | [Y 347 and the partially obscured Rush hook](#hook-detection-and-the-resolved-regressions) | Both incidents have pixel regressions. The final comparison retained all prior hook observations. |

## Scope and evidence

- The [schema 6 comparison](../../recordings/phase56/fix38/final/report.md)
  covers the 44 fixed live-23 through live-32 attempts and 19 supplementary
  live-33 through live-38 attempts. Together they contain **63 attempts and
  564,262 observations**. The earlier 47-attempt Phase 5.5 comparison has
  a different reference policy.
- [Live-39](../../recordings/live-39/analysis/report.md) contributes
  **two separate attempts and 18,628 observations** on the checkpoint.
  Neither is in the preceding 63-run statistics. The scores were 617,545
  and 219,175. Run 1 ended from depletion. Run 2 fell with 63% HP.
- The [final detector audit](../../recordings/phase56/fix38/final/audit.log)
  and [paired policy evaluation](../../recordings/phase56/fix38/final/release-evaluation.log)
  are saved results. The paired comparison displaced no protected presses,
  catches or stationary stops. An existing bad decision can reproduce
  perfectly. The live-39 failures illustrate that distinction.
- The [calibration events](../../recordings/phase56/fix38/final/release-fit/events.csv)
  contain 4,817 classified grapple or transfer presses. The labeling
  controller found 4,795 latches during the corresponding holds. Thirteen
  were unconfirmed and nine were censored. The separate
  [reviewed shot labels](../../src/calibration/attachment_labels.csv)
  contain 79 hits, three misses, six ambiguous and six interrupted shots.
  Controller confirmation is a useful screen. Only independently reviewed
  outcomes support conclusions about physical attachment.
- All coordinates use 960 × 740 reference pixels, with Y increasing downward.
  Decision age uses `observed_us` on both rows. Actual key duration uses
  gate transitions. The two measurements can differ by several milliseconds.
  The [evidence recipes](#reproducing-the-evidence) specify the joins.

## Live-39 release paths

The [three release records](../../recordings/live-39/analysis/issues.csv)
share the reason `lost-player`. Their recovery paths differ. In
[Controller::recover_pose](../../src/control/mod.rs), an existing swing
goes to reconciliation. An unconfirmed shot goes to pending recovery.
If all applicable paths decline, `suspend` releases an owned key, clears
`Flight` and discards the recent three-frame history. Continued detections
after that reset cannot restore the original hold.

### Outbound grapple at 5804

**Observed failure · live-39 run 2.** Chocolate raised HP from 53% to
64% at 5793. The controller fired at 5801 over a gap. The last complete
pose was at 5802. The [decision window](../../recordings/live-39/analysis/run-02/review-5781.csv)
and [diagnostics](../../recordings/live-39/run-02/diagnostics.csv) show
distinct advances on the same lamp track, ID 5132.

| Frame | Decision age (ms) | Hook center | Lamp X | Lamp X minus hook X | Recorded behavior |
| --- | ---: | --- | ---: | ---: | --- |
| 5801 | 0 | Absent | 578 | — | Grapple |
| 5802 | 19.804 | 363, 367 | 565 | 202 | Hold with full pose |
| 5803 | 34.685 | 401, 328 | 553 | 152 | Hold with hidden pose |
| [5804](../../recordings/live-39/analysis/run-02/frame-5804.png) | 60.654 | 439, 290 | 540 | 101 | Release despite `Flying` and `projectile=true` |
| 5805 | 71.699 | 476, 253 | 528 | 52 | Still moving right and up after key-up |
| 5806 | 86.597 | 455, 289 | 516 | 61 | Settling |
| 5808 | 118.252 | 430, 289 | 491 | 61 | Visual confirmation after key-up |

[Flight::pending_grapple](../../src/control/flight/grapple.rs) accepts
an outbound hook only through 60 ms on this path. Its other acceptance
branch needs `hook_in_range()` and a lamp offset of at most 75 px. At
5804, Y 290 passes the row test, but 101 px exceeds the offset limit.
The normal pending contact check also fails. The side-contact exception
only applies to transfers. The [tracker](../../src/control/belief.rs)
still accepted the outgoing motion. The 135 ms outer recovery check
had not expired. The recorded key-down lasted 60.615 ms.

**Proposed change.** Separate waiting for the first measurement from
following a measured projectile. After a credible launch, compare each
distinct leg with the shot origin, intended lamp, elapsed time, measured
scroll and fitted travel residuals. Keep the existing press only while a
plausible next observation can arrive within its original deadline.
A fast crossing of the lamp row is compatible with continued flight.
Require measured settling before declaring attachment.

**Regression.** Replay 5793–5808 from the start of the attempt. Check
the hold through the measured approach and forbid a latch at 5804.
Vary observation time on both sides of 60 ms with the same physical
progress. Remove the hook, reverse its direction, substitute another
lamp, repeat a sample and exceed the deadline. Each variant must expire
or reject on the corresponding evidence. The fall at 5863 cannot prove
the outcome of holding longer.

### Transfer at 5990

**Observed failure · live-39 run 1.** The
[transfer window](../../recordings/live-39/analysis/run-01/review-5981.csv)
shows a full pose at launch 5989, then a hidden pose with a measured
projectile at (375, 323) at [5990](../../recordings/live-39/analysis/run-01/frame-5990.png).
Lamp 2352 advanced from X 595 to 583. The hook was classified as flying
and unambiguous. Actual key-down lasted 19.660 ms.

- [Flight::press](../../src/control/flight.rs) initializes
  `healing_transfer` from pose loss at dispatch. Both face and feet
  were present at 5989, so this flag started false.
- [Flight::flying_transfer](../../src/control/flight/grapple.rs)
  requires [healing_trace](../../src/control/flight/healing.rs).
  The three marker centers at 5988–5990 were absent, 384 and 401.
  The trace cannot pass with two samples. This prevents switching to
  transfer recovery even with a measured outgoing hook.
- A third marker appears at 5991. The tracker later reports contact at
  5996 after release. Rush begins at 5998. Neither observation was
  available at the decision.

**Proposed change and regression.** Let the existing shot's measured
outbound motion carry the transition into partial visibility. Use the
two markers as corroboration and require further distinct support to
continue. Test zero, one, two and three markers, an unrelated cross,
missing or wrong lamp, projectile dropout and Rush entry. Preserve the
original shot ID, deadline and key-up interval. Extending the 60 ms
timer alone cannot solve this case.

### Confirmed swing at 2358

**Observed early release with a safe landing · live-39 run 2.** The hook
latched at 2324 and exited the visible area. HP rose at 2355. Faces at
2356–2357 rose from Y 321 to 308. The first healing marker appeared at
[2358](../../recordings/live-39/analysis/run-02/frame-2358.png) with
neither face nor feet. The [flight log](../../recordings/live-39/run-02/flight.csv)
shows `Exited`, distinct evidence, no overlap and no fitted marker residual.
The controller released 109.293 ms before its planned deadline. Ade was
grounded at 2390.

The visible-hook [handoff](../../src/control/flight/continuity.rs)
had no paired measurements to use. The [apex fallback](../../src/control/flight/swing.rs)
requires the older face to be at Y ≤305 and a gap under Ade.
The [first-cross bridge](../../src/control/flight/healing.rs)
requires at most 80 ms remaining and a gap spanning the right edge.
The observed floor spanned X 209–751. Several conditions independently
exclude these fallbacks. The [next marker centers](../../recordings/live-39/analysis/run-02/review-2352.csv)
rose from 298 to 287 to 276. Only the first was available at release.

**Proposed change and regression.** Estimate the validity of the existing
swing separately from the value of early landing. Give a first marker
after a witnessed exit a bounded consistency check against recent pose
and the fitted curve. Compare hold and release utility on floor, gap and
laser scenes. Preserve the safe landing as a control. Do not require a
longer hold merely because release was early.

The [batch update](../../recordings/live-39/analysis/updates.csv)
changed scroll uncertainty from 2.2641 to 2.2410 px. The saved
[comparison without carryover](../../recordings/live-39/analysis/run-02/without-carryover-diagnostics.csv)
had the same actions, reasons, deadlines and latch flags for all 5,868
observations of run 2. These releases provide no evidence of a harmful
batch update.

## Hook detection and the resolved regressions

**Resolved at this checkpoint.** The original Y 347 cutoff clipped the
live-38 run 6 projectile on 2978–2979 from 28 × 26 to 20 × 11 pixels,
below the 14-row minimum. The full-playfield [CUDA pass](../../kernels/scene.cuh)
now sees its center at (363, 350). The [pixel tests](../../tests/integration/hook.rs)
also cover centers at Y 389 and 403, entirely below the former boundary.
The separate 335–347 band in [route.rs](../../src/control/route.rs)
describes a Rush coin lane. The 347 in the [fast swing fit](../../src/model/default.json)
is a hook X support endpoint. Neither reinstates the detector crop.

Two different corrections matter on [live-38 run 6](../../recordings/live-38/analysis/report.md).

- At 2889 a clipped hook repeated after moving just three pixels. The
  confirmed swing can now consume the repeat allowance without refreshing
  evidence. Replay retains its original release at 2907.
- At 2979 a repeated outbound measurement can support the existing shot.
  The first distinct settled sequence at 2981–2983 can confirm it.
  Replay releases at 2999 when support expires. Historical outcomes
  diverge from the proposed inputs starting at 2889.

An **intermediate** full-height detector lost the Rush hook at
[live-26 run 5 frame 5729](../../recordings/phase56/fix38/rush-check/probe-26-5-5729.png).
The component had width 28, height 14, 289 matching pixels and four
rim hits. It failed the complete-body minima of 18 rows and 290 pixels.
The [Rush review](../../recordings/phase56/fix38/rush-check/README.md)
found nine partial measurements across eight shots. The final detector
retained all 95,029 prior hook observations, added 2,923 and adjusted
604 positions. The [final audit](../../recordings/phase56/fix38/final/audit.log)
supersedes the earlier comparison showing one removal.

### Remaining candidate filters

| Stage | Current rule | Potential lost evidence |
| --- | --- | --- |
| Pigment | R 53–65, G 58–68, B 97–112 | A tint or streak can split the colored interior. |
| Component | At least 95 pixels, width 16–34, height 14–33, at most 565 pixels, fill 40–90% | Cropping and connected clutter alter width and density. |
| Lamp row | Top ≤289 and bottom ≥288 relax the outline requirements | A row overlap alone says nothing about the identity of the lamp. |
| Complete outbound body | Width ≥21, height ≥18, area count ≥290 and at least four rim hits | Partial occlusion outside Rush can remove a moving projectile. |
| Rush exception | Positive Rush reading, width ≥27, count ≥236 and the same rim requirement | A missing Rush reading or one more occluded column can change eligibility. |

The [component measurements](../../recordings/phase56/fix38/hook/shapes.tsv)
include clipped widths of 12–14 px on live-25/4 at 1056, live-26/1 at
7413, live-26/3 at 4844 and [live-27/3 at 9583](../../recordings/live-27/analysis/run-03/frame-9583.png).
These are edge observations. Complete disappearance is expected as the
lamp leaves the playfield. Preserve partial evidence for an existing track
without using it to initiate a shot or establish a catch.

**Proposed change.** Keep bounded candidates with measured component
bounds, density, rim support and crop flags. Evaluate weak candidates in
Rust against the existing shot and visible target. Test one-pixel crops,
Rush streaks, healing tint, purple clutter, wrong lamps, a full candidate
buffer and no projectile. A weak candidate must not independently veto
a legal transfer. Preserve the [conflict checks](../../src/control/planner/rank.rs)
at live-36/2 frame 5130 and live-35/2 frame 8040.

## Hook width and contact

**Confirmed calibration defect.** [CUDA](../../kernels/scene.cuh) emits
`[x - 17, x + 18)` by `[y - 16, y + 17)` for every accepted hook.
The playfield crop can shrink the exported width. Interior width is
always 35 px even when the measured pigment spans only 27 or 28 px.
The [fitter](../../src/calibration/fit.rs) pushes `right - left` into the
training pool and stores its median as `hook_width`.

| Cache and sample | Interior observations | Width exactly 35 |
| --- | ---: | ---: |
| Intermediate full-height pass, live-33–38 | 31,504 | 31,504 |
| Final schema 6, live-33–38 | 31,507 | 31,507 |
| Final schema 6, live-23–38 | 91,115 | 91,115 |

The last row includes the preceding 19-run subset. The three additional
interior observations in that subset are Rush recoveries. No independent
sprite-width measurement enters this fit.

| Consumer | Effect of the exported width |
| --- | --- |
| [Online lamp association](../../src/control/learning.rs) | The same-lamp displacement residual may differ by 17.5 px, half the nominal hook width. |
| [Side contact](../../src/control/flight/grapple.rs) | Width must reach roughly 32.74 px, computed as 35 minus the 2.264 px scroll error. Interior boxes automatically pass this part. |
| [Ordinary hidden-pose contact](../../src/control/flight/grapple.rs) | Absolute offset plus half width must be ≤84 px. This leaves 66.5 px for integer center separation. |
| [Attachment tracking](../../src/control/belief/attachment.rs) | Box edges projected in lamp coordinates inherit the synthetic extent. Edge clipping affects the apparent width and center. |

The ordinary hidden-pose condition is one of several recovery branches.
The general [settling check](../../src/control/belief.rs) can use a wider
fitted offset and drift. In 4,777 three-row sequences with stable offsets,
six controller-confirmed contacts exceeded 66.5 px.

| Session / run | Launch frame | Action | Absolute offset at confirmation (px) |
| --- | ---: | --- | ---: |
| 28 / 1 | 6176 | Transfer during Rush | 67 |
| 33 / 2 | 6521 | Grapple | 72 |
| 34 / 2 | 7434 | Transfer | 67 |
| 34 / 3 | 2378 | Grapple | 67 |
| 36 / 2 | 10697 | Grapple | 73 |
| 36 / 3 | 11504 | Grapple | 78 |

At live-36/3 frames 11508–11510 the hook moved 412 → 396 → 379 and
the lamp moved 333 → 317 → 301. Absolute offsets were 79, 79 and 78.
Ade remained visible. This is a positive control for the behavior with
a pose. A future stress test could hide the pose on those same frames.

**Proposed change.** Preserve three quantities independently. Export the
observed component, estimate the sprite extent with clipping uncertainty,
and fit lamp-relative contact geometry from reviewed outcomes. Estimate
lamp displacement error from motion residuals. Compare raw measurements,
associations and actions separately. Version the [CUDA ABI](../../kernels/terrain.h),
[Rust layout](../../src/vision.rs), [scene cache](../../src/vision/cache.rs)
and model together if the representation changes. Keep historical logs
immutable and retain the old detector identity for exact comparisons.

## Rabbit groups and hazard history

**Reproduced detection loss.** The [obstacle search](../../kernels/scene.cuh)
marks a column when at least two of rows 590–593 are dark. A connected
span of 29–46 px can be a single obstacle. A span of 115–122 px can be
three rabbits, provided a platform edge is visible and all three outline
scores reach 15 at offsets −38, 0 and +38 px. No width from 47 through
114 qualifies. One broken base or one obscured outline can remove a group.

| Damage clip | Hit | Inspection frame | Contiguous widths near Ade (px) | Raw boxes |
| --- | ---: | ---: | --- | ---: |
| [live-25/4](../../recordings/live-25/run-04/damage-006904.rush) | 6904 | 6909 | 17, 77 | 0 |
| [live-26/1](../../recordings/live-26/run-01/damage-007836.rush) | 7836 | 7841 | 19, 17, 65 | 0 |
| [live-26/5](../../recordings/live-26/run-05/damage-007057.rush) | 7057 | 7062 | 8, 17, 76 | 0 |
| Same live-26/5 clip | 7057 | 7063 | 118 | 3 |

All three misses occurred **five frames after the hit**. They reproduce
loss of detector evidence during the effect. They cannot explain the
preceding collision. For live-32/5 at 606 a 39 px span was present but
the single-obstacle output was absent. Width alone cannot explain every
miss. Check the platform and color tests separately.

The [reviewed hazard scenes](../../src/calibration/hazard_scenes.csv)
and [final fit report](../../recordings/phase56/fix38/final/release-fit/report.json)
give the following positive-frame counts. Sampling methods differ.

| Sample | Detected | Missed | Observed recall |
| --- | ---: | ---: | ---: |
| Uniform obstacles | 30 | 2 | 93.75% |
| Directed obstacles | 16 | 5 | 76.19% |
| Uniform lasers | 46 | 0 | 100% |
| Directed lasers | 27 | 0 | 100% |

The two uniform obstacle misses were first-entry observations at live-27/1
1656 and live-33/1 1490. Detections followed 21.333 and 30.579 ms later,
with 423 and 426 px of initial lead. The directed misses include the
three examples above, live-27/4 8859 and live-32/5 606. Measure warning
time before contact separately from recall after contact.

[Hazard history](../../src/control/history.rs) requires prior confirmed
movement, a known scroll step and current floor support. It carries a
track for at most two misses and 50 ms, excludes hazards at or within
30 px ahead of the root, and only carries lasers at least 50 px wide.
It cannot repair all partial groups close to collision.

**Proposed change.** Score individual silhouettes first. Use expected
spacing, component fragments and motion to associate nearby rabbits.
Retain uncertainty for hidden members. Test one, two and three visible
members, clipped entry and exit, split and merged bases, coin clutter,
laser posts, Ade overlapping the base and a missing platform. Report
per-member recall, complete group coverage, false jumps and time from
first reliable warning to the last safe jump.

## Healing pose and marker limits

The [pose features](../../kernels/pose.cuh) and [scene selection](../../kernels/scene.cuh)
use several absolute cutoffs. During healing, the special search needs
at least 40 mint pixels, a positive HP reading, no Rush gauge and a
skin count from 60 to 250. When the glow is present the candidate center
must be within 60 rows of it.

| Pose | Face X | Face Y | Additional limits |
| --- | --- | --- | --- |
| Upright healing | 287–315 | 395–555 | At most 235 skin pixels, at least 64 mint pixels |
| Rotating healing | 260–310 | 305–475 | At least 75 skin pixels, at most 360 mint pixels, face above the glow when present |
| Blink fallback | Ear and eye templates | Ear scan 350–440, eye scan 460–525 | Low face count, under 40 mint pixels, positive HP and no Rush gauge |

A matching rotating face at Y 304 loses this special branch. The normal
pose detector can still find it. A missing HP gauge also removes some
recovery options. Preserve the distinction between unknown HP and zero.

The [frame decoder](../../src/physics/observations.rs) adds 22 px to the
exported marker center to obtain the lowest cross. The [attachment estimator](../../src/control/belief/attachment.rs)
uses a 30 px foot-to-cross overlap test. Its three samples must fit in
80 ms, with recent cross evidence, and its initial curve checks use 80 px
height and 45 px motion residuals. [Swing recovery](../../src/control/flight/continuity.rs)
uses the learned offset of 20 px, spread of 39 px and step of 37 px in
several paths. [Healing history](../../src/control/flight/healing.rs)
also has a 55 px movement bound and a speed range of 400–1,150 px/s.
These checks measure different quantities. A displacement, a position
offset and an error relative to the fitted curve need separate models.

| Final measurements | All 63 attempts | Live-33–38 subset |
| --- | ---: | ---: |
| Observations with a healing marker | 5,236 | 1,629 |
| Both foot and marker present | 2,414 | 746 |
| Absolute foot-to-lowest-cross offset over 30 px | 804 | 244 |
| Consecutive marker movement over 37 px | 38 | 13 |
| Consecutive marker movement over 55 px | 0 | 0 |

All 38 movements over 37 px were **downward**. They give no evidence for
loosening a rising-marker threshold. The 804 large offsets span different
phases. They do not represent 804 bad decisions. The same raw pair can
be useful across a rotation yet inadequate for grounding.

**Proposed change.** Fit conditional pose and marker residuals by flight
phase, visibility, elapsed time and distinct motion. Carry the most recent
actual support time separately for each source. Test a first marker after
exit, an overlapping pair before exit, stale feet, an unrelated cross,
a real landing, a repeated image, a shield and a laser. Keep the existing
[handoff controls](numeric-rules.md#pose-eligibility-and-handoff) alongside
the three live-39 cases.

## Pending shot timing

The [pending-shot branches](../../src/control/flight/grapple.rs) use
several clocks and limits. The [controller deadline](../../src/control/flight.rs)
and the session's hardware safeguards have independent authority.

| Limit | Branch affected |
| --- | --- |
| 50 ms | Maximum age of the last observed leg in one missing-projectile bridge |
| 60 ms | First-measurement grace, visible grapple ascent, and entry into some transfer-recovery paths |
| 80 ms | Settling pose history and several healing traces |
| 100 ms | Outbound transfer support and selected missing-hook checks |
| 135 ms | Outer bound on several healing recovery paths and the pending healing-transfer deadline away from the lamp row |
| 210 / 260 ms | Shot timeout without settling evidence and absolute pending timeout |

The following ages use controller observation time from the press row to
the event. They condition on a controller latch during the original hold.
The [earlier fit](../../recordings/phase56/fix38/refit/events.csv)
and [final fit](../../recordings/phase56/fix38/final/release-fit/events.csv)
use different detectors. The same schema number can identify different
artifacts. Pin the detector and training identities as well.

| Event | Sample | Median ms | P99 ms | Maximum ms | Above 60 ms for first hook |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier first grapple hook | 2,823 | 38.524 | 68.847 | 93.178 | 68 |
| Final first grapple hook | 2,823 | 22.981 | 40.085 | 69.476 | 1 |
| Earlier first transfer hook | 1,972 | 25.013 | 63.278 | 98.678 | 28 |
| Final first transfer hook | 1,972 | 23.899 | 47.687 | 98.678 | 18 |
| Final grapple confirmation | 2,823 | 103.880 | 156.275 | 183.674 | — |
| Final transfer confirmation | 1,972 | 131.977 | 180.520 | 192.566 | — |

The fitter logs the first hook selected in its labeling policy's frame.
Scanning raw final CUDA boxes finds one late grapple and **two**
late transfers. The [offline cutoff](#the-offline-y-238-cutoff) explains
why 16 more transfers cross 60 ms in the event table. Live-35/3 launch 5879
has its first raw hook at 5883 after 69.476 ms, with the pose visible.
Live-39/2 already had a hook after 19.804 ms and lost the hold during
ascent. Time to first appearance and time to finish the outbound leg
are different prediction problems.

**Proposed change.** Estimate time to first usable measurement, next
distinct progress, settlement and confirmed attachment separately for
grapples and transfers. Validate on later whole attempts with and without
healing. Keep one immutable outer deadline. A duplicate spends time,
adds no velocity or latch evidence, and cannot start a retry.

### The offline Y 238 cutoff

**Confirmed measurement bias.** Schema 6 live tracking accepts a
plausible outbound hook above Y 238. The calibration job still uses the
older selection rule when generating its own first-hook labels.

1. The [fitter](../../src/calibration/fit.rs) constructs
   `Controller::new(Policy::predictive(true))` for each archive.
   This [constructor](../../src/control/mod.rs) enables tracking and
   leaves the online model unset.
2. In [Belief::observe_hook](../../src/control/belief.rs), the modern
   branch requires a learned motion profile with schema ≥6. Without
   that profile and without a previous hook, `y < 238` discards the
   candidate. With tracking enabled, the selected hook replaces the
   frame's raw hook.
3. The fitter's `events` function looks for the first selected
   `ds[k].frame.hook` after the press and before key-up. It logs
   `first-hook` with provenance `measured`. That value enters the
   response pool. The first sample and the remaining outbound legs
   also determine eligibility for launch and travel fitting.

Across the 4,795 controller-confirmed shots, **17 first-hook frame
indices differed** from the first raw CUDA hook after the same press.
All 17 were transfers. Each raw center lay at Y 213–234 and the preceding
raw scene had no hook. Sixteen selected ages exceeded 60 ms while the
corresponding raw ages were below 60 ms. One delayed label remained
below 60 ms. No crossing occurred in the opposite direction.

| Live session / run | Press | First raw frame | Raw Y | First selected frame | Split |
| --- | ---: | ---: | ---: | ---: | --- |
| 23 / 3 | 3958 | 3960 | 233 | 3963 | Training |
| 24 / 1 | 10131 | 10133 | 218 | 10136 | Training |
| 24 / 1 | 11626 | 11628 | 232 | 11631 | Training |
| 25 / 5 | 4123 | 4125 | 228 | 4127 | Training |
| 26 / 3 | 3500 | 3502 | 228 | 3504 | Training |
| 28 / 1 | 6133 | 6135 | 222 | 6137 | Training |
| 29 / 4 | 3723 | 3725 | 228 | 3727 | Training |
| 30 / 2 | 7154 | 7156 | 233 | 7158 | Development |
| 31 / 3 | 8320 | 8322 | 222 | 8323 | Validation |
| 32 / 2 | 2931 | 2933 | 222 | 2935 | Validation |
| 32 / 3 | 9779 | 9781 | 232 | 9784 | Validation |
| 32 / 3 | 10932 | 10934 | 234 | 10937 | Validation |
| 34 / 3 | 10008 | 10010 | 232 | 10013 | Regression |
| 35 / 1 | 9334 | 9336 | 213 | 9338 | Regression |
| 35 / 2 | 9530 | 9532 | 234 | 9536 | Regression |
| 37 / 1 | 6526 | 6528 | 222 | 6530 | Regression |
| 38 / 3 | 8429 | 8432 | 221 | 8433 | Regression |

For example, live-35/2 at 9530 had a raw hook after 33.751 ms, but
the label appeared after 98.678 ms. These ages use observation time.
For the following sensitivity calculation the origin switches to actual
dispatch time to match the fitter. Use all 708 training transfers with
a first-hook event, including those without a latch. Compare each event
with the earliest raw candidate between the press and the selected row.

| Dispatch to observation | Median ms | P95 ms | P99 ms |
| --- | ---: | ---: | ---: |
| Current selected first hook | 23.805 | 35.188 | 59.008 |
| Earliest raw hook on the same shots | 23.805 | 34.264 | 38.495 |

The median used for the transfer response coefficient is unchanged
in this comparison. The difference in the tail matters for any future
timeout fit. Raw marks can include clutter, and a delayed label can
also omit a useful launch sample. The table measures sensitivity to
sample selection. It does not validate every raw mark as a projectile.

**Proposed change and regression.** Retain separate timestamps for
first raw candidate, first associated outgoing hook, first settled
contact and controller confirmation. Review these 17 cases against the
pixels, lamp motion and launch history. Pair them with wrong-lamp and
purple-clutter controls and matched Y 237, 238 and 239 fixtures.
Keep the historical policy for exact replay. Version the labeling
method, refit on training sessions only, and compare response tails,
launch offsets, censored legs and downstream actions on later sessions.
Avoid using the candidate model to certify its own labels.

## Transfer eligibility and projectile reach

[Flight::airborne_action](../../src/control/flight.rs) requires the
highest observed Y to be at most 305 and the current tracked Y to be at
least 40 px lower on screen. If the best sampled apex is Y 306, this
branch does not reach ordinary alignment, closing-window comparison,
rescue or ranking. A missed apex during occlusion could therefore remove
every transfer option in this branch. The precise Y 306 failure is a
stress case rather than a verified historical loss.

Once this gate opens, the remaining checks have narrower effects.

| Consumer | Conditions and effect |
| --- | --- |
| [Ordinary transfer](../../src/control/route.rs) | Lamp X 400–610, face Y 290–425, normalized height 305–370. The angle formula still uses 38 px right and 27 px up per tick. Closing and rescue paths can act outside this band. |
| [Ordinary grapple](../../src/control/route.rs) | Lamp X starts at 397, with reach stepping from 520 to 580, 610, 660 or 700. Rush caps X at 530. Time boundaries include 169, 197, 305, 380 and 425 ms. One last-tick exception uses 800 px/s. |
| [Gap rescue](../../src/control/planner/window/gap.rs) | Requires a new complete pose, owned released swing, verified fatal gap or eligible laser, positive HP, no Rush gauge and at most one second remaining. Unknown terrain cannot prove death. |
| Target and descent checks | At least three target samples, one forward lamp beyond root +100, lamp row 287 ±5, positive progress, age ≤70 ms, ground probability ≤0.25. Three active full poses over 15–80 ms, strictly descending face, lamp steps 1–55 px, face X 266–303 and descent 5–25 px per tick. |
| [Projectile simulation](../../src/physics/projectile.rs) | Seven launch-height knots and up to seven outward ticks. Relative inner rectangle X −55…0 and Y −85…−18. Outer rectangle X −73…18 and Y −100…32. Core support needs a simulated tick inside, face Y 311–413 and first projected center Y 260–375. Measured rise error can widen the upper edge for marginal support. |
| [Action ranking](../../src/control/planner/rank.rs) | The training maximum X 676 is adjusted by speed × transfer response time before removing immediate core credit. A plausible rescue can still be considered. An aligned reference can also survive an uncertain comparison. |

The [schema 6 profile](../../src/model/default.json) separates measured
transfer travel from the steeper initial grapple. The transfer median
rise is 26 px per tick. The simulation uses a pose-conditioned slope.
Pooling both shot types had produced a 35 px median. Keep the older
angle heuristic visible in diagnostics while comparing the two forecasts.

### Successful controls outside individual ranges

The following counts join final labeling events to the original live
press rows. Each row is an independent screen and several can describe
the same shot. Speeds are logged integer values at launch.

| Among 1,481 confirmed non-Rush transfers | Count |
| --- | ---: |
| Lamp X above 610 | 216 |
| Lamp X above the unadjusted training maximum 676 | 13 |
| Face X outside 266–303 | 11 |
| Detected face Y outside 311–413 | 9 |
| Speed above 977 px/s | 71 |
| Speed above 1,006.4 px/s | 3 |

For example, live-38/3 at 9867 had face X 308 and speed 980 px/s.
It used the ordinary transfer path. The 13 launches beyond X 676 do
not by themselves violate the adjusted bound. The screens identify
successful controls that a replacement policy must preserve.

**Proposed change.** Fit descent phase and uncertainty from the last
distinct poses and swing curve, including a missing apex. Compare a
measured legal shot now, waiting for a usable observation, and coasting
on the same timing and motion scenarios. Distinguish a missed physical
intersection from insufficient model support. Preserve current target
evidence, airborne ownership, cooldown, no conflicting hook, no repeat
retry and measured terrain. A prediction can guide evaluation but cannot
create a lamp, confirm a catch or authorize a new press by itself.

## Physics and planner consistency

The [reference model](../../src/physics/reference.rs) accepts jumps at
508–878 px/s and swings at 584–977 px/s with hook X 359–523. Those are
ranges of measured support. The [fast correction](../../src/physics/fast.rs)
has a separate fitted domain through about 1,006.4 px/s, hook X 347–471
and release timing measured relative to the fit origin. It depends on
the existing 640 ms hold schedule.

| Consumer | Forecast used at the checkpoint |
| --- | --- |
| [Actual latch](../../src/control/flight/swing.rs) | Tries the reference swing first, then the conditional high-speed correction for eligible non-Rush shots. |
| [Ordinary jump landing](../../src/control/flight.rs) | Uses the reference jump support through `physics::landing`. The [first-action evaluator](../../src/control/planner/first.rs) can separately use fitted jump duration and error. |
| [Future beam swing](../../src/control/planner.rs) | Uses the reference trajectory. An unsupported future swing adds a risk cost and ends that branch. |
| [Gap rescue continuation](../../src/control/planner/window/gap.rs) | A short descent estimate can inform current coast. The next projected swing still uses the reference trajectory. |

Of 2,739 confirmed non-Rush initial grapples with recorded speed,
292 were initiated above 878 px/s. Those observations demonstrate a
coverage issue in the jump forecast. They cannot validate a landing
curve because a grapple interrupts the jump.

Other timing assumptions include 95 ms for a grapple, 134 ms for a
transfer and approximately 50 or 60 px of post-contact offset. Rescue
can instead use projected contact plus two ticks. Both execution and
ordinary beam expansion subtract 462 ms from predicted contact to
schedule release. Ordinary release is bounded at 450–820 ms. Rush uses
455 ms and the fast or unfitted fallback uses 640 ms. The beam stops
considering a lamp below X 397, starts future swing transfer checks after
65% of modeled duration and keeps up to three launch times per expansion.

**Proposed change.** Share one forecast interface returning the applicable
model, support, time and position interval, and reason for abstention.
Apply the same conditional high-speed fit to projected continuations
only when the assumed release is supported. Measure error on completed
landings by speed, hook position and release schedule. Treat a transfer
as a censored landing. Never clamp speed into support or widen the fit
based on a single confirmed catch.

## Other boundaries to monitor

| Area | Risk and recommended check |
| --- | --- |
| [Motion](../../src/physics/motion.rs) and [lamp association](../../src/physics/projectile.rs) | Several paths cap displacement at 55 px. At 978 px/s four nominal ticks travel about 65 px. The 27,736 screened matching adjacent steps in the recorded shot windows reached only 34 px. Stress a four-tick advance, a duplicate and a 38 px coin-grid alias. Prefer time-scaled uncertainty when there is corroborating fixed terrain. |
| [Clipping](../../src/control/belief/attachment.rs) | Predicted remaining width ≤22 px, prior left within 20 px of the edge, position errors 5 or 9 px and 80 ms history can flip exit to missing or contradictory. Verify slow clipped movement and fast disappearance on both sides of each boundary. Keep the last distinct support timestamp. |
| [Laser segmentation](../../kernels/scene.cuh) | Rows 559–572 supply at least five green pixels per accepted column. Three saturated pixels mark a core column. The span requires ten supporting columns and six core columns. Test thin, clipped and split beams alongside pale healing flashes. The small reviewed set contains no observed laser miss. |
| [HP and Rush](../../src/control/gauge.rs) | After Rush, two readings with a changed pose or distance and a drop of 0–1 percentage point establish stable HP. A heal or damage during the wipe can defer recovery. Keep unknown, empty and positive HP distinct. Check the 9% [Rush entry jump](../../src/control/mod.rs) against actual remaining flight time. |
| [HUD and result recognition](../../kernels/hud.cuh) | Live-38's 110,550 card had 11 lit rows in the second narrow 1 where the old test needed 13. Schema 6 added adjacent stem evidence. Live-39 recognized the card. The final fit still reports eight isolated counter decreases in live-25/26. Cover fading cards, narrow glyphs, missing readings and totals with [versioned counter checks](../../src/calibration/coin_checks.csv). |
| [Ending classification](../../src/session/play/ending.rs) | Automatic depletion recognition requires a last positive reading of 1%, at least two seconds at zero, further travel and a recent full pose. A 2% → 0% skip can stop a batch conservatively. Keep ambiguous endings ineligible for automatic restart. Live-39 contains both genuine depletion and a fall. |
| [Route value](../../src/control/planner/world.rs) | Ordinary utility gives gold twice the silver value, three units per HP, 24 for a shield and an initial hit cost of 18. The score ratio is ten to one. Compare changes with the calibrated score path on matched decisions after protecting survival. Keep product preferences separate from fitted physical rules. |

## Reproducing the evidence

The local artifacts under `recordings/` are Git-ignored. Keep images,
archives, account data and per-frame exports local. The
[corpus workflow](workflow.md#prepare-the-corpus-and-fit) and
[comparison commands](workflow.md#compare-and-reproduce) describe how
to regenerate evidence. The following conventions matter when checking
the figures in this document.

1. **Pin identities.** Use the [final manifest](../../recordings/phase56/fix38/final/verified.json),
   final normalized scenes under `recordings/phase56/fix38/final/scenes/`
   and the [release fit](../../recordings/phase56/fix38/final/release-fit/model.json).
   Its training identity starts with `c9942d00`. The intermediate fit
   starts with `0e3431a5`. They share a schema number. Keep their event
   tables and metrics separate.
2. **Join observations.** Use the original full RUSH0003 archives,
   frame index, both clocks and focus. For offline labeling only, join
   events by session, attempt and dispatch timestamp. Select a grapple
   or transfer with a controller latch during its hold. Subtract the
   press row's observation time from the event's observation time.
   Sort durations and take the nearest zero-based index
   `round(q × (n − 1))`. For raw-hook latency, inspect every subsequent
   scene through that latch and take the first raw hook. Never feed gate
   keys, labels or future observations into controller replay.
3. **Check geometry.** Count interior raw hook centers at X 230–733.
   For the stable-offset screen, use the latch row and two previous
   rows. Require exactly one hook and one lamp in each, hook Y within
   two pixels of 288, and all signed offsets within two pixels of the
   last offset. Count the final absolute offset once per shot. This
   screen can include repeats and supplies no independent latch label.
4. **Check motion and healing.** In the original shot rows through
   twelve observations after confirmation, take adjacent measured
   hook/lamp pairs on the same row band, positive lamp travel and
   relative offset change ≤2 px. Count marker and foot overlap from
   raw scenes, using marker center Y +22. Compute marker steps only
   between adjacent rows with markers in the same run.
5. **Check hazard examples.** Match the selected clip timestamps to
   the full run. Count continuous dark spans in rows 590–593 using
   R <37, G <34 and B <40. The example table shows spans at least
   eight pixels wide with midpoint X below 500. Compare with raw boxes
   before history supplementation. Never count a clip as another run.
6. **Keep live-39 separate.** Inspect original flight, frame, diagnostic
   and object rows around the three incidents. For future comparisons,
   preserve all 63 baseline attempts and evaluate these two later
   attempts separately until formally included in the corpus. After the
   first changed input, subsequent recorded images support diagnostic
   comparisons only. They cannot establish the alternate outcome.

## Implementation order and validation

1. Cover the three live-39 releases and neighboring successes. Record
   which condition ended recovery, measurement age, visible target,
   hook phase, candidate rejection and remaining deadline. Separate
   pending projectile continuity from confirmed swing recovery.
2. Separate raw and selected hook timing, preserve measured hook geometry
   and test partial silhouettes. Refit width, motion and attachment
   uncertainty. Address fragmented rabbits separately.
   Run a fresh CUDA comparison for detector changes
   and audit every removed or replaced positive measurement.
3. Fit pose-conditioned healing evidence and a descent estimate that
   handles a missing apex. Compare immediate fire, wait and coast before
   applying utility preferences. Test high-speed support consistently
   across execution, rescue and beam expansion.
4. Add offline sensitivity checks around gameplay thresholds. Perturb
   an individual measurement by ±1 px or ±1 ms, then exercise correlated
   timing and motion changes. Compare the first divergent action, lost
   successful presses, early releases, false holds, warning lead,
   association errors, calibration coverage and decision latency.
5. Compare frozen, online and batch modes, verify the chronological
   journal, and keep the original Phase 5.5 comparison separate. Preserve
   the one-action-per-observation policy and balanced input. Never let
   adaptation weaken focus, F12, stale capture, terrain, stationary,
   maximum hold, key-up spacing, watchdog or verified restart checks.

The [inventory scanner](../../src/calibration/inventory.rs) currently
groups lexical rules by file and consumer in `src/control`, `src/physics`
and `kernels`. A changed value in an already reviewed function can
inherit its previous rationale. Extend review to expression-level changes
and to decision-relevant model and session consumers. Record the units,
source, support range, failure mode, boundary regression and whether a
rule controls safety, geometry, timing or a scoring preference. Treat
the audit as a review aid. Passing it alone establishes no gameplay result.
