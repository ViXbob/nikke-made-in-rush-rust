# Phase 5.5 · When to fire at a moving chandelier

**Design proposal for released swings.** Let the planner compare a shot
now with the best feasible shot after another useful observation. When
the landing is demonstrably fatal and no better opportunity remains,
spend the one remaining attempt on a physically plausible intercept.
A missed shot and a decision never to fire are different outcomes.

The [shared controller contract](README.md#shared-contract)
defines ownership. [Healing recovery](healing.md) supplies
credible flight history after an occlusion. This proposal starts with
that history intact. The first implementation covers transfers over
gaps outside Rush. First grapples, ground jumps, Rush and laser-only
routes keep their existing decisions while the model runs in shadow.

## 1. Reproduce the two missed opportunities

Positions below are in the 960 × 740 reference image. X increases to
the right, Y down. The lamp moves left at positive scroll speed.
The [live-32 window log](../../recordings/live-32/analysis/transfer-windows.csv)
records the old controller's weighted geometric losses.

| Run and frame | Lamp X | Face Y | Speed, px/s | Loss now | Loss if waiting | Observed action |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| [1 · 8959](../../recordings/live-32/analysis/run-01/frame-8959.png) | 677 | 383 | 824 | 0% | 8.68% | Wait |
| [1 · 8960](../../recordings/live-32/analysis/run-01/frame-8960.png) | 648 | 410 | 823 | 100% | 100% | Wait |
| [2 · 6564](../../recordings/live-32/analysis/run-02/frame-6564.png) | 674 | 385 | 780 | 0% | 43.86% | Wait |
| [2 · 6566](../../recordings/live-32/analysis/run-02/frame-6566.png) | 645 | 413 | 777 | 100% | 100% | Wait |
| [3 · 8776](../../recordings/live-32/analysis/run-03/frame-8776.png) | 676 | 399 | 856 | 0% | 100% | Transfer, confirmed at 8785 |

In run 1 the lamp advanced 29 px in 17.742 ms and 8961 repeated the
image at 8960. In run 2 frame 6565 repeated 6564, then the lamp advanced
29 px by 6566, 35.429 ms after 6564. The travel is consistent with about
two game ticks. The logs cannot tell how many simulation or presentation
updates occurred between callbacks.

Both first decisions passed the eight-percentage-point risk comparison
in [window.rs](../../src/control/planner/window.rs). Three other conditions
kept the immediate shot out of [the search](../../src/control/planner.rs).

- [The ordinary route](../../src/control/route.rs) requires X between 400
  and 610. Both lamps were farther away.
- One tick plus the nominal input delay projected face Y to 419 and
  421. Both remained inside the old 425 ceiling. The previous three
  poses contained neither the required repeat nor a qualifying skip.
  The early-shot rule therefore kept `at_limit` false.
- [Flight::update](../../src/control/flight.rs) passed no immediate transfer
  to the beam. On the next distinct images the nominal effect positions
  were approximately (631, 432) and (629, 431). Both still passed the
  angular check alone. The height cutoff rejected both.

The 425 limit dates to `254add8`. In the [manual landing data](../../recordings/phase3-landings.csv),
35 confirmed grapples had `chain=true`. The preceding observation in
[run 1](../../recordings/real-01-objects.csv) and
[run 2](../../recordings/real-02-objects.csv) had a face on 34 of them,
at Y 292–410. That selected sample cannot establish a collision limit.
Raising 425 alone can also delay the rule that anticipates losing it.

## 2. Keep legality, geometry and landing risk separate

| Question | Required evidence | Result |
| --- | --- | --- |
| Can the controller press? | Fresh active scene, known terrain, measured airborne history after a confirmed swing, Space up for at least 60 ms, no pending shot or visible old hook, unused attempt | Legal or a specific veto |
| Is this a real target? | Fresh measured forward lamp with stable identity, current launch pose, compatible scroll and motion history | Target ID and uncertainty, or abstain |
| Could the hook touch it? | Simulated path relative to the moving lamp over a bounded flight | Core intersection, marginal intersection, miss or insufficient support |
| What if Ade coasts? | Current floor and gap spans plus an interval for the next possible contact | Safe, hazardous, fatal or unknown |
| Did the shot actually catch? | Later, distinct measured settling motion associated with the lamp | Confirmed, failed or censored |

Keep the current session checks, pose and cooldown requirements. Require
a new distinct observation for a new proposal. A duplicate may advance
the clock but cannot create a second attempt. Lock out the old lamp.
If two plausible associations imply different targets, withhold the
new rescue action until identity resolves. The game accepts one Space
press and offers no aiming control. Do not optimize as if the player
could select which of two intersecting lamps to catch.

For the initial release, require a current face and feet plus three
distinct compatible descending poses for a new off-range proposal.
Existing validated marker-only transfers retain their own rules. A
future marker-based extension needs a separately measured launch origin.
Do not reject an otherwise legal candidate solely because X exceeds
610, Y exceeds 425, a skip has not occurred yet, or a landing fit for
the *new* hypothetical swing is unavailable.

## 3. Calibrate the projectile

Use the [replay and calibration procedure](README.md#5-calibration-and-shadow-testing).
Record a sample per shot with a series of timestamped observations.
Keep raw marks, confidence and clipping flags. Associate the hook with
the outgoing projectile and lamp until measured settling, a verified
miss, or censoring. Separate initial grapples from transfers and record
Rush, rotation, healing and launch direction.

### A positive control

In [run 3](../../recordings/live-32/analysis/run-03/verification.csv), the
following sequence occurred after the transfer at 8776.

| Frame | Lamp X | Hook center | Interpretation |
| --- | ---: | --- | --- |
| 8777 | 662 | (363, 340) | First observed projectile |
| 8778 | 647 | (401, 319) | Rising |
| 8779 | 633 | (439, 295) | Rising |
| 8780 | 618 | (476, 272) | Rising |
| 8781 | 604 | (515, 250) | Rising |
| 8782 | 590 | (552, 230) | Last visible outward sample |
| 8783–8785 | 575 → 547 | (525, 289) → (496, 289) | Moving with the lamp, confirmed at 8785 |

The outward increments were 37–39 px right and 20–24 px up. By 8783
the displayed hook had repositioned. Do not fit that transition as
projectile velocity or require the flying center to pass through the
settled center.

Across 103 controller-confirmed non-Rush transfers in
[live-32](../../recordings/live-32/analysis/hook-events.csv), 97 contributed
251 adjacent rising pairs with horizontal displacement between 32 and
44 px. The median displacement was (+38, −27) px. The middle 80% of
vertical rises spanned 24–29 px. This screen selects likely single
advances. It supplies an initial estimate only. Refit from all reliable
steps using lamp displacement and independently reviewed contacts.
A fixed slope would misrepresent the example above.

### Parameters and fitting order

1. **World progress.** Infer the distribution of elapsed game steps
   from distinct same-lamp displacement, terrain and scroll. Record
   duplicate runs and uncertainty in sub-tick phase. Treat a missing
   scroll step as unknown. Convert speed to pixels per tick only at the
   boundary of the simulator.
2. **Input response.** Use `observed_us` as the decision clock. Start
   with the existing 20.247 ms observation-to-effect approximation.
   It comes from jump timing. Fit transfers separately. During analysis
   separate observation-to-dispatch from dispatch-to-visible response
   using `last_key_us`. The first visible hook is an upper observation
   bound, subject to occlusion and the sampling interval. In run 3 the
   hook at 8777 was already visible 11.253 ms after logged dispatch,
   or 13.062 ms after the observation at 8776. A fixed 20.247 ms delay
   from that observation would put launch after the first visible
   projectile. Estimate the joint delay and origin from the flight
   trace. If the data cannot separate them, retain a combined effective
   origin at a defined reference instant. Never add dispatch latency twice.
3. **Launch origin.** Predict Ade at input effect using the current
   released-flight curve corrected by recent measured pose residuals.
   Estimate the offset from the pose to the hook center by back-projecting
   the first reliable outward samples. Fit X as well as Y. Rotation and
   the launch animation can move the measured face. Use pooled offsets
   with wider uncertainty where pose-specific evidence is sparse.
4. **Flight.** Fit horizontal and vertical displacement jointly with
   robust residuals. Split multi-step observations by their inferred
   elapsed progress. Start linear. Allow a piecewise slope or curvature
   only if it improves held-out path and contact errors. Preserve
   correlation among origin, delay, speed and launch angle.
5. **Contact region.** Express flying-hook positions relative to the
   tracked lamp. Label the interval from the last outgoing observation
   to the first settled one. Use visible contact, continued rope motion
   and independently reviewed misses to fit a compact inner region and
   an outer plausible region. Include object extent once. Bound the
   outer region with measured object geometry and residuals. A large
   covariance alone must never make every shot plausible.
6. **Attachment and landing.** Fit the contact-to-settling offset and
   confirmation delay separately. Predict a provisional swing only
   inside [the calibrated range](../../src/physics/reference.rs), currently
   584–977 px/s and hook X 359–523. Flag other landings as unsupported.
   A provisional swing cannot seed the real estimator.

The existing 134 ms transfer delay and 60 px horizontal offset describe
a planning approximation for a future settled hook. Do not add either
to a simulated projectile that already models travel and settling.
Report errors separately for first visibility, path, contact interval,
confirmed attachment and safe landing. A timeout while the rope is
visibly attached, as in [run 2 at 3124](../../recordings/live-32/analysis/run-02/frame-3124.png),
is a recognition failure. Exclude it from negative projectile labels.

## 4. Simulate the interception

Use screen coordinates throughout. Let `s` be continuous game ticks from
the current observation, `d` the scenario's input-effect tick, and
`D(s)` the positive cumulative scroll since this image. The nominal
constant-speed case has `D(s) = speed × s / 60`.

```text
L(s) = (lamp_x − D(s), lamp_y) + lamp_residual(s)
O    = predicted_pose(d) + launch_offset
H(s) = O + projectile_velocity × (s − d) + flight_residual(s − d)
R(s) = H(s) − L(s)                                      for s ≥ d
```

The measured projectile velocity is already in screen coordinates.
Apply world scroll once to the lamp. Use actual observed travel up to
the current frame and scenario travel only beyond it. Stop each path
at contact, a measured range or lifetime limit, loss of valid geometry,
or the earliest applicable projectile deadline. Do not infer infinite
reach from a linear fit.

For each pair of consecutive simulated points, intersect the relative
segment `R0 + u × (R1 − R0)` with the lamp's expanded contact region.
For a rectangle, solve each axis for the interval of `u` inside its
bounds and intersect both intervals with [0, 1]. A parallel axis must
already lie inside its bounds. The first common entry gives contact
time. Test both inner and outer regions. Record closest approach and
the failed constraint when neither intersects. This catches contacts
between ticks, even if neither sampled endpoint is inside.

Do not bridge a visible snap to the settled pose with a swept segment.
If the engine's collision sampling is unknown, compare discrete and
swept tests on held-out labels. Count a swept-only contact as marginal
until observations establish that it can attach.

## 5. Decide whether waiting buys a better shot

### Classify coasting before trying a rescue

Extend [route::project](../../src/control/route.rs) to return evidence for
the landing classification. Its current `clear=false` also covers a
clipped viewport, low confidence and hazards. Those cases need different
decisions.

For each credible time-to-contact interval, map possible foot contact
to terrain in the current image. Use `ROOT_X + D(contact)` with scroll,
timing and footprint margins. Trace obstacles and lasers before contact.
Apply the existing HP, shield and route rules once.

| Coast class | Evidence | Implication |
| --- | --- | --- |
| Safe | Entire interval fits measured floor and the route clears hazards | Keep the safe alternative. |
| Hazardous | Measured obstacle or laser exposure, or competing safe and unsafe outcomes | Compare normal survival and damage scenarios. |
| Fatal gap | Every supported coast trajectory crosses the landing height wholly inside a measured open gap, without a reachable earlier platform | Rescue may be eligible. |
| Unknown | No supported trajectory, missing span, viewport clipping, conflicting terrain or ambiguous contact | No forced shot. Continue ordinary safe policy. |

A gap spanning the screen is insufficient by itself. There must be
positive evidence that the contact interval lies inside it. For example,
the logged coast centers at 8959 and 6564 were X 434 and 442. The
current four-tick swing margin at the measured speeds gives roughly
55 and 52 px on either side before additional uncertainty. Both intervals
lie well inside the observed gap from X 210 to 750. Recheck that evidence
on each real observation. Never turn an unsupported extrapolation into
certain death.

### Compare three common first actions

1. **Fire now.** Project through this decision's input delay and simulate
   the outgoing hook. Carry both a missed-shot branch with the attempt
   consumed and a hypothetical attached route. A catch that leads directly
   to another fatal gap is not a complete escape.
2. **Wait.** Advance to the next *usable* observation, then apply that
   decision's input delay. A repeated image consumes real time without
   a new pose. Continue the same scenario through repeats until there
   is fresh evidence or the shot expires. Model larger steps explicitly.
   Waiting preserves the option to coast.
3. **Coast.** Evaluate survival without another transfer before landing.
   This is the reference for spending the only attempt. In the actual
   controller both wait and coast emit `Wait` and are reconsidered on
   the next callback.

Generate one deterministic set of weighted scenarios for all actions.
Start with four observed progress classes (repeat, one, two, three or
more ticks) and up to three joint motion and response samples per class.
Use [conditional cadence](../../src/control/belief/cadence.rs) for the first
transition. For repeats, estimate the *conditional time and displacement
to the next distinct observation*. For the last class retain the
measured tail, including steps beyond three ticks. Bound the
lookahead by contact, loss of target reach and the existing search
horizon. Mark unresolved outcomes unknown. Do not discard their weight.

Group hypothetical future observations by what the controller could
actually measure, including elapsed time, lamp position and pose
uncertainty. Each group gets one continuation choice. Two scenarios
with the same observations cannot pick different actions using hidden
future motion. A future firing time in the beam is a hypothesis. It
never queues input.

### Rank the choices

Keep two distinct measures of reach. For a common first action and
scenario weights summing to one, compute the mass with an inner-region
contact and the mass with any supported contact, including marginal
ones. For waiting, count only contacts still available under its shared
continuation. Exclude routes that are already known fatal even after
contact. Report unknown mass separately.

```text
core(a)      = Σ weight × I(core contact and viable continuation)
possible(a)  = Σ weight × I((core or marginal contact) and viable continuation)
expires(a)   = Σ weight × I(last credible rescue window passed)
```

Count an escape from the immediate gap with an unsupported subsequent
landing in `possible` only. Keep that landing explicitly unknown and
give it no speculative pickup or survival bonus. Report contact coverage
separately for shots with and without supported landing forecasts.

These measures describe geometry under the chosen scenarios. They do not bound
the probability of real attachment. Until independently labeled data
support a catch model, keep the consequences of a miss and of a catch
separate. Compare known fatal outcomes first. On a fatal gap, favor
more core rescue coverage, then plausible coverage. Use the worst
remaining timing margin and existing beam utility to break ties. On
ordinary routes retain the baseline unless a change is supported across
the uncertainty range. If a calibrated attachment model becomes
available, combine catch and miss consequences within each scenario
and use the [survival and utility objective](README.md#4-model-the-cost-of-waiting).
Do not award a certain catch for any geometric intersection.

For the rescue decision, require support from a measured launch region
and bounded fitted residuals. A speculative extreme outside training
support cannot justify an attempt. Use the following ordered rules.

| Condition | Decision |
| --- | --- |
| A safety or legality check failed | Veto the new shot. |
| Coast is safe, hazardous or unknown | Use the ordinary planner. No last-resort override. |
| Coast is fatal and only waiting has a supported intercept | Wait while the later opportunity remains observable. |
| Both have credible shots and the later one has materially better rescue coverage | Wait. Compare paired scenarios including paths in which there is no later opportunity. |
| Now has a robust advantage or equal support and waiting can erase the last window | Fire now. |
| Only a marginal current intercept remains, no better delayed shot is supported and coasting is fatal | Try it once, tagged `last-resort-transfer`. |
| No credible intercept at any time | Keep Space up and log why. No blind press. |

For the first shadow version, compare ordered pairs `(core, possible)`
using the existing 0.08 tolerance as a provisional indifference band
on each component. Check core first. A positive current opportunity
versus **zero** remaining future opportunity always wins on a fatal gap,
even below that band. For tied coverage, prefer the action retaining a
chance on scenarios where the other loses all remaining opportunities.
If the evidence is still tied, use the larger worst-case timing margin,
then the beam value, then the existing action. Freeze the ordering for
replay. Validate the band on whole runs and report sensitivity to it.

A weak early shot should not consume a strong later opportunity. For
example, if only a marginal shot exists now and waiting retains a core
intercept across most scenarios, wait. If the only possible shot is
marginal now and every feasible delay misses, fire. In both cases
positive proof of a fatal coast and all legality checks are required
for the override.

Distinguish **no future intercept** from **no estimate**. For the
last-resort rule, sweep the remaining launch interval up to landing
or the lamp passing out of reach. Bound the earliest legal next shot
by the next distinct observation and its response delay. Prune an
interval only when even the outer paths cannot intersect. If the
simulation budget runs out or unmodeled motion could still yield a
better shot, report the later opportunity as unresolved. Do not
convert a truncated search into permission to force a shot.

At 8959 and 6564 the first comparison must include a normal advance
and a 29 px advance, whether or not a duplicate preceded the decision.
The latter is a regression scenario for the range of observed motion.
In production its weight and displacement come from the causal motion
model. The logged next frame is never an input. At 8960 and 6566 a
late candidate may still intersect the outer region. Only the fitted
model can establish whether that candidate merits the sole attempt.

### Integrate with the beam

- Put a pure projectile simulator and calibrated parameters under
  `src/physics/`. It consumes pose, lamp, launch and motion hypotheses.
  It cannot mutate tracks or dispatch input.
- In `Flight::airborne_action`, construct the legal shot before applying
  `transfer_ready`, `closing_transfer` or `comparison.advance`. Keep their
  outputs as reference features and as the fallback for ordinary routes.
  Carry the old pose limits only in baseline diagnostics.
- In `planner/window.rs`, return the three evaluations, coast evidence,
  support flags, loss reasons and rescue eligibility. A missing fit
  for a hypothetical new swing must not short-circuit this comparison.
- In `Search::air`, evaluate each feasible first action before
  width-eight pruning. Apply one consistent comparison to immediate,
  delayed and coast branches. Disable the fixed `MISSED_WINDOW`
  surcharge and any duplicate waiting cost for these evaluated branches.
  Keep the deterministic rescue decision available even when the beam
  cannot construct a fitted future path. If the *current* landing is
  unknown, the forced rescue remains disabled.
- On a real press consume the attempt for this flight. Repeated images,
  a brief visibility loss or a timeout cannot rearm it. Only a new
  verified physical opportunity can do so. Use the existing pending-shot
  timeouts and measured latch criteria. No new input queue or GPU pass.
  Preallocate scenario storage and cap simulation work per decision.

## 6. Instrumentation and acceptance

Log per decision the pose sources, target ID and bounds, distinct sample
times, scenario weights, effect time and origin, projectile parameters,
first intersection, closest miss, support status, landing interval,
coast class, candidate vetoes, core and possible coverage, loss of the
last window, tie-break and selected reason. Include baseline action and
the actual dispatch timestamp when one exists.

For a separate timing investigation, count raw callback sequence, capture
timestamp, callback arrival and sampling disposition **before** the
`Cadence::take` return in [play.rs](../../src/session/play.rs). The sampler
is defined in [live.rs](../../src/session/live.rs). For a short diagnostic
run only, add a bounded asynchronous playfield fingerprint for both
accepted and skipped callbacks. Mark an unavailable fingerprint unknown.
Compare pixel checks against stable landmarks and measure logging cost.
Callback timestamps alone cannot distinguish duplicate images, game
presentation and Windows delivery. The existing archives contain only
accepted observations.

| Test | Required result |
| --- | --- |
| Continuous geometry | Exact boundary hit, parallel miss, between-tick pass, moving lamp, scroll applied once, no intersection across a snap. |
| Safety and negative cases | No forced shot with safe floor, unknown landing, ambiguous lamp, stale pose, current hook, cooldown, used attempt, repeat or any safety stop. |
| Opportunity cost | Wait for a materially better future intercept. Take one plausible current shot when delay loses every rescue. Never retry on repeated frames. |
| Run 1 at 8959 and run 2 at 6564 | Offer immediate fire to the evaluator. Show the risk of a 29 px advance without requiring an earlier skip. Report the ranking and any veto. |
| Later states at 8960 and 6566 | In a separate replay with the earlier shot withheld, evaluate the remaining intercept even above Y 425. If the earlier shot fired, no second attempt is allowed. |
| Successful references | Preserve run 3 at 6213 and 8776, run 5 at 10367, and their measured confirmations. Include live-31 run 4 at 9102 and the prior high-speed fixtures. |

Follow the [paired evaluation plan](README.md#evaluation-order).
Separate the count of new proposals from confirmed contacts and survival.
The desired result on both falls is an earlier credible attempt. If
calibration cannot support one, retain the unresolved case and its
measured miss distance. Never hard-code a frame, turn an unfired shot
into a negative label, or claim a counterfactual catch from replay.
