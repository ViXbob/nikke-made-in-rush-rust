# Phase 5.7 · Motion and ground contact

A healing overlay can cover Ade's shoes while she is running, jumping
or swinging. Phase 5.7 decides how much to trust each observation before
using it to classify motion. Schema 15 is the first profile to use this
path. Schema 16 extends the [Phase 5.6](../phase-5.6/README.md) SHOT and
WAIT comparison to [initial grapples on measured descents](../PHYSICS.md#initial-grapple-during-a-jump-in-schema-16).
Schema 17 adds [late transfer contact and release motion](../PHYSICS.md#late-transfers-in-schema-17).
Schema 18 adds [earlier transfers and partial jump poses](../PHYSICS.md#earlier-transfers-and-partial-jump-poses-in-schema-18).

[Replay and validation](validation.md) covers live-23 through live-42 and
live-45. The [initial grapple study](validation.md#initial-grapple-study)
adds live-46. The [transfer study](validation.md#late-transfer-study)
adds live-47. The [recovery comparison](validation.md#initial-grapple-and-transfer-recovery)
adds live-48. The full recordings and review artifacts stay local.

## The missed gap

The [original run](../../recordings/live-45/run-01/frames.csv) shows
the last actual Space release at frame 3942. At frame 4020 HP rose
from 65% to 75%. A detected healing marker followed at frame 4023.
The platform was still underneath Ade at reference X 287.

| Frame | Face Y | Foot Y | Platform right | Schema 14 |
| ---: | ---: | ---: | ---: | --- |
| 4023 | 546 | 581 | 438 | Running, waiting for the gap |
| 4024 | 546 | 579 | 425 | Lost the direct ground observation |
| 4026 | Missing | Missing | 400 | Lost player |
| 4027 | 543 | 563 | 388 | Inferred a launch 45 ms earlier |
| 4030 | 539 | 561 | 363 | Still waiting for a hook opportunity |

The [image at 4030](../../recordings/live-45/analysis/run-01-frame-4030.png)
shows the player on the platform. At [4042](../../recordings/live-45/analysis/run-01-frame-4042.png)
Ade was falling. The old ground test required a shoe height of at least
580. A reading below 565 independently established flight. The controller
lost eligibility before that second threshold was crossed. Fixing only
the inferred launch would still leave the jump planner inactive.

## P0 · Measurement reliability

The [detector frame](../../src/physics/observations.rs) keeps its original
observations. The [motion tracker](../../src/control/belief/motion.rs)
checks the face, foot, floor and hook together. On an active frame with
floor support, no hook and the face in its running band (Y 525–555), a
shoe above the running band (Y below 580) may be a shortened silhouette.
This test works even if no visual effect was recognized.

The [height filter](../../src/control/belief.rs) consumes one measurement
at a time because the landmarks are correlated. A reliable shoe uses
the existing 6 px standard deviation. Otherwise a measured face plus
35 px uses 12 px, or an aligned cross uses 25 px. The marker can help
track height but cannot certify ground contact or takeoff. A rejected
shoe cannot train either the local cross offset or the
[online correction](../../src/control/learning.rs).

## P1 · Physical evidence

The tracker distinguishes a single measured contact, established contact,
briefly retained contact and unknown contact. A direct landing needs
three consecutive supported observations including at least two distinct
poses and a fresh final observation. A duplicate cannot establish or
refresh a landing. The previous distinct observation expires after
80 ms, matching the pose filter's support interval.

A previously established running stance can persist for up to 80 ms
from its last direct observation. The controller requires current
floor support, a new shortened observation, a running face within
12 px of the standing face and no active launch, held input, spent
shot or swing. A missing body cannot issue an input. Loss of floor,
a hook or ascent clears standing memory. The current ground probability
must still be at least 0.9, the existing high-confidence criterion
for a carried approach. The retained stance gives no extra likelihood
to the next observation.

The filter keeps the ground, jump, swing and released-flight modes.
A missing foot by itself contributes no evidence against ground.
A face above the takeoff band (Y below 510) supplies direct flight
evidence. For a foot reading below 565 the tracker checks for a recent
jump command and reliable shoes, or corroborating motion on distinct
observations. A shortened shoe requires both landmarks to rise and the
face to rise at least 5 px. The 200 ms command window follows the
existing takeoff timeout. The 5 px and 12 px allowances are engineering
bounds, not fitted confidence intervals.

### Update the probabilities using a Bayesian filter

Let $b_t(i)$ be the probability of motion mode $i$ given the observations
and inputs through the current observation. The four entries of
`Belief::modes` are **ground, jump, swing, released flight**, in that order.
Healing affects landmark visibility. It has no entry in this distribution.

The general Bayesian filter predicts from the previous belief and action
$A_{t-1}$, then uses observation $O_t$ to update the prediction.

$$
\bar b_t(i) = \sum_j P(S_t=i \mid S_{t-1}=j,A_{t-1})\,b_{t-1}(j)
$$

$$
b_t(i) = \frac{P(O_t\mid S_t=i)\,\bar b_t(i)}
{\sum_k P(O_t\mid S_t=k)\,\bar b_t(k)}
$$

#### What schema 15 computes

[`Belief::observe_pose`](../../src/control/belief.rs#L773) uses a
heuristic approximation. It carries forward 70% of each previous
weight, adds 0.01 to every mode and adds 0.30 to the mode suggested by
the flight state. In priority order, a released swing selects released
flight, a latch or held swing selects swing, a launch or airborne state
selects jump, and otherwise the controller selects ground. Direct ground
contact adds another 0.75 to the ground weight.

The code then takes the first applicable row below. Only reliable feet
reach this step. Retained contact does not count as a new measurement.

| Observation | Ground | Jump | Swing | Released flight |
| --- | ---: | ---: | ---: | ---: |
| Confirmed latch | 0 | 0.02 | 1 | 0.01 |
| Direct contact (`Observed` or `Established`) | 1 | 0.08 | 0.01 | 0.08 |
| Takeoff evidence or reliable foot Y below 565 | 0.01 | 1 | 1 | 1 |
| No decisive evidence, including missing shoes alone | 1 | 1 | 1 | 1 |

The final update multiplies corresponding weights and
[`normalize`](../../src/control/belief.rs#L153) divides by their sum.

```rust
self.modes = normalize(std::array::from_fn(|i| prior[i] * likelihood[i]));
```

Repeated observations skip the entire mode update. A fresh observation
with neutral likelihood still advances the prior.

#### Known limitation · Motion probabilities are uncalibrated

Schema 15 uses a heuristic Bayesian update. The transition weights and
observation likelihoods are hand-set. Direct ground contact adds 0.75
to the ground prior and also favors ground in the likelihood. Using the
same observation twice can make the controller overconfident.

Treat the normalized values as controller confidence scores. A ground
score of 0.97 does not establish that Ade is grounded in 97% of similar
frames. The [replay checks](validation.md) verify decision timing and
preservation of earlier actions. They do not measure calibration.

Future work should fit action-conditioned transition probabilities and
observation likelihoods from labeled sequences, use each observation
once, and compare predicted probabilities with observed frequencies on
held-out runs. Report obscured and fully visible poses separately.

#### Live-45 run 1, frame 4024

The [replay trace](../../recordings/phase56/motion-81/gap-timeline.csv)
gives a ground weight of 0.999005 at frame 4023. At 4024 the face
stayed at Y 546 and the shoe moved to Y 579. The tracker retained
support and rejected the shortened shoe. Ground was still the
controller's prior mode. With neutral likelihood and no direct-contact
bonus, the normalized ground weight was

$$
\frac{0.7(0.999005)+0.01+0.30}{0.7+4(0.01)+0.30}
\approx 0.970484.
$$

That cleared the [0.9 retention check](../../src/control/belief.rs#L891).
The ground planner then evaluated the measured gap and issued `Jump`.
The filter computed the ground probability before that command.

## P2 · Decisions and input

[Flight](../../src/control/flight.rs) consumes the shared landing and
takeoff decisions. It still owns the press, release, cooldown and
attempt state. The [jump comparison](../../src/control/planner/first.rs)
requires established contact for its measured override. A retained stance
can only pass an existing gap or gap-route cue to the ground planner
during positive progress with live HP outside Rush. The measured gap
must start within five pixels of the supporting floor edge. It cannot
clear a spent shot, establish a landing, authorize a pickup detour or
advance a laser jump. The planner still chooses whether to jump.

State is separate from input. A commanded tap can report Jumping
before the player is observed to rise. Check the action, launch clock
and ascent evidence together. Keep the actual key events out of the
controller. Healing-specific observation recovery for an already owned
hook remains independent of ground contact.
