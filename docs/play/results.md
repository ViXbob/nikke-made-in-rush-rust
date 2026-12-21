# Automatic play results

## Training record

**753,240 points** in live-42, run 6, at 5,426 metres. The controller
confirmed all 162 dispatched shots. The result card shows 4,054 gold
and 1,588 silver. The run ended after HP depletion. The preceding run
scored 716,960, also above the 700,000 goal.

Use the highest verified score as the gameplay benchmark. The latest
batch and the latest commit can have lower scores. The [session log](../../recordings/live-42/runs.csv)
and [result card](../../recordings/live-42/analysis/result-06.png)
are local. The card is saved at the start of the following attempt.

## Phase 5.6 training results

The first three batches used one elevated process each, three verified
training restarts and no score cutoff. [Live-34](../../recordings/live-34/analysis/report.md)
used the first profile and scored 396,755, 302,295 and **513,360**.
It accepted a timing change after run 1 and rolled back after run 2.

[Live-35](../../recordings/live-35/runs.csv) used the
[version 2 profile](../../recordings/live-35/run-01/snapshot.json) in `--phase56 batch` mode.
Its best score was **536,805**, below the [record](#training-record).
This checkpoint preserves the experiment and its open recovery case.

| Run | Verified score | Frames | Confirmed shots while held | Processing p99 while armed | Change for next run |
| --- | ---: | ---: | ---: | ---: | --- |
| [1](../../recordings/live-35/run-01/attempt.json) | 488,775 | 10,787 | 95 / 95 | 2.647 ms | Accepted scroll error update |
| [2](../../recordings/live-35/run-02/attempt.json) | **536,805** | 11,285 | 103 / 103 | 2.687 ms | Kept the current model |
| [3](../../recordings/live-35/run-03/attempt.json) | 434,810 | 9,925 | 84 / 84 | 2.974 ms | Batch complete |

The three archives contain 31,997 frames and 601,597 detections. The
gate recorded 498 presses and 498 releases. All attempts ended on
stationary screens with Space up. Across 31,530 armed observations,
the p99 of `processed_us - observed_us` was 2.798 ms with recording
enabled. [Chronological replay](../phase-5.6/workflow.md#reproduce-a-saved-batch)
reproduced each decision trace and update.

Run 1's scroll error estimate fell from 2.2641 to 2.2424 px after
validation on 40 later blocks. Runs 2 and 3 started with the same
updated model. Timing and healing alignment stayed unchanged.
Three attempts cannot establish a score gain from learning.

### Live-35 healing release

The controller confirmed all 282 shots, but one confirmed swing ended
early. In [run 2](../../recordings/live-35/run-02/flight.csv), HP rose
from 21 to 31 at frame 10967. The hook clipped at X 223 on frame 10984,
repeated on 10985 and left view at 10986. The healing marker was still
rising over a laser. The controller chose `Release / lost-player`
254.311 ms before the scheduled deadline. The gate sent key-up
252.393 ms early. HP fell from 30 to 20 at 11025.

The [clip](../../recordings/live-35/run-02/healing-010967.rush) contains
both events. The recorded frames cannot establish whether holding longer
would have prevented damage. The later `lost-player` releases at 11098
and 11147 ended jump taps. Keep those separate when reviewing the
[recovery cases](../phase-5.6/README.md#live-34-and-live-35-review-cases).

In [schema 3 replay](../phase-5.6/design-and-status.md#two-different-healing-failures)
the controller holds through 11001, releases at the scheduled
observation 11002 and proposes another transfer at 11017. This change
has no measured live outcome yet.

### Live-40

The [recorded batch](../../recordings/live-40/analysis/report.md) used
schema 7. Its first attempt scored **157,940** at 1,112 metres. All 27
shots confirmed while held. The controller missed the next transfer
during healing, took laser damage at 4084 and missed a jump during
the blink. The fall from 78% HP ended the batch with Space up.
The [schema 8 follow-up](../phase-5.6/design-and-status.md#live-40-follow-up)
has only been evaluated offline.

### Live-39

The [schema 6 batch](../../recordings/live-39/analysis/report.md) ran
two training attempts before stopping on a fall. Run 1 scored **617,545**
at 4,445 metres and depleted HP. Run 2 scored **219,175** at 1,612 metres
and fell with 63% HP. The sole accepted adjustment changed scroll
uncertainty from 2.2641 to 2.2410 px. Run 2 had identical decisions,
deadlines and latch flags when replayed without the adjustment.
The [schema 7 comparison](../phase-5.6/design-and-status.md#live-39-follow-up)
is offline only.

### Live-36

The [schema 3 batch](../../recordings/live-36/analysis/report.md)
ended with depleted HP in all three attempts. No abrupt damage clip
triggered. Motion updates improved the subsequent scroll error quantile
loss by 1.70% compared with online-only replay, with no different actions.

| Attempt | Verified score | Frames | Confirmed while held | Processing p99 |
| --- | ---: | ---: | ---: | ---: |
| 1 | 529,620 | 11,235 | 104 of 105 | 2.641 ms |
| 2 | 503,175 | 11,175 | 101 of 101 | 3.207 ms |
| 3 | **538,950** | 11,621 | 112 of 112 | 2.842 ms |

Run 3 released 82.483 ms early during [healing](../../recordings/live-36/run-03/healing-003324.rush)
at frame 3339. Ade landed at 3379 with HP unchanged at 91. The verified
result agreed with 3,847 metres, 2,932 gold and 1,530 silver. Reading
1,538 silver in the detector log added 40 points to the reconstructed
score only. See the [schema 4 review](../phase-5.6/design-and-status.md#live-36-follow-up)
for the offline corrections.

### Live-37

The [schema 4 recording](../../recordings/live-37/analysis/report.md)
ended at **290,990** after Ade fell with 45% HP. The requested batch
stopped after the first attempt. There was no next attempt to receive
an update. The healing hold reached its release at frame 5676.
Rush interrupted a transfer at 6376, leaving its outcome unknown.
The [schema 5 comparison](../phase-5.6/design-and-status.md#live-37-follow-up)
targets the missed transfer over the final gap at 7105.

### Live-38

The [six-attempt batch](../../recordings/live-38/analysis/report.md) used
schema 5. Runs 1–5 scored 486,330, **589,825**, 575,290, 491,525 and
489,755 before HP depletion. Run 6 ended in a fall from 99% HP, which
stopped the batch. Its [training card](../../recordings/live-38/analysis/run-06/post-run.png)
shows **110,550**, matching 782 metres, 627 gold and 200 silver.
The original unverified score field stays blank. The corrected result
reader cannot retroactively authorize another attempt or learner update.

The [schema 6 review](../phase-5.6/design-and-status.md#live-38-follow-up)
covers the two early releases at 2889 and 2979. The four last-resort
transfers in runs 2 and 4 remain separate positive controls.

## Phase 5.5 training results

| Session | Best run | Verified score | What to inspect |
| --- | ---: | ---: | --- |
| Live-28 | 3 | 589,045 | NEW RECORD banner and result verification |
| Live-29 | 1 | 567,365 | Healing, timing and obstacle regressions |
| [Live-30](../../recordings/live-30/analysis/report.md) | 3 | **671,975** | Earlier training record |
| [Live-31](../../recordings/live-31/analysis/report.md) | 3 | 595,445 | Three HP-depletion endings in five runs |
| [Live-32](../../recordings/live-32/analysis/report.md) | 5 | 528,160 | Two missed gap transfers and one early release during healing |
| [Live-33](../../recordings/live-33/analysis/report.md) | 3 | 463,580 | Last-resort catch, early healing release and high-speed gap |

Live-28 scored 483,215, 145,615 and **589,045** in training. The third
run reached 4,099 m and 8,021 coin points. Its extra transfer at 10461
attached at 10469. The NEW RECORD banner prevented automatic verification
and ended the batch. The screenshot and an offline digit check confirmed
the score. The second run exposed a release during healing over a laser
at frame 3626. The batch processed 99% of armed observations within
3.624 ms with recording enabled.

In live-32, CUDA replay matched 44,266 observations and 800,688 tracked
objects. The previous controller would have jumped at 1% Rush in run 2.
The new controller waited. All other input sequences were unchanged.
The [design notes](../phase-5.5/README.md#live-32-design-proposals)
describe the two control problems investigated after that batch.

Live-33 scored 352,860, 409,370 and **463,580**. The first run confirmed
the last-resort transfer at frame 8500. The second run exposed an early
release at frame 1097 on an identical image after 17,101 µs. Checkpoint
`02bb9f6` retains that regression for the
[Phase 5.6 acceptance cases](../phase-5.6/README.md#live-33-acceptance-matrix).
Replay reproduced all 29,010 actions and all 540,095 detected objects.
These three recordings remain separate from the fixed 44-run suite.

## Replay results

The [fixed regression suite](../FIXTURES.md) checks 44 complete live runs.
At the historical baseline `8e1226a`, the two policies produced the
following decisions on the same 375,651 observations.

| Policy | Jump | Grapple | Transfer | Release | Frames differing from the original action |
| --- | ---: | ---: | ---: | ---: | ---: |
| Phase 5 | 2,496 | 1,876 | 1,278 | 5,650 | 882 |
| Phase 5.5 | 2,493 | 1,874 | 1,307 | 5,674 | 549 |

Every proposed press has a release. The live logs span different
controller versions. The [expectations](../../tests/unit/control/live/expectations.rs)
record the exact frames where each policy differs from the original.
The difference counts include holds and releases. They measure
reproducibility. They cannot establish the outcome of a shot that the
game never received.

Use [decision replay](../PLAY.md#review-decisions-offline) with the
matching `frames.csv`. The original focus flag enters the controller.
The recorded action is used only after the controller has made its
decision.

## Earlier live results

The following results document earlier development. Sessions before
live-23 lacked full frame archives and have been retired from the test
suite. The first retained session appears under [Rush Mode](#rush-mode-training-results).

### First keyboard trials

The first test stopped after one 105 ms Space tap. Windows accepted the
virtual-key event, but Ade stayed on the ground. With scan codes, the
next run scored **162,120** on the results screen. The player started
manually and armed the controller with F8. About 65 seconds elapsed
from the first automatic press to the last release.

| Action | Attempts | Confirmed by the detector |
| --- | ---: | ---: |
| Jump | 34 | 34 |
| First grapple | 25 | 25 |
| Chandelier transfer | 2 | 1 |

Takeoff appeared 45–67 ms after the jump decisions. All 61 presses had
matching releases. On the last transfer, the detector lost the player
217 ms after the press. The controller released Space and stopped when
it could no longer recognize gameplay. A separate read-only check decoded the
score. The log cannot establish why the run ended.

### Training runs with automatic restart

Each row used a revised controller. The attachment counts come from
observed hook motion. A dash means the run had no transfer attempt.

| Version tested | Score | Jumps | Confirmed first grapples | Confirmed transfers |
| --- | ---: | ---: | ---: | ---: |
| Transfer timing and automatic start | 59,870 | 12 | 9 / 9 | — |
| Track the hook during brief occlusions | 164,040 | 30 | 20 / 21 | 1 / 1 |
| Delay takeoff for long gaps with a gold arc | 68,670 | 17 | 9 / 10 | — |
| Wait for a lower first shot on descent | 113,300 | 24 | 16 / 16 | — |
| Recognize mixed arcs and small obstacles, retain motion through pose loss | 247,995 | 43 | 30 / 30 | 9 / 10 |
| Wait for a transfer latch during a healing flash | 51,540 | 12 | 6 / 6 | — |
| Distinguish healing from a laser and use moving coins under Ade | 191,940 | 35 | 22 / 22 | 3 / 3 |
| Track the swing through chocolate healing after the hook leaves the screen | **307,555** | 49 | 35 / 35 | 12 / 12 |

All 397 automatic presses in these runs had matching releases. The
164,040 run transferred successfully, then missed a first grapple at
anchor X = 684. The 68,670 run missed a first grapple at X = 609.
The 113,300 run returned to a platform after the last grapple and then
lost the player repeatedly. The exact cause of the fall is uncertain.

The **247,995** run reached 1,851 m with 1,202 gold and 559 silver
coins. The controller jumped two standalone obstacles and confirmed
all 43 takeoffs. It saved 6,507 frame rows, 105,173 object rows and one
[damage clip](data.md#damage-clips). Both replay passes matched the original
observations on all 41 clip frames. A separate read-only result check
and screenshot confirmed the score after play stopped on a stationary
scene. That stop leaves the automatic score field blank in `runs.csv`.

On the last transfer a chocolate pickup restored HP from 52% to 62%.
At frame 6476 the healing effect covered Ade's lower body. The hook
was visible at the chandelier, but the feet were missing and the
controller released Space before it had three latch observations.
The hook kept moving with the chandelier while Ade descended into the
gap. This single attempt cannot establish whether a longer hold would
have saved the run.

The follow-up tests separated the green healing effect from the
saturated core of a laser. A later change preserved the swing after the
hook reached the edge of the screen. The retained [healing cases](../../tests/unit/control/transfer/healing.rs)
exercise the resulting behavior on complete frames.

The **307,555** run reached 2,320 m. At frame 4202 a chocolate pickup
restored HP from 65% to 75% while Ade swung above a laser. The controller
followed the visible hook through frame 4211, then used the healing
crosses for 18 frames. It released Space at 4230. Ade reached the floor
at 4255. The landing was clear, so the run did not exercise a transfer
using the crosses alone. Both recorded HP clips matched the live HUD
and detections on all 250 frames.

Late in the run the detector saw a laser hit at 2,163 m. The last gap
had another chandelier, but the controller never attempted that shot.
Its center moved from X = 619 to 591 between observations. By then
Ade had descended beyond the current timing window. The controller
lost the pose over the gap and stopped after four stationary observations.
The last frame reported 1,458 gold. The result card showed 1,450 gold,
611 silver and 3,511 coin points. Use the result card for the final totals.

Replaying the 307,555 observations with Phase 5 advances the shot over
the laser from frame 6995 to 6993 and adds a transfer at frame 7401
over the final gap. The laser clip covers the first change. The last
gap uses the saved detector boxes. Neither recording shows whether a
different shot would succeed.

### Phase 5 training result

The first menu-start trial ended on a **241,810** training card at
1,852 metres with 2,642 coin points. The detector confirmed 29 grapples
and eight transfers. All 71 presses had releases. The controller saved
6,197 observations and 103,096 object rows. Processing from callback
entry through the input check took 5.33 ms at p99 with clip capture
enabled. No sustained HP change triggered a clip.

At frame 6042 the predicted landing was X = 712 with a 43 px margin.
The floor ended at X = 751 in the image. The controller rejected the
jump because four pixels of the margin were offscreen. Ade reached a
row of three obstacles and the visible shield disappeared at frame
6057. The detector then lost her pose repeatedly. The jump at 6101
cleared the short gap. Frames 6151–6168 lacked a pose during the next
takeoff window. When the pose returned at 6169 the floor ended at
X = 285, already behind Ade.

The subsequent offline change treats overlapping obstacles as one
collision and proposes `edge-obstacle` at 6042. The recorded floor under
Ade was clear across all six samples in the landing window. Live success
is unverified. The score reader also checks the second row of the gold
rim when the first is dim. A read-only check confirmed the result.

Three follow-up training runs scored 83,330, 277,375 and 281,195.
Ade returned to the floor after all 26 jumps with an obstacle ahead,
including two over overlapping pairs at 737 and 730 px/s. Every jump
had a fully visible landing interval. None exercised `edge-obstacle`
under the original 845 px/s conditions. All three runs ended over gaps
during chandelier sequences. Replaying the logs with the revised
controller keeps Space down at frames 2615 and 7003 in the first
and third attempts. In the second it proposes a transfer at frame
7084 when the approaching lamp reaches X = 676 at 868 px/s.

The next training batch scored 57,750 and 198,865. All 29 first
grapples and the single transfer latched. The fastest shot was at
753 px/s. The previous and revised controllers chose identical actions
on these 6,803 frames, leaving the new transfer and recovery cases
unverified live. In the first attempt healing hid Ade's feet on the
platform before a gap. In the second it hid her pose before a grapple.
During the ensuing damage flash a split laser produced four zero
motion estimates while the coins kept moving. The stationary safeguard
ended control before the result appeared. A later read-only check
confirmed the second score.

Replaying those endings with the healing detector recovers 42 frames
of foot positions in the first run and 21 in the second. The controller
proposes a gap jump at frame 2016 and a grapple at 4698. At 4746 the
coins move 13 px while the laser is split around Ade. The controller
keeps running through the final recorded frame. The original inputs
did not include those two presses, so replay cannot show their outcomes.

The subsequent batch scored 157,905, **353,480** and 163,085. Both
laser hits split the beam around Ade. The controller stayed active
through all 34 split-beam observations. All three runs ended after a
chocolate pickup during a rotating descent. The live detector missed
the transfer window. The follow-up detector looks above the face for
costume ink during the opening flash, while the lowest healing cross
is still below the face. The new airborne poses cannot establish ground
contact. In replay they yield transfers at 4382, 8509 and 4261. Those
three shots have not been tested live.

The next three runs scored 136,630, 267,280 and 266,905. Their final
clips cover three different failure modes.

- In run 1 a platform moved 37 px during a long interval, making the
  next silver coin line up with its neighbor. The motion estimator now
  accepts 35–55 px steps from floor edges and lamps after a repeated
  image or long interval. Four genuine zero steps still stop play.
- In run 2, the landing platform appeared beyond the lamp. The transfer
  policy now checks whether the gap reaches the lamp. At frame 6611
  the projected shot fits the timing window and the next tick misses.
- In run 3, a chandelier at X = 406 would leave range before the next
  tick. At high speed the controller can advance a closing shot by one
  tick if the lamp will still be ahead at dispatch. This allows the shot
  165.6 ms after takeoff at frame 6745.

### Rush Mode training results

The five training runs scored 277,155, 163,045, 369,625, **487,210** and
424,600. Ade caught all 34 chandeliers targeted during Rush. The original CUDA replay
reproduced the live detections and decisions on all 40,029 archived
frames. At all five stationary stops the playfield pixels were unchanged
over the final four transitions.

The best run reached 3,434 m. All 92 shots fired in that run connected,
but repeated frames interrupted the descent measurements before the last
transfer. In run 2, healing hid Ade just after the first shot over the
last gap and the controller released Space before confirming the hook.

The updated offline replay preserves the presses and holds of all 310
confirmed catches, including 12 closing transfers. It proposes a grapple
at frame 6843 in run 1 and transfers at 8612, 10580 and 9618 in runs 3,
4 and 5. In run 2 it holds through three settled hook observations at
4210–4212. In run 5 it reads 1,404 gold at 6487 and skips the transfer
over clear floor at 6505. The footage follows the original inputs, so
these decisions cannot establish the outcome of a new shot or score.

The next training run scored **576,695** at 4,069 m with 7,775 coin
points. The controller confirmed all 114 dispatched shots, including 21
during Rush and nine closing transfers. It started from the title screen
and stopped at the first verified result above 500,000. Replay reproduced
all 12,012 frames of detections and decisions. At frame 11974, healing
hid Ade near the apex of a confirmed swing. The controller released
Space and lost the swing before the next chandelier came into view.
