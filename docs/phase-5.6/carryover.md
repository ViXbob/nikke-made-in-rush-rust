# Measuring carryover between attempts

The [schema 3 evaluator](../../src/calibration/evaluate/ablation.rs)
isolates each kind of batch learning. Use the [offline workflow](workflow.md)
to import the retained recordings through live-35. Set `$manifest` to
the resulting manifest and choose a new output directory.

```powershell
$rush = 'target\release\rush.exe'
$out = 'recordings\phase56\carryover-v3'
$old = 'recordings\live-35\run-01\snapshot.json'
& $rush evaluate-model --manifest $manifest --incumbent $old --output $out --strict --ablations
& $rush replay-batch --manifest $manifest --journal "$out\journal.json"
```

All six alternatives begin with the same offline profile. Frozen keeps
the profile fixed. Online adjusts it within one attempt. Timing, Motion
and Visibility each allow a single family of changes between attempts.
Batch allows all three. Each history starts over at run 1 of each
session. A change after run N first affects run N+1. No action, HP,
track or elapsed hold time passes between runs.

## Interpreting the reports

- `ablations.json` has one row per attempt and alternative. The starting
  snapshot ID, carried status, absolute losses and differences from
  Online describe this attempt. The update describes the model available
  to the next attempt. A negative loss difference favors the candidate.
  The report includes changed action frames, reason and deadline counts,
  missing confirmations, changed stops, rejected proposals and rollbacks.
- `ablation-groups.json` pools subsequent whole attempts by session and
  mode. The first attempt has no predecessor, so it appears only in the
  detailed report. Unchanged starting models stay in the comparison.
  The scorer checks the same measurement labels and clocks on both
  trajectories before computing a paired difference. A missing loss
  means there was no eligible evidence.
- `protected-cases.json` tests expected behavior directly on the
  recordings. The [reviewed cases](../../src/calibration/evaluate/guards.rs)
  include a deliberate wait, a repeated hook, a missed pose, an
  approaching laser and a clipped swing. Each mode has to preserve
  its own confirmed presses. The strict comparison also checks each
  carryover history against Online for lost confirmations or changed
  stationary stops.
- `routes.csv` records action differences and, where the same scenario
  set covers both actions, changes in fatal risk, HP loss, unresolved
  mass and surviving coin points. Only the first differing action has
  the same history of inputs. Later rows are diagnostic. Adding the
  overlapping forecasts would count the same hazard or pickup repeatedly.
  Use [the route comparison](../../src/calibration/evaluate/routes.rs)
  to inspect a choice and its uncertainty. A recorded trajectory
  cannot establish a new survival time or score.

## What the learner can accept

Timing uses multiclass Brier loss for the previous progress forecast.
Motion uses 0.95 quantile loss on absolute error in measured scroll
distance. Both use a prefix for fitting and later blocks for validation.

Visibility uses absolute error in feet height predicted from a healing
marker. Only distinct measured markers with a measured face and feet
supply a label. A valid overlap no longer requires a moving landmark
or a held hook. The [scorer](../../src/model/validation.rs) uses the
previous offset prediction and gives each healing episode equal weight.
A marker occlusion shorter than the controller freshness limit stays
within the episode. A repeated marker supplies no new vote.

At least four episodes from earlier verified attempts must support a
proposal. A later whole attempt supplies at least four independent
episode scores for validation. The proposal uses the median of the
earlier episode medians, constrained by the fitted overlap spread and
the offline prior. Promoted observations are consumed once. A rollback
clears the accumulated evidence. The [controlled drift test](../../tests/unit/model.rs)
exercises a correctable offset, an insufficient challenge, improved
next-attempt error and rollback on a reversed offset. A synthetic
challenge demonstrates the mechanism only.

The [batch learner](../../src/model/batch.rs) checks the combined
change on the current and preceding eligible attempts. It also runs
[fixed synthetic probes](../../src/model/validation/guards.rs) with
both snapshots on independent normalized observations. The probes
cover no target, an unconfirmed projectile, a repeated image after
confirmation with hidden pose, and loss of focus while holding Space.
Each must meet its own expected outcome. Repeating a known error on
both traces fails the probe. All checks occur after key-up. Only the
session gate can send input or authorize another attempt.

The recorded sessions have already been inspected. Report loss by
session and review the first changed action. Performance claims about
new scores or survival require prospective attempts.

## Visibility sensitivity

The [sensitivity study](../../src/calibration/evaluate/stress.rs) uses
the same real scenes and full attempt order, with a deliberate error in
the **starting profile**. It runs separately from the ordinary comparison.
Give it a fresh output directory.

```powershell
& $rush evaluate-model --manifest $manifest --visibility-stress --output recordings\phase56\visibility-stress
```

The perturbations are symmetric and set before scoring. The fitted
cross spread is 39 px. Each session begins with an offset 19.5 px
below or above the 20 px prior. Only marker alignment may carry over.
Every affected attempt is replayed with the same biased prior and
online-only adaptation for comparison. The ordinary model, measurement
coordinates and labels are unchanged.

`visibility-stress.json` contains the initial and carried offsets,
challenge statistics, updates, episode counts, per-attempt error and
action differences for both directions. The two perturbed copies share
the same images. They do not supply new independent training examples.

### Controlled results through live-35

With profile `8f1b237c0`, the two perturbations on 53 real observation
sequences produced three accepted updates. The following table covers
every attempt that actually inherited a correction. Each contained
one measured healing episode. Errors are mean absolute pixels.

| Next attempt | Synthetic bias | Online only | Visibility carryover | Changed actions |
| --- | ---: | ---: | ---: | ---: |
| live-23 run 5 | +19.5 | 15.167 | 14.663 | 0 |
| live-26 run 5 | −19.5 | 20.000 | 19.741 | 0 |
| live-30 run 5 | −19.5 | 21.969 | 21.848 | 0 |

Mean error decreased from 19.045 to 18.751 px across these three
episodes. No recorded stop or previously confirmed shot changed. The
first two attempts belong to the training sessions and the third to
development. These results show that a sufficiently strong offset error
can be detected and corrected in this controlled experiment. They
cannot establish a gain under ordinary calibration or on new sessions.
