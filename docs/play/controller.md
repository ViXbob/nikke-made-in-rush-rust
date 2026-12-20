# Controller decisions

[Automatic play](../PLAY.md) and offline decision replay share the same
[controller](../../src/control/mod.rs). It estimates motion from the
current and previous observations. The session gate decides whether to
send input. See [decision fields](data.md#decision-fields) for the
logged action, estimated landing and proposed key state.

## Takeoff decisions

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

At each decision the [planner](../../src/control/planner.rs) keeps up to
eight candidate sequences per step. It looks up to two seconds ahead,
branching on taps, shots, releases and landings. Only the first action
can affect Space. A planned delay means wait or keep holding until
the next observation, which starts a new search.

- A tap starts with the fitted 20 ms delay. The search checks the
  ground up to liftoff and uses the [fitted trajectory](../PHYSICS.md#motion-model)
  to compare immediate and later jumps. A standalone prop can justify
  a detour only when the full landing interval is clear.
- The [scene model](../../src/control/planner/world.rs) checks pickups in
  travel order and counts each detection once per route. A gap on foot
  or a hit that exhausts HP eliminates the route. A shield absorbs one
  hit. An unknown landing carries a penalty. Delaying a jump until its
  predicted landing disappears beyond a clipped gap cannot prove safety.
- The default policy uses one silver coin as one unit. Gold earns two. A hit costs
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

## Phase 5.6 shot decisions

The [built-in profile](../../src/model/default.json) estimates game
progress from measured scroll. For a rising hook, the
[tracker](../../src/control/belief.rs) compares distinct positions with
the moving chandelier. A repeated image consumes time without adding
another motion sample. After release, a recent healing pickup can
briefly preserve the observed flight. Hidden poses alone can only
support coasting. See the [live-34 examples](../phase-5.6/README.md#live-34-and-live-35-review-cases).

For a supported descent over a fatal gap or an exposed laser, the
[intercept calculation](../../src/control/planner/window/gap.rs) scores
launching now and waiting for new evidence. Each delay includes the
measured distribution of projectile response times. Core coverage counts
well-supported interceptions with a modeled continuation. Possible
coverage also includes uncertain contacts. Misses retain their weight.

The [ranking](../../src/control/planner/rank.rs) can prefer a transfer,
defer an ordinary shot or select a last resort when waiting leaves no
plausible escape. Overlapping estimates retain the ordinary recommendation.
An accepted first action constrains the beam for this observation only.
Schema 3 also [compares the first action](../../src/control/planner/first.rs)
for ground jumps, initial shots, marker-guided transfers and optional
releases. Each option carries separate estimates of fatal exposure,
damage, unresolved outcomes and reward. Mandatory releases and key
limits take precedence over planning.

The calibrated score breaks ties after route utility and immediate
launch priority. It values a gold coin at ten silver coins, counts each
pickup once and accounts for HP drain and hazard proximity. The
[learning logs](data.md#phase-56-learning-logs) distinguish a firm
ranking from a decision made with incomplete evidence.

### Hook recognition across the playfield

The [CUDA detector](../../kernels/scene.cuh) searches the entire
playfield, from Y 194 through 601 in reference pixels. It tests for
the hook's blue-purple interior after all pickup colors. An accepted
connected component produces one ordinary `HOOK` mark centered on the
measured bounds. Multiple candidates remain separate for tracking.
A detected projectile alone cannot establish an attachment.

The interior color ranges are red 53–65, green 58–68 and blue 97–112.
These are measured sprite colors on the 8-bit RGBA image. A review of
147 hook-colored components in saved gameplay images included 133 clear
of the crop edges. Their widths were 27–28 px and heights 15–27 px.
The shortest examples were partly obscured by Rush effects. The
following acceptance ranges allow for antialiasing and visibility
changes. The sample includes repeats and does not measure general recall.

| Geometry | Check and purpose |
| --- | --- |
| All candidates | Require a 16–34 × 14–33 px interior, 95–565 matching pixels and 40–90% fill. Sparse rings and solid patches fail the fill check. |
| In flight | Require at least 21 × 18 px, 290 matching pixels and dark pixels at four or more of eight points around the outline. Eighteen uncropped examples away from the lamps had 471–485 matching pixels and six to eight dark rim samples. |
| In flight during Rush | A horizontal streak can hide the upper half of a projectile. Accept a partial body only with measured Rush, at least 27 px of width and 236 matching pixels, half the smallest full body rounded up. Keep the same four-hit rim requirement. Live-26 run 5 frame 5729 had a 28 × 14 px body with 289 matching pixels and four rim hits. |
| Interior intersects Y 288–289 | Retain partial components at the observed chandelier row, including clips at the left edge and overlays during Rush. The tracker still checks relative motion before confirming a latch. |

In live-38 run 6 a clipped color search had retained only 143 pixels
of the outbound hook in a 20 × 11 px patch. The full component at
frames 2978 and 2979 contains 482 pixels in a 28 × 26 px box centered
at (363, 350). Both images yield the same mark. The second image adds
no independent movement. [GPU regression cases](../../tests/integration/hook.rs)
also cover the visible launches at Y 389 and 403 in run 2, multiple
candidates, disconnected shapes, pickup colors and non-game screens.

## Tracking through occlusion

After Rush, the [gauge filter](../../src/control/gauge.rs) waits for
two observations with a change in pose or distance and a stable or
one-point lower reading. Identical images cannot verify the gauge.
The same rule excludes animated gauge fills from clip triggers and
calibration. Key-up at Rush entry and while the gauge reads empty still
uses the normal safety path. Offline analysis needs a verified result
and sustained terminal pose loss before classifying a shot as interrupted.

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
- `tracking-hook` continues an owned swing while a hook moves with the
  lamp, including when it clips at the left edge. While the lamp track
  is forming or hidden during Rush, three observations within 80 ms
  can show continued leftward motion on the lamp row. A repeated hook
  can consume one tick of grace. The controller rejects contradictory
  motion. Tracking never extends the planned release.
- `healing-swing` follows rising crosses when a confirmed hook exits
  the left edge. If the flash starts later, the controller remembers
  the tracked exit. During ascent, the crosses must rise with two visible
  poses above a gap extending to the right edge. Near the apex, two high
  poses over a gap and a cross near the last foot position can bridge
  the first two observations.
  Phase 5 allows up to two extra ticks at the apex within the 820 ms
  hold limit. Phase 5.5 releases at the original deadline.
  A clipped hook at the left edge can also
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

### Phase 5.6 handoff from hook to healing markers

For an owned, confirmed swing the [schema 3 transition](../../src/control/flight/continuity.rs)
follows healing markers while the hook is visible. A measured overlap
between the pose and marker starts the history. Two distinct marker
observations with a measured or clipped hook must agree with the fitted
height and movement. A repeat only ages the last observation.

On an expected hook exit, fresh rising markers can sustain the hold
even after the pose overlap expires. The controller freezes the last
measured height error at the hook and checks the subsequent marker
against that reference. Repeated small errors cannot move the reference
toward an unrelated object. A new full pose after exit supersedes it.
`marker-height`, `marker-motion`, `marker-missing` and `marker-expired`
identify failed checks. A separated hook retires the swing. During
Rush the screen wipe can contradict the lamp bounds while the player
remains visible, so the full pose retains priority there.

After key-up a plausible trajectory can survive a short blink or marker
timeout. A surviving face or shoe must agree with recent measured body
geometry. This check can only propose `Wait`. A new transfer requires a
measured descent, a visible target and the normal input checks.

In the [live-35 run 2 trace](results.md#live-35-healing-release), the
hook clipped at 10984 and repeated at 10985. Replay holds at 10986
through 11001, then releases at 11002 on the first observation after
the original deadline. The jump taps at 11098 and 11147 still end
independently. The later replay proposals cannot establish whether
the different hold would have prevented damage.

Schema 4 also covers a confirmed swing without a fitted curve. Two
distinct rising face, shoe and marker observations can establish
continuity while the hook is being tracked or after a verified exit.
When both pose landmarks disappear the crosses must still agree with
that ascent. A repeated marker cannot supply a new motion sample.
The [live-36 example](../phase-5.6/design-and-status.md#live-36-follow-up)
keeps the original hold limit and leaves the landing estimate empty.

### Sources of recovery limits

The [offline fit](../../src/calibration/fit.rs) supplies timing and
marker statistics. Pixel distances refer to the 960 × 740 image.
The fallbacks below are conservative rules for incomplete observations.
They are not measured probabilities of attachment.

| Check | Evidence and purpose |
| --- | --- |
| Marker height and motion | The profile uses the 97.5th percentile of absolute shoe-to-marker offset error and the 99th percentile of distinct vertical marker travel, in pixels. Initial acquisition allows the sum. After handoff the height must stay within one offset spread of the frozen residual and the motion error within one step. The partial-blink wait uses the same spread until there are enough labeled blink poses. |
| Freshness | The fitted 95th percentile of observation intervals plus the 99th percentile of repeat intervals allows one duplicate before the next distinct sample. A repeat alone can consume only the latter budget. A fully hidden body after release without a marker gets one observation interval. Times are fitted in microseconds by speed and Rush context. |
| Legacy marker and pose checks | The [attachment tracker](../../src/control/belief/attachment.rs) uses three distinct markers within 80 ms to check direction and compares them with the original curve. A 5 px net rise rejects nearly stationary centers. The coarse 80 px height and 45 px movement tolerances allow rotation. The [short pose history](../../src/control/history.rs) expires after 70 ms. Neither a repeated image nor an extrapolation supplies a new sample. |
| Clipping and fallback geometry | The left crop starts at X 209. The older [exit checks](../../src/control/flight/healing.rs) allow a hook center up to X 240 as clipping approaches. A chandelier center may advance 1–55 px between images, while the clipped hook can move only 1–35 px. The 30 px shoe-overlap and 40–55 px continuity tolerances allow sprite rotation. X 746 means within 5 px of the right crop. |
| Release and recovery | The [scheduled hold](../phase-5.5/healing.md#freeze-the-original-release-schedule) uses a 462 ms median release-to-contact offset, a 450 ms earliest voluntary release and an 820 ms absolute limit. Rush uses 455 ms. The unsupported and high-speed fallback holds use 640 ms. Marker tracking never extends a deadline. Safety releases can occur sooner. |

[Synthetic controls](../../tests/unit/control/handoff.rs) cover absent
overlap, stale markers, mismatched movement, detachment, reappearance
and key balance. [Full replay tests](../../tests/integration/phase56.rs)
also preserve the live-33 mixed poses and live-34 released flight.

## Phase 5.6 owned shots

The [schema 7 observer](../../src/control/flight/shot.rs) starts on an
actual policy press. It records lamp identity, launch pose and the
last distinct supported hook while Ade is still visible. First appearance,
ascent, settlement and confirmation use separate timing distributions.
Ascent must close the distance to the same measured lamp. A row crossing
does not establish a catch. A target that disappears under the hook can
be reassociated only with measured contact and compatible movement.
A repeat spends time without refreshing the evidence. A timeout is
checked before a new visible or hidden latch.

When the hook has left view during a confirmed swing, one new healing
marker can be checked against the previous ascent and fitted curve.
A successful continuity check leaves the existing deadline intact.
A clear landing interval can independently favor releasing. See the
[live-39 comparison](../phase-5.6/design-and-status.md#live-39-follow-up)
and [stress tests](../phase-5.6/workflow.md#schema-7-calibration-and-sensitivity).

### Following a released swing

The [flight observer](../../src/control/flight/visibility.rs) records
the last distinct full pose before release. A pickup and recent body
measurement can establish a marker track on an owned swing once the
hook has exited. At every distinct observation the lowest visible
cross is compared with the fitted shoe-height interval and the
directional marker motion limits. Repeats age existing evidence.
Missing or conflicting markers cannot supply transfer coordinates.

The first measured lamp can seed the descent history while its speed
is still unknown. A proposal requires measured progress, an unambiguous
lamp, the existing cooldown and the ordinary trajectory and terrain
checks. With no usable marker, the controller can retain a flight
without pressing while the body is recent or motion still supports
coasting before the earliest forecast landing. A failed grapple stays
spent until a measured landing. The longest blind part of a jump limits
the confidence in extended grapple reach and leaves the launch clock
unchanged. Focus, F12, time, terrain, screen and key limits take priority.

### A gap before the lamp appears

During damage blinking, [RunUp](../../src/control/blink.rs) can track
the edge for up to 220 ms from a grounded, moving approach even when
no chandelier has appeared. The positive-quality floor and gap must
agree. No conflicting hazard, partial body, active hook or new Rush
state may intervene. The planner can propose a tap only after two
distinct positions on the same lamp agree with the measured edge
motion and leave time for the input to take effect. A projected floor
or missing target cannot justify a tap. The newly proposed jump still
needs measured takeoff evidence before a grapple.

## Phase 5.5 recovery checks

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

The [live-32 recovery rules](../phase-5.5/README.md#implemented-behavior)
also cover hidden confirmed swings and last-resort gap transfers.
For calibration and edge cases, see
[projectile interception](../phase-5.5/transfers.md) and
[confirmed swings during healing](../phase-5.5/healing.md).
