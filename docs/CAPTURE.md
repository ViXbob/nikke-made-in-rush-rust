# Live capture and recording

[Build the CLI](../README.md#build-on-windows), open MADE IN RUSH in the
native Windows client and keep the game window visible. Run the commands
in PowerShell from the repository root.

Capture selects the largest visible top-level window owned by
`nikke.exe`. Restore the window if minimized. Restart capture after
resizing it. No whole-desktop capture is used.

## Preview detections

Start with the [five-second capture check](../README.md#check-live-capture).
If the platform edge has zero support, check that a platform is visible.
Use `--preview` to inspect the [detection overlay](REPLAY.md#read-the-overlay).

```powershell
.\target\release\rush.exe capture --seconds 30 --preview
```

The preview opens a separate window without taking focus from the game.
It reads back pixels and queues at most one frame for drawing. A slow
display skips updates. Capture without preview or recording reads back
only detections. Preview alone never reads Space.

## Save a screenshot

Use `snapshot` to save one original-resolution PNG for calibration.
[Replay](REPLAY.md) exports frames at the normalized analysis resolution.

```powershell
.\target\release\rush.exe snapshot recordings\native.png
```

Screenshots and recordings include anything visible in the game window,
including account information. Keep them under `recordings/`, which Git
ignores. Choose a new output filename each time.

## Check Space

Use the same Windows privileges for NIKKE and the recorder. Prefer
standard permissions for both when the game supports that. On this PC,
NIKKE runs as administrator. Only the administrator copy of the probe
received the press and release during a side-by-side test. If NIKKE is
elevated, run the built `rush.exe` from an administrator PowerShell in the
repository root for Space checks and recordings. Build and replay from a
standard terminal. The program never requests elevation itself.

```powershell
.\target\release\rush.exe check-space
```

Click inside NIKKE, then press and release **Space** when safe. The check
prints the hold duration and exits without opening capture or saving a
file. It waits up to three minutes. If the recorder detects the privilege
mismatch above, it stops immediately and explains how to proceed.

## Record manual play

At 960 × 740 and 60 FPS, budget up to 172 MB/s before compression.
Allow about 2.1 GB for 12 seconds or 31 GB for three minutes.
The [CPU recording worker](DEVELOPMENT.md#frame-timing-and-storage)
compresses frames losslessly using deltas and Zstandard. Actual size
depends on how much the image changes between frames.

```powershell
.\target\release\rush.exe capture --seconds 12 --record recordings\run01.rush --wait-for-space
```

1. Wait for the **Armed** message, then click inside NIKKE.
2. Press **Space** to start recording. The first frame includes this press.
3. Play normally. Keep the game active for the duration of the clip.

For a two-second countdown after activating NIKKE, use `--wait-for-focus`
in place of `--wait-for-space`. Both triggers time out after five minutes.
Omit both to start after CUDA warm-up. For a standard-permission recording
without keyboard access, use `--video-only` with the countdown or immediate
start. These clips lack the key timing needed for [calibration](PHYSICS.md#refit-and-validate).

### Record a full run

For a longer run, add `--stop-on-blur` and set a time limit. After the
first Space press, keep NIKKE active throughout play. Leave the results
visible for a few seconds, then switch away for five consecutive seconds
to finish the file early. Brief focus changes reset that countdown. The
time limit also applies if the game stops delivering frames.

```powershell
.\target\release\rush.exe capture --seconds 180 --record recordings\full-run.rush --wait-for-space --stop-on-blur
```

Wait for the recorder to finish writing. Check the saved frame count,
recording drops and Space transitions, then [verify the clip](REPLAY.md#inspect-a-recording)
in a standard terminal. A clip that ends while Space is held can have
one more press than release.
