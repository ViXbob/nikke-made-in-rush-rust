# Phase 4 · Basic automatic play

[Build on Windows](../README.md#build-on-windows) and run these commands
from the repository root. The controller targets the 960 × 740 analysis
layout at 60 FPS. It only handles movement during a run. Start the game,
enter the minigame and handle menus yourself.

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

## Replay results

The controller sees only current and earlier CUDA detections, timestamps
and whether NIKKE had focus. Space state and key transitions are excluded
from the policy. Once the trace is complete, the scorer pairs each
proposal with the closest unused manual press of the same kind within
100 ms. Releases are compared only for pairs with both release times.

| Manual clip | Frames | Jumps | First grapples | Transfers | Presses matched | Releases matched |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `real-01.rush` | 5,912 | 35 | 29 | 13 | 73 / 77 | 53 / 73 |
| `real-02.rush` | 8,439 | 47 | 40 | 24 | 107 / 111 | 86 / 107 |

The action columns count proposals. Of 234 recorded presses, the
[Phase 3 classifier](PHYSICS.md#results) identified 197 and left 37
unconfirmed. Of the 197, 180 matched a proposal. All 188 proposed
presses had releases. Ten holds ended when the player disappeared.
Release timing is less consistent than press timing.

For 21 jumps the controller saw a clear landing at takeoff. At the first
frame at or after predicted contact, all 21 showed floor under X = 287
and no detected laser there. The other jumps included longer routes
where a grapple may be needed. The controller waits for a moving hook
on three consecutive observations, holds through the swing and considers
a second chandelier on descent.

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
Space. Omit `--preview` to skip pixel readback and drawing.

The terminal prints decisions even in preview mode. During armed play,
`Takeoff` lines show the face and feet positions for the first 200 ms
after each jump command. Decreasing Y means the character is rising.
If play stops with `no-takeoff`, Windows accepted the press but the
controller saw no airborne pose within that interval.

The controller releases its key on missing player or terrain and waits
for fresh evidence. Focus loss, an unknown screen, a result card, a stale
capture, a failed takeoff or an emergency stop ends armed play. A watchdog
checks for missing frames even when the capture callback stops. The
freshness limit is 100 ms. A forced process kill can prevent cleanup.
