# Phase 5 · Predictive automatic play

[Build on Windows](../README.md#build-on-windows) and run these commands
from the repository root. The controller targets the 960 × 740 analysis
layout at 60 FPS. Open the minigame first. Start a run manually, use
the [event menu](#start-from-the-event-menu) or request an
[automatic restart](#automatic-training-restart) from a training result.

## Review decisions offline

Use a [manual recording](CAPTURE.md#record-manual-play) with focus and
Space timing. These commands run with NIKKE closed and never send input.
Pick fresh output paths for each replay.

```powershell
.\target\release\rush.exe replay recordings\real-01.rush --decisions recordings\check-01.csv --verify-scene
.\target\release\rush.exe replay recordings\real-02.rush --decisions recordings\check-02.csv --verify-scene
cargo test --release --locked decision_replays -- --ignored
```

Add `--preview` or `--annotated recordings\review.mp4` for a visual
comparison. The left panel shows the recorded Space state above the
controller's movement state, action and reason. The arrow marks the
projected landing on the current frame. Mint means the timing interval
fits on visible floor and clears detected hazards. Gold means the
landing is uncertain. A number beyond the playfield has no arrow.

The CSV contains one row per frame. Join it to [other replay exports](REPLAY.md#read-the-csv-files)
by `frame`. Use the full sequence because `--frame` discards motion history.

- `Jump`, `Grapple` and `Transfer` each request a new press. `Hold` keeps
  it down. `Release` ends it. `down` is the proposed state after the action.
- `speed_px_s` is positive world speed. `anchor_x` is the next chandelier
  center. The [grapple model](PHYSICS.md#motion-model) uses a confirmed
  hook position. Blank `landing_x` and `clear` indicate no supported forecast.
- `rush` requires a positive Rush gauge. `shield` tracks the visible bubble.
  `magnet_visible` reports a pickup. Active magnet duration is unknown.
- `rush-lane` uses three supported running poses and a moving pattern
  of high gold coins. The glowing floor can hide Ade's feet. The controller
  checks her face, continuous floor and speed without filling in missing
  detections. A group of three coins on the top row times the jump before
  the first lamp appears. The tap can continue through the takeoff flash
  until the first callback at or after 100 ms. A grapple still requires a visible lamp and airborne
  pose. Another Rush jump requires evidence that Ade left the ground.
  Once the gauge reaches zero, a swing from Rush can coast to a
  continuous, hazard-free platform even if its landing fit is unavailable.
- `gold-arc` includes arcs made from gold, silver, fragments, shields,
  magnets and chocolate. Any pickup can occupy the crest or a shoulder.
  A mixed arc also needs both outer slopes. Neighbors at the height of the
  peak suggest a coin grid and rule out the arc.
- `obstacle` is a jump over a red table or rabbit detected directly
  above the floor. Both arc and obstacle jumps require clear landing
  space. Lasers and obstacles block the landing even on continuous floor.
- `edge-obstacle` is a separate candidate when only the far end of the
  landing interval extends beyond the viewport. It requires uninterrupted
  floor through the visible right edge, two visible ticks beyond expected
  contact, no gaps or lasers ahead and vertical clearance over every
  obstacle across the timing margin. It retains `clear=false` and the
  planner charges the uncertainty penalty.

## Predictive planning

At each decision the [planner](../src/control/planner.rs) keeps up to
eight candidate sequences per step. It looks up to two seconds ahead,
branching on taps, shots, releases and landings. Only the first action
can affect Space. A planned delay means wait or keep holding until
the next observation, which starts a new search.

- A tap starts with the fitted 20 ms delay. The search checks the
  ground up to liftoff and uses the [fitted trajectory](PHYSICS.md#motion-model)
  to compare immediate and later jumps. A standalone prop can justify
  a detour only when the full landing interval is clear.
- The [scene model](../src/control/planner/world.rs) checks pickups in
  travel order and counts each detection once per route. A gap on foot
  or a hit that exhausts HP eliminates the route. A shield absorbs one
  hit. An unknown landing carries a penalty. Delaying a jump until its
  predicted landing disappears beyond a clipped gap cannot prove safety.
- Weights use one silver coin as one unit. Gold earns two. A hit costs
  10 HP and an extra 18 units. Chocolate restores up to 10 HP, valued at
  three units per HP recovered. A remaining shield is worth 24, a magnet
  12 and a fragment eight, rising to 30 for the fourth. Missing a viable
  calibrated timing window costs 30. These are route preferences. The
  final score comes from the result card.
- A possible hook uses a provisional position based on lamp motion.
  The first-shot estimate uses 95 ms to settle and a 50 px offset left
  of the lamp. The transfer estimate uses 134 ms and 60 px, based on
  the 307,555 run. Actual control still requires three settled observations
  to confirm attachment. Earlier releases can make the next shot available
  after the 60 ms cooldown. The fit cannot establish how much an early
  release changes height, so the search keeps the same swing curve.
- `closing-transfer` anticipates a narrow shot over a laser or gap.
  The lamp and face must be moving and the projected shot must align
  at input time and miss one tick later. Repeated images keep their
  first timestamps in a separate three-pose history. The stationary
  safeguard still counts every observation. A lamp beyond X = 610
  after one game tick requires three observations of the approaching lamp,
  a gap extending from under Ade to at least the lamp, and a
  predicted hook within the calibrated range. Rush disables this extra
  reach. To use the extra reach with healing crosses, the controller
  requires the full gap and a calibrated hook even after a skipped tick.

Both decision and live frame CSVs include `plan_next`, `plan_delay_ms`,
`plan_nodes`, `plan_depth`, `plan_utility` and `plan_risk`. These report
the first proposed action and delay, candidates evaluated, actions in
the chosen sequence, relative utility and risk penalty. Empty fields
mean the controller had no plan to apply, for example during a fixed
jump tap, outside calibration or while following a hidden hook. Normal
input limits, focus checks and release deadlines still apply.

## Replay results

### Phase 5.5 replay and diagnostics

Use `--phase55` with `play` or with `replay --decisions` to enable the
[tracking and timing policy](phase-5.5-design.md). Without the flag the
Phase 5 controller still uses the same updated CUDA detector. The wider
hook search and red health gauge apply to both modes.

For automated play archives, pass the original `frames.csv` so replay
can validate the frame index and both clocks and use the recorded focus
flag. The policy never reads recorded key states or previous decisions.
Omit `--focus-log` for manual recordings. Use fresh output paths.

```powershell
.\target\release\rush.exe replay recordings\live-27\run-02\frames.rush --focus-log recordings\live-27\run-02\frames.csv --phase55 --decisions recordings\candidate.csv --diagnostics recordings\candidate-timing.csv
```

With `--diagnostics` alone alongside `--decisions`, the Phase 5 policy
continues to act and the estimator runs in shadow. Adding `--phase55`
compares the independent candidate and Phase 5 actions on the same
measurements. After their first differing press or release the recording
cannot establish how the alternative would have played out.

During live play `--phase55` adds `diagnostics.csv` to each saved
attempt. Join it to `frames.csv` by frame for actual key timestamps.
The raw object and frame exports keep their original schema.

- `capture_age_us` is signed and can be negative for timestamps from
  different Windows clocks. `detect_sync_us` includes GPU detection,
  synchronization and readback. `policy_us` and `gate_us` report
  controller and input gate time. Replay records only controller time.
- `progress` estimates ticks since the last observation. A blank means
  unknown or conflicting motion. The four cadence weights predict a
  repeat, one tick, two ticks or three or more ticks at the next
  observation. The controller learns separate frequencies after a
  repeat, a single step and a larger advance. Unknown steps break the
  sequence. Repeats cannot confirm a latch. `age_ms` refers to the
  last measured pose or marker.
- Ground, jump, swing and released-flight weights are estimates. Hook
  confirmation requires measured movement. `hp_lower` carries a short
  conservative estimate through unreadable frames.
- For a transfer, `now` and `wait` compare dispatch with the next usable
  observation. For a projectile they compare holding and releasing.
  The risk and window-loss columns summarize geometric scenarios. They
  do not predict an actual attachment rate. `supported=false` can also
  mark a timing decision whose speed interval only partly overlaps
  the calibrated fit. `scenarios=0` means no comparison ran.

### Phase 5.5 recovery checks

- A lamp advance of at least two ticks, corroborated by displacement
  and scene progress, can justify a transfer before the nominal cutoff
  over a gap. The immediate shot must be aligned, the next dispatch
  must be near the vertical limit, and waiting must lose at least 40%
  of the scenario weight. Two large lamp advances with an intervening
  repeat can also close the angular window before Ade reaches that
  height if the lamp moves faster than expected.
- A duplicate between three measured poses can make Ade appear to
  descend too slowly. When the lamp advances one tick at a time and
  the next observation has at least a 40% chance of repeating or
  skipping a tick, the planner checks descent against lamp travel.
  A repeated image cannot authorize another shot.
- During healing, two distinct hook positions moving with the lamp
  can sustain a first grapple through one duplicate within 135 ms of
  launch. The controller still needs a third distinct contact to latch.
- Rush lane jumps require at least 9% on the gauge to allow time for
  takeoff and a grapple. A hook that reaches the normal row just past
  acquisition range can confirm a Rush catch after two measured moves
  with the lamp. For half a second after Rush, a lingering lamp over
  uninterrupted, hazard-free floor cannot trigger another grapple.
- A shot with a visible pose can switch to `pending-transfer` when
  healing obscures Ade and the projectile is measured. A high hook can
  disappear for up to 50 ms within the first 100 ms of flight. After
  settling starts, two measured positions tracking the same lamp can
  bridge a duplicate. Confirmation still requires three distinct samples.
- A confirmed swing over a long gap can survive a brief break in the
  crosses if the returning marker agrees with both a recent overlapping
  pose and the upward motion. This does not extend the fitted release.
- A measured HP gain can corroborate the first marker near a swing
  apex. Over a long laser, the recovery can begin up to 160 ms before
  release with a recent HP gain, two rising poses, three rising markers
  and current scroll speed. The deadline stays fixed.
- At marginal speed the timing check compares elapsed time with the
  measured travel of the same lamp. A material discrepancy can change
  the last safe shot. The landing model keeps its original speed range.
- During a damage blink, `track-obstacle` keeps an already planned
  approach for at most 220 ms. A `blink-obstacle` jump requires fresh
  measurements of the same low table, continuous floor, a clear
  landing and a new planner decision. For a jump over a gap, two fresh
  rising face observations can support a grapple at a closing lamp
  within 200 ms of launch. The Space release interval still applies.
  A planned gap approach can retain its identity through a blink
  while both the platform edge and its lamp stay visible. After 220 ms,
  only a measured grounded pose at the lip can trigger this recovery.
  It expires after 400 ms.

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
[physics calibration](PHYSICS.md#results) excludes. Of the 198, 184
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

## Live results

### Phase 5.5 training results

Live-28 scored 483,215, 145,615 and **589,045** in training. The third
run reached 4,099 m and 8,021 coin points. Its extra transfer at 10461
attached at 10469. The NEW RECORD banner prevented automatic verification
and ended the batch. The screenshot and an offline digit check confirmed
the score. The second run exposed a release during healing over a laser
at frame 3626. The batch processed 99% of armed observations within
3.624 ms with recording enabled.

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
[damage clip](#damage-clips). Both replay passes matched the original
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

The revised controller [replays that transfer](DEVELOPMENT.md#local-recordings)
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

## Preview live

Open a run in NIKKE. This command previews decisions for 30 seconds.
It sends no input, even if you press F8.

```powershell
.\target\release\rush.exe play --seconds 30 --preview
```

## Enable live controls

Live automation carries [account risk](PLAN.md#2-planned-architecture).
Use matching Windows privileges for the game and controller. The program
never elevates itself. Keep the emergency stop available.

```powershell
.\target\release\rush.exe play --seconds 180 --preview --send-input
```

1. Focus NIKKE and let Ade run on a visible platform. Leave Space up.
2. Press **F8** once on an idle running frame. Check for **INPUT ENABLED**.
   Arming during a jump or while a key is held is ignored.
3. Press **F12** to stop. The time limit includes preview and arming time.

Space controls both jump and grapple. Use `--key J` with `--send-input`
for a remapped shared binding. A single letter A–Z or Space is supported.
The controller resolves the binding to a Windows scan code at startup
and uses it for both press and release. Manual recording still observes
Space. Use `--no-frames` and omit `--preview`, `--damage-clips`, `--healing-clips` and
`--ending-clip` to skip pixel readback.

## Start from the event menu

By default `--start` requests one attempt with the current stats and tools.
The first attempt recognizes the current screen automatically.
**The score may count toward rankings.** For training only, use
[`--restart` on the training result screen](#automatic-training-restart).

| Initial screen | Action |
| --- | --- |
| Event title | Click START, wait for the status panel and click its START button. |
| Status settings (状态设置) | Click START without changing stats or tools. |
| Training result (训练结果) | Verify the score and click Restart. |
| Pause (暂停) | Click the white X to resume the existing run. Leave Quick Finish and Restart untouched. |

Unknown screens and unverified result cards stop startup. Once the title
button is clicked, only the status panel can advance startup. After the
last click the controller waits for grounded, idle play before arming.
It never dismisses a pause that occurs during armed play.

```powershell
.\target\release\rush.exe play --send-input --start --seconds 240
```

Each button requires five consecutive matches, foreground ownership
and an unobstructed click target. At 2669 × 2059 the settings heading
sits one row lower in the analysis image. All its samples must agree
on the same offset. The stat controls, START lettering and button
colors must still match. The player leaves the stats unchanged.
The wait for grounded play lasts up to 12 seconds. A new run requires
high HP and zero fragments. Resume accepts the current HP and fragments.
F12 or loss of focus stops the session.
`--start` cannot be combined with `--restart`.

For up to five attempts, append `--runs 5 --stop-score 500000`.
Only the first attempt can click START. The batch can continue only
from a verified training result below the target. Each repeat checks
the same score and training Restart button again. A ranked result or
a return to the title screen ends the batch.

For either automatic start, the player allows Windows to finish the UAC
transition and requests focus once. If Windows declines, the player waits
up to 20 seconds for NIKKE to receive focus before the first click. F12
cancels this wait. Losing focus after startup stops the session.

## Automatic training restart

Leave the Chinese training results screen open with the orange
**重新开始** button visible. Run from a terminal with the same Windows
privileges as NIKKE. The following command plays one training run.

```powershell
.\target\release\rush.exe play --send-input --restart --seconds 240
```

The controller requests focus once. It requires the same decoded score,
training title and button layout for five frames. It moves the pointer to
the button and checks that NIKKE owns that point before sending one click.
It waits up to 12 seconds for a grounded player with high HP and no
fragments. No F8 or manual Space press is needed.

Add `--runs 5` for up to five training runs in one process. An elevated
launch requests Windows approval once for the batch. To stop early at
the upper Phase 5 target use `--runs 5 --stop-score 500000`. The default
stop score remains 200,000. The time limit applies to
each attempt. At the end of a run the controller releases input and waits
up to six seconds for a stable result. It ends the session at the chosen
score, on an unverified result, or if the card changes before the next
click. Press **F12** or switch away from NIKKE to stop all attempts.

When scrolling stops, the player releases Space and checks the result
without sending input. The training card must stay stable for two seconds.
The reader accepts either white space below the score or the gold and
black NEW RECORD lettering between the white margins. Score digits,
the training title and both buttons must still pass their own checks.
If the score is below the target and attempts remain, the next attempt
checks the same score and Restart button for five more frames before
clicking. A stationary screen without a verified training result ends
the batch. In live testing, the player verified a score of 277,375 and
started the next training run under the same launch.

## Per-frame annotations

`play --send-input` saves lossless frames and CSV files automatically under
`recordings/play-<time>-<process>/`. The terminal prints the path.
Choose a new directory with `--data DIR` or disable this export with
`--no-data`. Read-only play collects data only with `--data`,
`--damage-clips`, `--healing-clips` or `--ending-clip`.
The following command observes the NIKKE window without sending input.

```powershell
.\target\release\rush.exe play --seconds 30 --data recordings\observe-01
```

Each attempt has its own folder from `run-01` through `run-05`. Join
`frames.csv` to `objects.csv` by `frame` within a single attempt. Use a
left join to retain frames with zero detections. The CSV files contain
automatic detector estimates. They do not contain images or manual
keystrokes.

| File | Contents |
| --- | --- |
| `run-01/frames.rush` | One lossless 960 × 740 RGBA image for each row of `frames.csv`, including startup and the final observation. |
| `run-01/frames.csv` | One row per controller observation, including startup, missing detections and the last decision. |
| `run-01/objects.csv` | One row for each detected object, with type, track ID, box, confidence and velocity. |
| `runs.csv` | Stop reason and final key state after cleanup. A verified training score appears only after a stable result. |

The object schema matches [replay detections](REPLAY.md#object-data).
Positions use the 960 × 740 image, including margins. `player` marks
Ade's face and `feet` marks her feet. Coins are individual `gold` and
`silver` boxes. Other detections include `floor`, `gap`, `laser`,
`anchor`, `hook`, `fragment`, `shield`, `bubble`, `magnet`, `chocolate`,
`obstacle` and `healing`. The last marks the group of moving crosses
around Ade. The face and feet fields remain empty when obscured.
Track IDs restart each attempt. A missing detection ends a track.

- `frame` starts at zero after GPU warm-up. The live player samples
  at up to 60 Hz. Use successive `capture_us` values to find gaps.
  `observed_us` marks callback entry and `processed_us` follows the
  input check. These are monotonic microseconds. Windows presentation
  timestamps can lead the callback clock slightly.
- `face_x`, `face_y`, `feet_x`, `feet_y`, `hook_x` and `hook_y` give the
  centers used by the controller. Empty coordinates or gauges mean
  unavailable. `visible_gold` and `visible_silver` count boxes in that
  frame. `gold` and `silver` are collected totals from the HUD. `overflow`
  counts candidates beyond the 128-object buffer.
- `action`, `reason` and `proposed_down` describe the policy. `armed`
  and `key_down` describe the input gate. `last_key_us` changes only
  after Windows accepts a press or release. A watchdog release can occur
  after the last frame, so check `runs.csv` for the final state.
- `starting` includes any old score card while preparing a run. `menu`
  is 1 on the title, 2 on status settings, 3 on pause and 0 otherwise. `click`
  identifies a successfully dispatched button. Use `verified_score` in
  `runs.csv` for the outcome. The separate result check happens after
  play ends.

The capture callback queues up to 240 observations for CSVs alone or 60
with image data. The annotation worker forwards each image to a dedicated
CPU encoder with a six-frame queue. Optional clips share those pixels.
If the disk fails or the capture queue fills, the player stops and reports
an incomplete export.

### Full-frame detector regression

The zero-based `frame` index selects an image. New archives use
[lossless delta compression](DEVELOPMENT.md#frame-timing-and-storage)
with one keyframe every 60 frames. Use `--no-frames` to keep just the CSVs
and any requested clips. At 60 FPS a minute of 960 × 740 RGBA takes
about 10.2 GB before compression. Keep the archive local because the
NIKKE window may include account information.

```powershell
$run = 'recordings\observe-01\run-01'
.\target\release\rush.exe replay "$run\frames.rush" --frame 60 --png "$run\frame60.png"
.\target\release\rush.exe replay "$run\frames.rush" --verify --verify-scene --csv "$run\replay.csv" --detections "$run\replay-objects.csv"
```

Compare the replay HUD and object boxes to the live CSVs by frame and
capture timestamp. The archive stores no manual Space samples. Use
`focused`, `armed`, `key_down` and `last_key_us` from the original
frame rows for live control analysis. The result verification after
the controller stops is separate from this archive.

To inspect the last observed grapple or transfer in PowerShell, select
the frame first and then read the objects seen at that instant.

```powershell
$run = 'recordings\observe-01\run-01'
$shot = Import-Csv "$run\frames.csv" |
    Where-Object { $_.action -in 'Grapple', 'Transfer' } |
    Select-Object -Last 1
if ($shot) {
    $shot | Select-Object frame, action, reason, face_y, anchor_x, key_down
    Import-Csv "$run\objects.csv" | Where-Object frame -eq $shot.frame
}
```

## Damage clips

Use `--damage-clips` for sudden HP drops and `--healing-clips` for
HP gains such as chocolate pickups. Either option saves short, lossless
recordings of the normalized NIKKE window, enables annotations
and conflicts with `--no-data`. The clips remain local and may contain
account information. For a single automatic training attempt, use

```powershell
.\target\release\rush.exe play --send-input --restart --damage-clips --healing-clips --ending-clip --seconds 240
```

After two valid HP readings within one percentage point, a change of at least
five points in a selected direction saves up to 600 ms before the change
and 1.5 seconds after it. Another selected change during a clip extends
the same file. The worker records the first 12 events per attempt across
both directions. At 60 FPS one complete isolated event
can use about 360 MB before compression. Focus loss, a break in gameplay,
or a capture gap over 100 ms closes the current clip and clears history.

`clips.csv` lists one row per event. Compare `hp_before` and `hp_after`
to distinguish healing from damage in a shared file. `start_frame`, `end_frame` and
`hit_frame` index `frames.csv` and include both endpoints. Use
`hit_in_clip` as the zero-based index for `replay --frame`. If there
were no qualifying changes, the index contains only the header.

```powershell
$run = 'recordings\observe-01\run-01'
$hit = Import-Csv "$run\clips.csv" | Select-Object -First 1
if ($hit) {
    .\target\release\rush.exe replay "$run\$($hit.file)" --frame $hit.hit_in_clip --annotated "$run\hit.png"
}
```

The clips preserve the original frame timestamps. Use the run's CSVs
for controller decisions and dispatched keys. The clip has no manual
Space observations.

Add `--ending-clip` to keep up to two seconds of final gameplay even
if HP never drops. It saves `ending-<first-frame>.rush` separately
from the HP event index. The number identifies the first frame in
`frames.csv`. Capture uses the same focused gameplay frames and
retains at most 122 frames. A discontinuity starts a new sequence.
The worker writes the file after input stops. This option also enables
annotations and conflicts with `--no-data`.

## Reading the live log

The terminal prints decisions even in preview mode. During armed play,
`Takeoff` lines show the face and feet positions for the first 200 ms
after each jump command. Decreasing Y means the character is rising.
If play stops with `no-takeoff`, Windows accepted the press but the
controller saw no airborne pose within that interval.

`Rope` lines show the face, anchor, flying hook, scroll speed and gauges
until the attachment is confirmed or the key is released. During a swing
the controller can also use the visible hook and the crosses that move
with Ade during chocolate healing.

During healing, CUDA can identify a running or jumping Ade from a
compact patch of tinted skin above a continuous costume outline. This
also works during the first flash before the crosses fully appear.
The crosses alone do not establish a face, a foot or a landing.
The detector also searches up to 15 pixels either side of the usual
cross positions, keeping all three offsets together during rotation.

### Short gaps in detection

The controller estimates the next shoe and healing-cross heights from
two recent measurements and their timestamps. A repeated image adds
no velocity sample. An estimate expires after 70 ms. A jump or hook
transition resets shoe velocity. A single implausible displacement
cannot establish a landing. If an existing jump loses the feet during
healing, a visible rising face and nearby cross can finish the normal
100 ms tap.

If a known obstacle or laser ahead disappears, the planner can carry it
forward for two missing observations within 50 ms. Two prior matches,
measured scroll and current floor support are required. Conflicting
terrain or another detected hazard cancels the estimate. Predicted
boxes stay out of the raw object CSV, scroll estimator and hook checks.
For three touching rabbits, CUDA looks for three separate raised red
outlines on a common base and emits one obstacle per rabbit.

### Chandelier recovery

- `blink-takeoff` ends an existing jump tap when a damage blink hides
  Ade's shoes after takeoff. CUDA uses both green eyes and the costume
  outline during ascent, then estimates the tilted face from both ear
  trims without inventing a foot position. `blink-grapple` requires a
  measured rise over a gap or laser, an approaching lamp and the usual
  60 ms key-up interval. A blink after a laser jump releases Space but
  the controller retains the launch time while the beam and closing
  lamp remain visible. This recovery ends 200 ms into the jump.
- `pending-grapple` bridges the start of a first shot during a measured
  blink or chocolate effect. It requires a moving lamp. After 60 ms
  the hook must be on the lamp row within 75 px of the lamp center.
  This allowance ends at 135 ms and cannot confirm a catch by itself.
- `settling-hook` keeps a grapple or transfer down while the hook reaches
  the chandelier. The hook must be within two pixels of Y = 288 and
  within 75 horizontal pixels of the lamp center. The controller allows
  at most two incomplete poses within 80 ms of a complete one. On
  successive hidden frames the hook and lamp must move together. For a
  first grapple, the preceding visible frame must already show a hook on
  the lamp row. Both objects must move left at least five pixels, with
  their displacements agreeing within five pixels.
- `tracking-hook` means three fresh frames confirm a hook moving left
  on the lamp row. Hook tracking alone lasts at most 350 ms from latch
  confirmation and ends by the planned release time.
- `healing-swing` follows rising crosses when a confirmed hook exits
  the left edge. If the flash starts later, the controller remembers
  the tracked exit. During ascent, the crosses must rise with two visible
  poses above a gap extending to the right edge. Near the apex, two high
  poses over a gap and a cross near the last foot position can bridge
  the first two observations.
  This can delay the fitted release by up to two game ticks, subject to
  the 820 ms hold limit. A clipped hook at the left edge can also
  maintain a confirmed swing if the lamp keeps moving and the recent
  shoe and healing positions agree. This path keeps the original deadline.
- With `--phase55`, a beam extending to the right edge can also support
  an existing hold in its final 80 ms before the next lamp appears.
  Three rising cross positions must agree with two rising poses and a
  confirmed hook exit. Two recent speed readings can cover one missing
  measurement. The original release deadline still applies. A new shot
  requires a visible lamp and a current speed estimate.
- After release, `coast` can preserve a calibrated swing through a
  short pose loss over a gap or a beam extending to the next lamp.
  The controller checks the tracked hook exit, HP, scroll and proximity
  to the recent pose. A recent shield blocks this extra laser recovery.
- `healing-transfer` requires a visible gap or a beam reaching the next
  lamp, three descending measurements and an approaching chandelier.
  For a distant lamp, the controller
  projects the last three distinct cross positions at their original
  timestamps. Only a shot aligned at dispatch and too late one tick later
  can use this extended range. Face and cross heights stay separate.
- `pending-transfer` follows a shot fired from the healing crosses.
  It allows 60 ms for the projectile to appear, 100 ms for it to rise
  toward the lamp and 135 ms to settle. These deadlines all start at
  dispatch. Three settled hook observations still confirm the attachment.

If the hook and player disappear without a valid recovery signal, the
key is released. The normal hook deadline still applies. After the pose returns, the
controller uses observed face heights to judge the next descent.
During damage flashes, fresh terrain and pickups can still supply scroll
measurements. Ground jumps require three consecutive supported poses
after the player reappears.

Missing terrain releases the key. Focus loss, an unknown screen, a result
card, a stale capture, a failed takeoff or an emergency stop ends armed play. A watchdog
checks for missing frames even when the capture callback stops. The
freshness limit is 100 ms. A forced process kill can prevent cleanup.
