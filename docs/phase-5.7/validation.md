# Phase 5.7 replay and validation

[Motion and ground contact](README.md) describes the policy. This review
compares schema 15 with the schema 14 profile used to start live-45.
Only the schema differs between the two starting profiles. The detector,
trajectory fits, transfer probabilities and WAIT comparison are unchanged.

## Results

The import contains 81 complete automatic attempts, 757,291 observations
per mode. It includes the 78 retained runs through live-42 and all three
live-45 runs. The two quarantined controller recordings, live-43 and
live-44, are excluded explicitly. Each attempt uses its original archive,
focus, capture clock and observation clock. The controller receives no
recorded actions or key state.

| Mode | Schema 14 jumps retained | Shots retained | Confirmed catches retained | New jumps | Changed stops |
| --- | ---: | ---: | ---: | ---: | ---: |
| Frozen | 4,911 / 4,911 | 6,696 / 6,696 | 6,634 / 6,634 | 1 | 0 |
| Online | 4,911 / 4,911 | 6,698 / 6,698 | 6,635 / 6,635 | 1 | 0 |
| Batch | 4,911 / 4,911 | 6,698 / 6,698 | 6,635 / 6,635 | 1 | 0 |

All 80 other attempts had identical actions. The only changed sequence in
each mode is live-45 run 1. The first different decision is a gap jump
at frame 4024 with approximately 205 ms to the detected gap. The ground
posterior is 0.970484. Frames 4025–4030 hold the tap, and frame 4031
releases on loss of pose. The input remains balanced. At 4027 the
controller retains the command clock from 4024. The shortened shoe no
longer supplies independent takeoff evidence.

The recorded run never issued this jump. The change repairs the missed
input in replay. Only a new live attempt could show the resulting flight,
catch, landing or score. There is no Phase 5.7 live result yet.

## Healing cases

The [paired test](../../tests/unit/control/motion_replay.rs) counts an
on-frame healing jump when a HEALING mark is visible at the schema 14
jump decision. All 21 retained their frame and action. Counting a marker
in the preceding 200 ms as well expands the set to 39 retained jumps.
This wider definition includes the on-frame cases.

| Recording | Frame | Observed behavior in schema 15 |
| --- | ---: | --- |
| live-45 run 1 | 4024 | Original WAIT becomes a gap jump from retained support |
| live-45 run 1 | 4027 | HOLD on the existing tap, no inferred takeoff |
| live-45 run 2 | 2860, 2874 | Neither shortened silhouette creates a launch |
| live-45 run 2 | 5316 | Genuine gap jump preserved, lift recognized at 5317 |
| live-45 run 3 | 2209 | Genuine gold-arc jump preserved, lift recognized at 2213 after missing poses |

An independent check used the actual recorded jump presses as labels.
It required a visible face above Y 510 and feet above Y 565 together
within 200 ms, before the next press. Of the 21 recorded jumps with a
healing marker, 19 had that visible response. Both schemas preserved
all 19 on the exact frame. Two responses were obscured. Live-26 run 5
frame 4404 was retained. Live-33 run 2 had a recorded press at 1114
and both policies proposed 1115, following the existing key-up interval.
The two sets of 21 therefore use different clocks for one case.
Across all 4,908 recorded jumps, 4,898 met the visible response rule.
Both versions matched 4,894 of those on the recorded frame.

## Historical requirements

The chronological journal reproduced all 81 attempts. The release build,
formatting, Clippy and 306 default tests passed. The stricter historical
checks remain red. The same ten of 280 independent guards failed as on
schema 14. The extended suite had the same three library and six
integration failures, covering seven historical timing differences and
two diagnostic names. These checks remain in place. A clean comparison
to schema 14 alone does not certify the older expectations.

## Reproduce

Use the [Windows build environment](../../README.md#build-on-windows).
Choose a fresh local directory. The first live-45 snapshot provides
the immutable baseline. The current built-in profile enables Phase 5.7.
`--phase57` and `--phase56` are aliases for the same option. Passing a
historical model selects that model's behavior. Phase 5 remains the
default without an explicit mode.

```powershell
cargo build --release --locked
$dir = 'recordings/phase56/motion-review'
New-Item -ItemType Directory -Path $dir
$rush = '.\target\release\rush.exe'
$base = 'recordings/live-45/run-01/snapshot.json'
& $rush import-auto --through 45 --workers 5 --output "$dir/history.json"
& $rush evaluate-model --manifest "$dir/history.json" --model src/model/default.json --incumbent $base --output "$dir/compare" --strict
& $rush replay-batch --manifest "$dir/history.json" --journal "$dir/compare/journal.json"
```

`--strict` writes its reports before returning a failure for historical
cases. Review `protected-cases.json`, `changes.csv` and `metrics.json`.
Run chronological reproduction separately even if the historical checks
fail. The [unit tests](../../tests/unit/control/motion.rs) cover missing
and clipped observations, repeated poses, hook and floor loss, and
takeoff with or without an existing jump command.

```powershell
cargo test --release --locked --lib control::belief::motion::
$env:RUSH_MOTION_MANIFEST = "$dir/history.json"
$env:RUSH_MOTION_OUTPUT = "$dir/online.csv"
try {
    cargo test --release --locked --lib control::motion_replay::motion_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_MOTION_MANIFEST, Env:RUSH_MOTION_OUTPUT
}
$run = 'recordings/live-45/run-01'
& $rush replay "$run/frames.rush" --phase57 online --focus-log "$run/frames.csv" --scene-cache recordings/.cache/live-scenes/live-45-run-01.zst --decisions "$dir/run-01.csv" --diagnostics "$dir/run-01-diagnostics.csv"
```

The optional paired CSV includes every live-45 observation and selected
earlier events. Both controllers step through all observations before
the output filter runs. The `ground` column is the posterior, `contact`
is the evidence available for floor decisions, and `ascent` records
takeoff evidence. The `old_launch` and `new_launch` clocks can include
inferred launches. Use the actual actions to count presses.

## Initial grapple study

The [schema 16 replay](../../tests/unit/control/grapple_replay.rs) uses
84 attempts and 791,710 observations through live-46. The two flagged
controller recordings remain excluded. Every stage starts with a fresh
online controller. The original observation clocks and focus are the
only log inputs. The test checks all actions before selecting rows for
its local CSVs.

| Stage | Cumulative change | New presses | Displaced presses |
| --- | --- | ---: | ---: |
| A | Independent vertical clock and horizontal uncertainty | 0 | 0 |
| B | Distinct descent poses and remaining ticks | 0 | 0 |
| C | Shadow projectile and time-to-contact evaluation | 0 | 0 |
| D | Paired comparison inside the previous launch envelope | 0 | 0 |
| E | Projected rescue opportunities independent of the 425 ms cutoff | 1 | 0 |

On a qualifying measured descent, a paired winner can override either
direction of the previous launch recommendation. An inconclusive pair
uses the historical angle preference with positive timely contact
support. The old elapsed-time cutoff still applies to pinned models and
outside the supported rescue path. Transfers and Rush retain their own
rules. See the [jump calibration and limitations](../PHYSICS.md#initial-grapple-during-a-jump-in-schema-16).

The only changed press in frozen, online and batch mode is live-46/1
frame 9609. The online replay retains all 5,127 jumps and 7,019 shots,
including the catch starting at 10387 in live-46/2. Frames 9610–9616
hold the new input, then 9617 releases it on the recorded fall. There
is no recording of the alternative shot. Rows tagged `prefix` rerun a
single independent decision from the schema 15 state just before that
frame. They show how the alternatives evolve if no earlier press occurs.

The strict evaluation retains ten pre-existing failures across five
cases in online and batch mode on live-33/3, live-34/3 and live-42/6.
Compare failed assertions by session, run, mode, frame and expectation.
Both chronological journals reproduce. The older 44-run test also
reports transfer displacements in live-28/3, live-29/1 and live-30/3.

Run from the repository root with a fresh output directory.

```powershell
$dir = 'recordings/grapple-study'
$rush = 'target/release/rush.exe'
New-Item -ItemType Directory -Path $dir
& $rush import-auto --through 46 --workers 5 --output "$dir/history.json"
$env:RUSH_GRAPPLE_MANIFEST = "$dir/history.json"
$env:RUSH_GRAPPLE_OUT = "$dir/stages"
try {
    cargo test --release --locked --lib control::grapple_replay::history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_GRAPPLE_MANIFEST, Env:RUSH_GRAPPLE_OUT
}
```
