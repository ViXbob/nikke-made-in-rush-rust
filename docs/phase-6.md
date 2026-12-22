# Phase 6 · Optional hook collection

The first Phase 6 policy can spend an unused airborne press to collect
coins or power-ups with the hook and rope. A `Collect` action uses the
shared binding. Its success is measured by pickups. It is kept separate
from `Grapple` and `Transfer` attachment attempts. The standard controller
and the built-in Phase 5.7 profile retain their previous behavior.

See the [Phase 6.0 design and calculations](phase-6.0/README.md) for
the landing checks, rope geometry, prop values, worked decisions and
the [94-run timing comparison](phase-6.0/README.md#matched-replay-through-live-50).

## Replay

Use a new output directory each time. This example reads a recording
without starting the game or sending input.

```powershell
$dir = 'recordings/phase6-study'
New-Item -ItemType Directory -Path $dir
$run = 'recordings/live-49/run-02'
$rush = 'target/release/rush.exe'
& $rush replay "$run/frames.rush" --focus-log "$run/frames.csv" --scene-cache recordings/.cache/live-scenes/live-49-run-02.zst --phase6 online --decisions "$dir/actions.csv" --learning-log "$dir/reward.csv"
Import-Csv "$dir/reward.csv" | Where-Object action -eq Collect | Select-Object frame, collect_coin_points, collect_prop_value, collect_reward, collect_next
```

`--phase6` accepts the same modes as [Phase 5.7](phase-5.7/README.md).
It selects schema 27 with [transfer recovery](phase-6.0/README.md#schema-27-transfer-recovery)
using the schema 18 calibration. It also accepts a pinned schema 19 through 27 snapshot.
A saved batch uses the selected schema
during reproduction. Earlier model schemas cannot enable this policy.
The [live input safeguards](PLAY.md#enable-live-controls) still apply.

## Eligibility and release

The [controller](../src/control/flight/collection.rs) evaluates collection
only on the descending part of an owned, released swing. It needs the
normal key-up interval, a distinct frame, a measured face and feet, and
a clear projected landing. It rejects damage blinks, healing markers,
Rush and transitions, a tracked target or projectile, a visible forward
lamp, and any forward obstacle or laser. A preceding gap is allowed
only while the predicted descent clears its edge. One measured floor
span must cover the full touchdown interval plus 60 ms of travel.

The [available flight time](phase-6.0/README.md#trajectory-and-release)
limits both hook reach and the planned hold to three through nine
60 Hz ticks. The controller spends one attempt, requests release at
the deadline and rechecks the trajectory while holding. Only an
existing hold can bridge a brief pose loss during healing. No latch
is required and no extra jump is scheduled. The normal clock, focus,
stop and physical key checks remain in force. This is a forecast of a
safe coast under current observations. Unexpected terrain or a change
in flight physics after a real press can still affect a run.

## Reward estimate

Schema 26 uses [continuous tip geometry and three possible future poses](phase-6.0/README.md#schema-26-trajectory-and-pose-uncertainty).
It evaluates [all measured launch heights](phase-6.0/README.md#schema-25-launch-height)
and prices the option to wait again using
[finite-horizon stopping](phase-6.0/README.md#schema-24-finite-horizon-stopping).
It uses [conditional pickup probabilities](phase-6.0/README.md#schema-23-conditional-collection)
and protects coin-led and close-body press timings. The manual gold
distance table below describes the earlier policy and its fallback.

The [pickup model](../src/physics/collection.rs) advances visible objects
with positive scroll speed. Each one-, two- and three-tick response has
a trajectory from the hand to the outgoing hook. For each object, the
minimum distance to that moving segment includes its tip. Repeated
proximity contributes once per trajectory. The controller averages over
the existing response probabilities. It excludes nearby items and items
within the union of the ordinary and calibrated body pickup bands when
they would reach Ade on the existing coast.

The learning CSV stores expected gold and silver counts $\widehat G$
and $\widehat S$ in `collect_gold` and `collect_silver`. Let $V$ be
`collect_prop_value`. The direct coin estimate $C$ and total reward
$R$ are logged as `collect_coin_points` and `collect_reward`.

$$
\begin{aligned}
C&=50\widehat G+5\widehat S,\\
R&=C+V.
\end{aligned}
$$

The [schema 20 reward model](phase-6.0/README.md#schema-20-reward-model)
prices HP by speed and expected use, shields by the probability of
preventing damage and fragments by the probability of an additional
Rush. Magnet pulls include visible coins and props. The model discounts
items likely to be collected on the existing coast. The coin total
already includes `collect_magnet_coins`. At most one of each power-up
type earns credit. See
`collect_heal_value`, `collect_shield_value`, `collect_magnet_value` and
`collect_fragment_value`. These are planning preferences. Only the coin
term is denominated in directly earned points.

A press requires at least one gold coin's worth of total expected value
and must match or beat `collect_next`, the lower of the nominal next
tick and the [weighted forecast](phase-6.0/README.md#probability-weighted-wait).
The next callback reassesses eligibility.
The controller does not add forecasts from overlapping frames.

## Manual evidence and limits

The five local [manual recordings](../recordings/manual-for-calibration-20261220-221949/)
contained 84 non-Rush shots with no forward lamp. Of these, 82 followed
a swing and two followed a ground jump. The latter have too little
evidence for this first policy. In manual run 1, press frame 1496, six
coins disappear from an elevated nine-gold block while the rope sweeps
through it. The [fixture](../tests/unit/physics/collection.rs) estimates
5.64 gold or 282 direct points on that block. The full HUD change
includes other coins along Ade's path.

The launch offsets and rise rates approximate the manual outward
samples in three pose bands through schema 25. Schema 26 interpolates
the fitted coefficients continuously. Only schemas 19–24 restrict face Y to 250–420. The nine-step
hand and tip paths are short empirical approximations. Manual runs 1–4
supply the distance weights. A stable elevated gold track disappearing
near a positive gold-counter change is a pickup proxy. The first two
bins have $312/331$ positives below 15 px and $9/25$ from 15 to 25 px.
The implementation rounds these to 0.94 and 0.36 and gives more distant
positions zero credit. With response uncertainty, the pickup forecast
on held-out manual run 5 predicts 132 of 155 candidate tracks as likely
pickups, with 127 positives among those 132. There are 134 positive
proxies in total. Occlusions, magnet effects and concurrent body pickups
can confound these labels. Silver and props borrow the gold geometry.
No alternate score gain is verified by these measurements.

## Rush entry comparison

Run the [schema 22 study](phase-6.0/README.md#schema-22-rush-entry)
with a new directory. The test runs the schema 21 incumbent, all switches
disabled, each of P0–P3 alone and all four changes together.

```powershell
$d = 'recordings/rush-entry-check'
New-Item -ItemType Directory -Path $d
$rush = 'target/release/rush.exe'
& $rush import-auto --through 52 --workers 5 --output "$d/history.json"
$env:RUSH_ENTRY_MANIFEST = "$d/history.json"
$env:RUSH_ENTRY_OUT = $d
try {
    cargo test --release --locked --lib control::rush_replay::opening_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_ENTRY_MANIFEST, Env:RUSH_ENTRY_OUT
}
& $rush evaluate-model --phase6 --manifest "$d/history.json" --incumbent recordings/live-51/run-01/snapshot.json --output "$d/comparison" --strict
& $rush replay-batch --manifest "$d/history.json" --journal "$d/comparison/journal.json"
```

Use the original archives even with a warm scene cache. The additional
Rush face evidence uses actual pixels. The strict command reports
historical protected failures. Compare the failed cases and check
the journal separately. The original collection-only study below
keeps its earlier profile and corpus.

## Complete-history comparison

Run from the repository root with a fresh `$dir` and the same `$rush`
as above. The schema 18 incumbent is the current built-in JSON profile.

```powershell
& $rush import-auto --through 50 --workers 5 --output "$dir/history.json"
& $rush evaluate-model --phase6 --model recordings/live-51/run-01/snapshot.json --manifest "$dir/history.json" --incumbent src/model/default.json --output "$dir/comparison" --strict
& $rush replay-batch --manifest "$dir/history.json" --journal "$dir/comparison/journal.json"
$env:RUSH_COLLECTION_MANIFEST = "$dir/history.json"
$env:RUSH_COLLECTION_OUT = "$dir/collection.csv"
try {
    cargo test --release --locked --lib control::collection_replay::collection_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_COLLECTION_MANIFEST, Env:RUSH_COLLECTION_OUT
}
```

The [paired test](../tests/unit/control/collection_replay.rs) checks all
94 attempts and 908,855 frames, allowing only collection presses, holds
and releases on former WAIT frames. It checks latch and stop preservation
and the key-up deadline. The candidate's `metrics.json` separates
`collection_shots`, `expected_coin_points` and `expected_prop_value`.
The existing strict evaluation has historical failures. Compare its
protected cases to the incumbent and verify the journal independently.
The [94-run online comparison](phase-6.0/README.md#matched-replay-through-live-50)
proposed 1,880 collection shots with schema 21 and 1,430 with schema 20.
Neither displaced a jump or attachment attempt. Real pickup yield requires
a separate authorized live run.
