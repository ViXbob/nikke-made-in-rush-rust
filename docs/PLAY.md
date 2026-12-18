# Phase 4 · Basic automatic play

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
- `gold-arc` includes arcs made from gold, silver, fragments, shields,
  magnets and chocolate. Any pickup can occupy the crest or a shoulder.
  A mixed arc also needs both outer slopes. Neighbors at the height of the
  peak suggest a coin grid and rule out the arc.
- `obstacle` is a jump over a red table or rabbit detected directly
  above the floor. Both arc and obstacle jumps require clear landing
  space. Lasers and obstacles block the landing even on continuous floor.

## Replay results

The controller sees only current and earlier CUDA detections, timestamps
and whether NIKKE had focus. Space state and key transitions are excluded
from the policy. Once the trace is complete, the scorer pairs each
proposal with the closest unused manual press of the same kind within
100 ms. Releases are compared only for pairs with both release times.

| Manual clip | Frames | Jumps | First grapples | Transfers | Presses matched | Releases matched |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `real-01.rush` | 5,912 | 37 | 29 | 13 | 75 / 79 | 56 / 75 |
| `real-02.rush` | 8,439 | 47 | 40 | 24 | 107 / 111 | 87 / 107 |

The action columns count proposals. Of 234 recorded presses, the
[Phase 3 classifier](PHYSICS.md#results) identified 197 and left 37
unconfirmed. Of the 197, 182 matched a proposal. All 190 proposed
presses had releases. Eight holds ended when the player disappeared.
Release timing is less consistent than press timing.

For 24 jumps the controller saw a clear landing at takeoff. At the first
frame at or after predicted contact, all 24 showed floor under X = 287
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
fell from 29.9 to 14.3 ms on run 1 and from 27.9 to 5.1 ms on run 2.
The counts within 100 ms stayed at 11 of 12 and 22 of 23 respectively.

For a long gap with an offscreen chandelier and a gold arc over the gap,
the controller waits until about 100 ms before the lip to shorten the
first shot. In run 2, frame 5758, the human jumped earlier. This costs
one jump match because the recorded character is already airborne when
the controller would jump. A unit test checks the later takeoff with a
grounded pose and the two recorded gap positions.

Both runs informed calibration and tuning. The recorded character
continues to follow the human player's actions. These checks cannot
measure the outcome of alternate inputs, attachment success or an
automatic score.

## Live results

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
| Recognize mixed arcs and small obstacles, retain motion through pose loss | **247,995** | 43 | 30 / 30 | 9 / 10 |

All 223 automatic presses in these runs had matching releases. The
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
Space. Omit both `--preview` and `--damage-clips` to skip pixel readback.

## Start from the event menu

`--start` requests one run with the current stats and tools. It clicks
the visible START buttons on the Chinese event title and **状态设置**
screens. You can also begin with **状态设置** already open. The buttons
have no mode label. **The score may count toward rankings.** For a
verified training restart, use the [result screen](#automatic-training-restart).

```powershell
.\target\release\rush.exe play --send-input --start --seconds 240
```

Each button requires five consecutive matches, foreground ownership
and an unobstructed click target. The player never changes the stats or
clicks another menu after the lower START. It waits up to 12 seconds
for a fresh grounded run. F12 or loss of focus stops the session.
`--start` cannot be combined with `--restart` or `--runs`.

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

Add `--runs 3` for up to three training runs. The time limit applies to
each attempt. At the end of a run the controller releases input and waits
up to six seconds for a stable result. It ends the session at **200,000**
points, on an unverified result, or if the card changes before the next
click. Press **F12** or switch away from NIKKE to stop all attempts.

Automatic starts from an open training card worked in live testing.
Consecutive attempts under one launch remain unverified. One follow-up
start lost focus and another timed out. The controller now requires a
stable result for two seconds before starting another attempt.

## Per-frame annotations

`play --send-input` saves CSV files automatically under
`recordings/play-<time>-<process>/`. The terminal prints the path.
Choose a new directory with `--data DIR` or disable this export with
`--no-data`. Read-only play collects data only with `--data` or
`--damage-clips`.
The following command observes the NIKKE window without sending input.

```powershell
.\target\release\rush.exe play --seconds 30 --data recordings\observe-01
```

Each attempt has its own `run-01`, `run-02` or `run-03` folder. Join
`frames.csv` to `objects.csv` by `frame` within a single attempt. Use a
left join to retain frames with zero detections. The CSV files contain
automatic detector estimates. They do not contain images or manual
keystrokes.

| File | Contents |
| --- | --- |
| `run-01/frames.csv` | One row per controller observation, including startup, missing detections and the last decision. |
| `run-01/objects.csv` | One row for each detected object, with type, track ID, box, confidence and velocity. |
| `runs.csv` | Stop reason and final key state after cleanup. A verified training score appears only after a stable result. |

The object schema matches [replay detections](REPLAY.md#object-data).
Positions use the 960 × 740 image, including margins. `player` marks
Ade's face and `feet` marks her feet. Coins are individual `gold` and
`silver` boxes. Other detections include `floor`, `gap`, `laser`,
`anchor`, `hook`, `fragment`, `shield`, `bubble` and `magnet`.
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
  is 1 on the title, 2 on status settings and 0 otherwise. `click`
  identifies a successfully dispatched button. Use `verified_score` in
  `runs.csv` for the outcome. The separate result check happens after
  play ends.

A worker writes the files on a separate thread. If the disk fails or the
queue fills, the player stops and reports an incomplete export. The
queue holds 240 observations for CSVs alone or 60 with damage clips.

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

Add `--damage-clips` to any play command to save short, lossless
recordings of the normalized NIKKE window. This enables annotations
and conflicts with `--no-data`. The clips remain local and may contain
account information. For a single automatic training attempt, use

```powershell
.\target\release\rush.exe play --send-input --restart --damage-clips --seconds 240
```

After two HP readings within one percentage point, a drop of at least
five points saves up to 600 ms before the drop and 1.5 seconds after it.
Another drop during a clip extends the same file. The worker records
the first 12 drops per attempt. At 60 FPS one complete isolated event
can use about 360 MB before compression. Focus loss, a break in gameplay,
or a capture gap over 100 ms closes the current clip and clears history.

`clips.csv` lists one row per drop. `start_frame`, `end_frame` and
`hit_frame` index `frames.csv` and include both endpoints. Use
`hit_in_clip` as the zero-based index for `replay --frame`. If there
were no drops, the index contains only the header.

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

## Reading the live log

The terminal prints decisions even in preview mode. During armed play,
`Takeoff` lines show the face and feet positions for the first 200 ms
after each jump command. Decreasing Y means the character is rising.
If play stops with `no-takeoff`, Windows accepted the press but the
controller saw no airborne pose within that interval.

`Rope` lines show the face, anchor, flying hook, scroll speed and gauges
until the attachment is confirmed or the key is released. A missing pose
blocks every new press. During an existing hold, `tracking-hook` means
three fresh frames still show a latched hook moving left. This can sustain
the hold for at most 350 ms from latch confirmation and never beyond the
planned release. Losing the hook as well as the player releases the key.
During damage flashes, fresh terrain and pickups can still supply scroll
measurements. Ground jumps require three consecutive supported poses
after the player reappears.

Missing terrain releases the key. Focus loss, an unknown screen, a result
card, a stale capture, a failed takeoff or an emergency stop ends armed play. A watchdog
checks for missing frames even when the capture callback stops. The
freshness limit is 100 ms. A forced process kill can prevent cleanup.
