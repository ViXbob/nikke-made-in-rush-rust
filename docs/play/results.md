# Automatic play results

## Training record

**671,975 points** in live-30, run 3, at 4,637 metres. The controller
confirmed all 131 dispatched shots. The run ended from HP depletion
on continuous floor, 28,025 points short of the 700,000 goal.

Use the highest verified score as the gameplay benchmark. The latest
batch and the latest commit can have lower scores. The [session log](../../recordings/live-30/runs.csv)
and [result card](../../recordings/live-30/analysis/run-04/result-before-start.png)
are local. The card is saved at the start of the following attempt.

## Phase 5.5 training results

| Session | Best run | Verified score | What to inspect |
| --- | ---: | ---: | --- |
| Live-28 | 3 | 589,045 | NEW RECORD banner and result verification |
| Live-29 | 1 | 567,365 | Healing, timing and obstacle regressions |
| [Live-30](../../recordings/live-30/analysis/report.md) | 3 | **671,975** | [Record run](#training-record) |
| [Live-31](../../recordings/live-31/analysis/report.md) | 3 | 595,445 | Three HP-depletion endings in five runs |
| [Live-32](../../recordings/live-32/analysis/report.md) | 5 | 528,160 | Two missed gap transfers and one early release during healing |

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
describe the two remaining control problems.

## Replay results

These historical checks compare actions on recorded trajectories.
Use the [play guide](../PLAY.md) for current commands and the
[fixture catalog](../FIXTURES.md) for the recordings each test needs.

### Manual replay results

The controller sees only current and earlier CUDA detections, timestamps
and whether NIKKE had focus. Space state and key transitions are excluded
from the policy. Once the trace is complete, the scorer pairs each
proposal with the closest unused manual press of the same kind within
100 ms. Releases are compared only for pairs with both release times.

| Manual clip | Frames | Jumps | First grapples | Transfers | Presses matched | Releases matched |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `real-01.rush` | 5,912 | 40 | 29 | 13 | 76 / 82 | 59 / 76 |
| `real-02.rush` | 8,439 | 49 | 40 | 25 | 108 / 114 | 88 / 108 |

Phase 5 changed one transfer in the two replays. On run 1 the shot
moved from frame 3394 to 3395, reducing its difference from the manual
press from 8.5 to 4.3 ms. The later first-grapple recovery preserved
all 190 presses. It moved one release per run closer to the manual
release, from 744 to 58 ms early and from 808 to 109 ms early.
The healing detector preserved those actions and added a gold-arc jump
at frame 1468 on run 1 and a transfer at frame 7512 on run 2. Both
occurred 22 ms before the manual press. The transfer on run 2 held
through hook confirmation and released 43 ms after the manual release.
The Rush policy adds jumps at frames 2199 and 2345 in run 1 and 3774
and 6619 in run 2. The scorer does not classify the corresponding manual
presses as matched jumps during the flash. All four proposed jumps are followed by a
grapple and at least one transfer on the recorded trajectory.
The planner returned a route on 2,253 and 3,168 observations, including
98 and 106 sequences of at least three actions. Controller p99 stayed
below 0.05 ms on both runs, excluding CUDA, logging and input dispatch.

The action columns count proposals. The replay scorer classified 198
of 234 manual presses, including the jump during healing that
[physics calibration](../PHYSICS.md#results) excludes. Of the 198, 184
matched a proposal. All 196 proposed presses had releases. Six holds
ended when the player disappeared.
Release timing is less consistent than press timing.

For 25 jumps the controller saw a clear landing at takeoff. At the first
frame at or after predicted contact, all 25 showed floor under X = 287
with no detected laser or obstacle there. Three of these jumps came from
obstacles without a coin arc, at frames 91 and 181 of run 1 and frame
91 of run 2. The other jumps included longer routes
where a grapple may be needed. The controller waits for a moving hook
on three consecutive observations, holds through the swing and considers
a second chandelier on descent.

During transfers the hook moves about 38 pixels right and 27 pixels up
per game tick. The controller estimates how many extra ticks the hook
needs to reach a distant chandelier as it scrolls left. It waits until
Ade has descended far enough to offset that extra rise. Close targets
can be caught earlier, including in Rush Mode.

The median absolute difference from confirmed manual transfer presses
fell from 29.9 to 14.3 ms on run 1 and from 27.9 to 5.3 ms on run 2.
The counts within 100 ms were 11 of 12 and 23 of 23 respectively.

For a long gap with an offscreen chandelier and a gold arc over the gap,
the controller waits until about 100 ms before the lip to shorten the
first shot. In run 2, frame 5758, the human jumped earlier. This costs
one jump match because the recorded character is already airborne when
the controller would jump. A unit test checks the later takeoff with a
grounded pose and the two recorded gap positions.
The same delay applies when a clipped gap has a wide arc with three
pickups along the top. It requires visible slopes on both sides and
rejects stacked coin rows.

Both runs informed calibration and tuning. The recorded character
continues to follow the human player's actions. These checks cannot
measure the outcome of alternate inputs, attachment success or an
automatic score.

## Earlier live results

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

The revised controller [replays that transfer](../DEVELOPMENT.md#local-recordings)
with the preceding run history. On the same frames it holds through
6476 and 6477, confirms the latch on 6478 and releases on 6498 when
the hook disappears. The footage after frame 6476 still follows the
original early release.

The 51,540 training run ended before any transfer. Control stopped at
343 m after a chocolate pickup. A narrow laser detection near Ade
overrode moving coins in the scroll estimate for four consecutive
frames. The stationary guard stopped the session with Space already up.
The result card showed 408 m. The run provides no live evidence about
holding through a transfer. Both manual recordings show a similar
false laser during the green healing effect.

The CUDA detector now requires a saturated green core in each candidate
laser. This removed 34 false boxes across the two manual runs and four in
the 41-frame transfer clip. The remaining 2,253 manual laser boxes and all
proposed key actions matched the previous replays. With the original six
false boxes still present in the 51,540 run's annotations, the updated
motion estimator measured 10 px per frame and avoided the stationary stop.

The 191,940 run reached 1,452 m. A chocolate pickup restored HP from 56%
to 66% at frame 5170. The effect appeared above the laser scan area.
Both detector versions saw zero lasers in the new 105-frame clip.
The controller held Space for 11 frames while the hook remained visible
and Ade was obscured. At frame 5184 the hook reached the left edge and
the controller released Space, clearing the swing history. The next
chandelier reached transfer range while Ade's pose was missing. No
transfer was attempted there. HP reached zero before the stationary stop.
This run fell short of the previous best of 247,995.

With the updated controller, replay of the same 105-frame clip keeps
the swing through frame 5200. The policy releases at 5201 and proposes
a transfer at 5219 as the next chandelier reaches X = 602. The recording
still shows the earlier release, so it cannot confirm the new shot.
On the first manual run the revised release moved from 201 ms early to
65 ms late. All other releases and all presses in both runs matched
the preceding version.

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
