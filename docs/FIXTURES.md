# Recording fixtures

Start with the [default tests](DEVELOPMENT.md#run-the-tests). The
additional tests here replay local data with NIKKE closed. Run them
from the repository root in PowerShell. Keep recordings and exports
local under `recordings/`.

## Full suite

Use this command with the four [manual recordings](#manual-recordings)
and live sessions 10, 12, 13, 16, 17, 18, 19 and 21 through 31.
The [archive test](#recording-format) needs about 5 GB of temporary space.

```powershell
cargo test --release --locked -- --include-ignored
```

| Coverage | Source and data |
| --- | --- |
| Calibration, input and detectors | [Manual recordings](#manual-recordings), [result cards](#result-cards), [Space events](#space-events) and [platform labels](#platform-labels) |
| Live-10 through live-26 | [Transfer and hazard replays](#transfer-and-hazard-replays) and [recording format](#recording-format) |
| Live-27 through live-31 | [Phase 5.5 replays](#phase-55-replays) and the live-28 result screens |
| Live-32 | [Design regressions](phase-5.5/README.md#live-32-design-proposals) for review outside the automated suite |

## Manual recordings

With `manual-run.rush`, `space-validation.rush`, `real-01.rush` and
`real-02.rush`, run these eight additional checks after the default suite.
The filters exclude the live archives, clips and result cards.

```powershell
cargo test --release --locked -- --ignored --skip control::transfer_tests:: --skip control::phase55_tests:: --skip live_23_run_04_lossless_replay --skip live_28_training_results
```

The tests cover the jump spark over a platform, a two-sided gap, grapple
and pickup positions, false anchors among coins, obscured terrain in the
Rush wipe, HUD counters in the short clips and the result cards from the
two longer runs. The physics regression also refits
the model on both runs and checks the built-in coefficients and timing
allowances. See [Physics](PHYSICS.md#refit-and-validate) to repeat the fit.
The [decision regression](../tests/integration/decisions.rs) runs the
read-only CLI on both long recordings and checks the proposed key
transitions, suspension behavior, planning delays, multi-action routes
and landing evidence. The CLI reports controller p99 separately from
CUDA p99. It times the complete decision call on every observation.

| Clip | Frames | Player | Contact point | Frames with a gap | Frames with a laser |
| --- | ---: | ---: | ---: | ---: | ---: |
| `manual-run.rush` | 720 | 652 | 648 | 291 | 136 |
| `space-validation.rush` | 240 | 240 | 240 | 0 | 177 |
| `real-01.rush` | 5,912 | 5,116 | 5,075 | 1,902 | 1,090 |
| `real-02.rush` | 8,439 | 7,427 | 7,389 | 3,442 | 1,129 |

The CUDA detector found table or rabbit obstacles on 635 frames of run 1
and 528 of run 2. Chocolate appeared on 68 and 62 frames respectively.
Examples include the table at frame 1104 in run 1, the rabbit at frame
2736 in run 2 and the chocolate at frames 1398 and 3394 in run 1.
In run 2 the orange HP gauge reads 50% at frame 5372, 42% at frame
6000 and 37% at frame 6490. Frame 6730 shows 67% Rush instead.

These counts include transitions and result screens. They measure
coverage. Precision and recall require separate labels. During the Rush
transition in `manual-run.rush`, terrain is unknown on frames 572–622.
The player detector also loses the character during parts of the wipe.
A missed observation produces no detection or motion estimate for that object.

### Result cards

The first long run provided the score calibration frame (5,580). The
second provided an independent test (8,100). The reader returned 232,445
on 415 frames of the first run and 370,275 on 406 frames of the second.
Every other frame had a blank `total_score`. Both totals matched the visible
cards. In-game distance and gold can jump backwards, for example at
frames 2,589 and 1,551 of the first run. Treat these counters as provisional.

```powershell
cargo test --release --locked full_run_results -- --ignored
.\target\release\rush.exe replay recordings\real-02.rush --frame 8100
```

### Space events

The four-second `recordings/space-validation.rush` started on the first
Space press. It contains seven presses, six releases and 240 frames.
Space remained down at the end. Check the saved event sequence and
compare the recorded GPU results with a fresh replay.

```powershell
cargo test --release --locked manual_space_events -- --ignored
.\target\release\rush.exe replay recordings\space-validation.rush --verify
```

### Platform labels

The 12-second recording in `recordings/manual-run.rush` covers jumps,
grapples, gaps, shield effects, and the transition into Rush Mode. The
original kernel reproduced all 720 stored results. The revised kernel
intentionally changes 575 results, including small differences in span
or support. Skip `--verify` for this older recording. The CSV column
`match` compares against the original kernel. Use the separate regression
test below to check against human labels.

With the local recording present, run the labeled regression test and
inspect the exposed platform on the right in frame 395.

```powershell
cargo test --release --locked labeled_gameplay_frames -- --ignored
.\target\release\rush.exe replay recordings\manual-run.rush --frame 395
```

The test checks 15 hand-labeled frames with a horizontal tolerance of
three pixels and a vertical tolerance of two pixels. These are calibration
examples. Assess generalization on a separate run before using detections
to plan jumps.

## Phase 5.5 replays

The [Phase 5.5 tests](../tests/unit/control/phase55.rs) replay the original
archives and check controller decisions with the recorded focus flags.

```powershell
cargo test --release --locked --lib control::phase55_tests:: -- --ignored
```

The Phase 5.5 fixture uses the five `recordings/live-27/run-XX/`
directories with their original `frames.rush` and `frames.csv` files.
It checks the mixed healing pose, projectile above the chandelier, a
clipped hook, red HP, triple rabbits and the missed transfer windows.
Run it offline with the CUDA release build.

```powershell
cargo test --release --locked --lib phase55_live27_regressions -- --ignored
```

The live-28 checks use the three original runs and their focus logs.
The card test also needs `recordings/live-28/analysis/result.png` and
`result-before-start.png` in each of its `run-02` and `run-03` folders.
The tests cover all three scores, including the NEW RECORD banner,
and verify that a covered Restart label prevents automatic restart.
Run 2 holds Space through 3626–3628, releases at 3629 and proposes
the next transfer at 3647. The footage has no hook from this new shot.
The test checks release at 3652 and preserves the other runs' actions.

```powershell
cargo test --release --locked --lib phase55_live28 -- --ignored
cargo test --release --locked --test integration live_28_training_results -- --ignored
```

The live-29 fixture reads all five archives and their original focus logs.
It checks every action outside the recovery windows. In run 2 the shot
at 6775 must survive the healing flash, the high hook leaving the scan
area and a repeated settling frame. Runs 3 and 4 test two-tick advances.
Run 5 checks an earlier grapple, a jump over a measured table during a
blink and a swing through interrupted healing markers. Run it with
`cargo test --release --locked --lib phase55_live29 -- --ignored`.

Live-30 adds five more complete archives with their focus logs. Run
`cargo test --release --locked --lib phase55_live30 -- --ignored` to
check the healing holds, the reappearing runner at the edge of a gap,
the two high-speed misses and the complete 671,975 action sequence.

Live-31 uses all five archives and the original focus logs. Run
`cargo test --release --locked --lib phase55_live31 -- --ignored` to
check the gap transfers at 6683 and 11894, the Rush catch and exit in
run 2, and the first grapple through healing in run 4. The fixture
compares every other action with the recorded input decisions. A
different dispatch changes the trajectory, so replay can check when
the controller would fire but cannot verify a new catch or score.

For survival tests, record five live outcomes. Count HP depletion only
when the HP trace and final images rule out a fall. A zero reading alone
does not establish the cause. Count uncertain outcomes against the target.

Use the [diagnostic replay](PLAY.md#phase-55-replay-and-diagnostics)
to compare policies on a full run. Clip-only replays lack the approach
history. Check all available automated histories before live testing.

## Recording format

The CPU recording regression needs
`recordings/live-23/run-04/frames.rush` in either version 2 or version 3
and about 5 GB of temporary space.
It feeds all 10,603 frames through the archive worker, checks every
decoded RGBA byte and sample against the original, checks selected frames,
and removes the temporary archive on success. The original 13.38 GB
recording took 4.90 GB with version 3.

```powershell
cargo test --release --locked --lib live_23_run_04_lossless_replay -- --ignored --nocapture
```

## Transfer and hazard replays

The [replay helper](../tests/unit/control/transfer.rs) rebuilds the
approach to an event from annotations and reads the available frames
from the recording. See [healing](../tests/unit/control/transfer/healing.rs)
and [hazard cases](../tests/unit/control/transfer/hazards.rs).

```powershell
cargo test --release --locked --lib control::transfer_tests:: -- --ignored
```

### Live-10 through live-19

The first transfer regression uses `frames.csv`,
`objects.csv` and `damage-006502.rush` under `recordings/live-10/run-01/`.
The clip starts mid-swing, three frames before the transfer. The test
reconstructs the preceding controller state from the live observations
and runs CUDA on the 41 clip frames with their recorded timestamps and
focus state. Recorded actions serve only as a comparison. The clip alone
contains no manual Space samples.

The swing recovery test uses `frames.csv`, `objects.csv` and
`healing-005170.rush` under `recordings/live-12/run-01/`. It restores
the first 5,135 observations, reruns CUDA on the last 105 frames, and
checks the release and next shot. Neither fixture can predict whether
a different input would have caught the next chandelier.

The successful landing test uses `frames.csv`, `objects.csv` and
`healing-004202.rush` under `recordings/live-13/run-01/`. It compares
all 126 clip actions against the live decisions, including 18 holds using
the healing crosses, the planned release and the return to the platform.
The closing-window test also uses `damage-007001.rush` from that run.
It runs CUDA on frames 6966–7089, then checks the final gap using the
remaining logged boxes. The shots at 6993 and 7401 are predictions.

The high-speed obstacle test uses `frames.csv` and `objects.csv` from
`recordings/live-16/run-01/`. The shield absorbed the collision without
a sudden HP change, so there is no damage clip. The test compares all
actions before frame 6042, checks the new tap and tests six observations
around the predicted contact for floor support and hazards.

The later chandelier tests replay all frame and object rows from
`recordings/live-17/run-01/` and both attempts in `recordings/live-18/`.
They check the original actions up to each changed decision. Two cases
exercise a first grapple while the pose is hidden. The other checks a
transfer during a fast descent with two lamps visible. These logs cannot
show the outcome of an alternative input. The manual recording tests
also check two low catches and replay the saved ending clips.

The healing and damage tests use both attempts in `recordings/live-19/`.
They reconstruct the approach from `frames.csv` and `objects.csv`, then
run CUDA on `run-01/ending-001935.rush` and `run-02/ending-004628.rush`.
Check the gap jump at 2016, the grapple at 4698 and continued motion at
4746 while a laser is split around Ade.

### Live-21 through live-26

All three attempts in `recordings/live-21/` include a chocolate pickup
during a rotating descent. The regression uses the two CSVs per run and
`run-01/healing-004377.rush`, `run-02/healing-008505.rush` and
`run-03/healing-004256.rush`. It checks the entire approach, the
recovered pose and the proposed transfer. The old footage contains
no corresponding hook, so each hold must end without a retry.

The three attempts under `recordings/live-22/` need their CSVs and
`run-01/ending-003727.rush`, `run-02/ending-006510.rush` and
`run-03/ending-006662.rush`. The tests check the 37 px platform step,
two Rush entrances, the closing transfer at 6611 and the first shot
at 6745. The original player missed both shots. Replay verifies the
decisions but cannot show how the game would have responded.

The five attempts under `recordings/live-23/run-01/` through `run-05/`
use `frames.rush` and `frames.csv`. The regression decodes every image
with `Replay`, reruns CUDA, checks both timestamps and passes the original
focus flag to the controller. It checks the 310 confirmed catches,
including all Rush and closing transfers, the changed decisions in each
run, and the five stationary stops. The earlier analysis executable
predates the RUSH0003 archive format.

The live-24 test replays all 12,012 frames in `recordings/live-24/run-01/`.
It uses the focus flags from `frames.csv` and verifies the 114 original
attachments. At 11974 the healing crosses replace the last visible pose.
The test checks two holds, a release at 11976 and a new transfer at 11990.
The original frames contain no projectile from that shot, so the test
also checks that Space comes back up and there is no retry.

The live-25 run 3 test uses the annotations and `healing-004160.rush`.
The hook leaves before the pickup. The crosses rise with Ade's last
two visible poses above a gap that extends to the right edge. The test
checks the continued hold at 4167, release at 4175 and transfer at 4193.

The obstacle and laser regressions also use live-22 run 3
`damage-006499.rush`, live-25 run 4 `damage-006904.rush`, run 5
`healing-004960.rush` and the live-26 CSVs and clips. Check the four
triple-rabbit jumps, including live-22 at 6486 followed by a grapple at
6582 during a damage blink. In live-26,
verify rabbit jumps at 7824 and 7046 in runs 1 and 5. Run 2 should
transfer over the laser at 3767 and finish the later jump tap at 7739.
Run 3 should retain the swing across a duplicate and transfer at 7744.
In run 4, check that Space stays down at 5054, comes up at 5074 and
the controller proposes a transfer at 5088. The shielded landing in
run 5 should keep its original actions.
