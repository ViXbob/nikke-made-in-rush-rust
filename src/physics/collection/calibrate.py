"""Offline pickup calibration. Run from the project root with Python and NumPy.

Only the labeller reads future frames or recorded controls. Features use the
scene at the press and the same rope geometry as physics/collection.rs.
"""
import argparse
import collections
import csv
import json
import math
from pathlib import Path

import numpy as np

ROOT = Path("recordings")
MANUAL = ROOT / "projectile-validation-221949"
KINDS = ("gold", "silver", "chocolate", "fragment", "shield", "magnet")


def rows(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def write(path, items):
    with path.open("x", newline="") as stream:
        writer = csv.DictWriter(stream, list(items[0]))
        writer.writeheader()
        writer.writerows(items)


def number(x):
    return int(x) if x else -1


def labelling_frames(run, folder):
    """Only observed unanchored post-swing casts can supply outcome labels."""
    if run.startswith("manual"):
        tag = "run-" + run[-2:]
        assert (folder / (tag + ".rush")).stat().st_size
        hud = rows(MANUAL / "manual" / (tag + ".csv"))
        trace = rows(MANUAL / "traces" / (run + ".csv"))
        assert len(hud) == len(trace)
        for h, t in zip(hud, trace):
            assert h["observed_us"] == t["obs"] and h["capture_us"] == t["cap"]
            h.update(face_y=t["face"], feet_y=t["feet"], speed=t["corrected"] or t["speed"],
                     step=t["step"], hook_x=t["hook_x"])
        shots = [int(s["frame"]) for s in rows(MANUAL / "shots.csv")
                 if s["run"] == run and s["kind"] == "Transfer"
                 and s["rush"] == "0" and not s["anchor"]]
        return hud, shots, MANUAL / "manual" / (tag + "-objects.csv")

    assert (folder / "frames.rush").stat().st_size
    with (folder / "frames.csv").open() as stream:
        shots = [i for i, s in enumerate(csv.DictReader(stream))
                 if s["action"] == "Collect" and s["key_down"] == "true"
                 and s["focused"] == "true" and s["rush"] == "false" and not s["anchor_x"]]
    if not shots:
        return [], shots, None
    hud = rows(folder / "frames.csv")
    learn = rows(folder / "learning.csv")
    assert len(learn) == len(hud)
    for h, t in zip(hud, learn):
        assert h["observed_us"] == t["observed_us"] and h["capture_us"] == t["capture_us"]
        h.update(speed=t["corrected_speed"] or h["speed_px_s"], step=t["progress"])
    return hud, shots, folder / "objects.csv"


def labels(run, folder):
    hud, shots, path = labelling_frames(run, folder)
    if not shots:
        return 0, []
    objects = collections.defaultdict(list)
    needed = {i for k in shots for i in range(k-1, k+24)}
    with path.open() as stream:
        reader = csv.reader(stream)
        next(reader)
        for row in reader:
            i = int(row[0])
            if i in needed and row[3] in (*KINDS, "player", "feet", "hook") and int(row[8]) > 0:
                assert row[1] == hud[i]["capture_us"]
                x, y, right, bottom = map(int, row[4:8])
                objects[i].append((row[3], row[2], (x+right)//2, (y+bottom)//2))
    data = []
    for k in shots:
        h = hud[k]
        face, feet = number(h["face_y"]), number(h["feet_y"])
        v = float(h["speed"] or 0)
        # A missing landmark is encoded as -1. Keep every measured
        # launch height, including those outside the historical fit.
        if face < 0 or feet <= 0 or not math.isfinite(v) or v <= 0:
            continue
        def horizontal(kind, y):
            xs = [(abs(cy-y), x) for name, _, x, cy in objects[k] if name == kind]
            return min(xs)[1] if xs else 287
        pose = horizontal("player", face) - horizontal("feet", feet)
        previous = {(kind, track) for kind, track, _, _ in objects[k-1]}
        # Measured world steps allow duplicate observations and skipped ticks.
        ticks, lag, future = 0, None, []
        for j in range(k+1, min(k+23, len(hud)-1)):
            r = hud[j]
            dt = (int(r["observed_us"]) - int(hud[j-1]["observed_us"])) / 1e6
            ticks += int(r["step"]) if r["step"] else round(dt*60)
            future.append((j, ticks))
            tip = next((cx for kind, _, cx, _ in objects[j] if kind == "hook"), number(r["hook_x"]))
            if lag is None and 345 <= tip <= 610 and ticks <= 6:
                response = ticks - round((tip-363)/38)
                if 1 <= response <= 3:
                    lag = response
        for kind, track, x, y in objects[k]:
            if kind not in KINDS or (kind, track) not in previous:
                continue
            arrival = (x-287)*60/v
            if not (7 <= arrival <= 26 and x <= 725 and y <= 460 and y+50 < feet+11*arrival):
                continue
            end = next((j for j, t in future if t >= min(12, arrival-2)), None)
            if end is None or end <= k+2:
                continue
            def survives(j):
                xp = x - v*(int(hud[j]["observed_us"])-int(h["observed_us"]))/1e6
                return any(obj == kind and (ident == track or
                           (abs(cy-y) < 10 and abs(cx-xp) < 20))
                           for obj, ident, cx, cy in objects[j])
            survived = any(survives(j) for j in range(end-1, end+2))
            field = dict(chocolate="hp_pct", fragment="fragments").get(kind, kind)
            if kind in ("shield", "magnet"):
                # The manual trace has no reliable activation indicator for these.
                if kind == "magnet" or "shield" not in h or h["shield"] == "true":
                    continue
                gain = any(r["shield"] == "true" for r in hud[k+1:end+2])
            else:
                before = number(h[field])
                after = max(number(r[field]) for r in hud[k+1:end+2])
                if min(before, after) < 0:
                    continue
                gain = after > before
            if not survived and not gain:
                continue  # Disappearance alone is ambiguous.
            data.append(dict(run=run, frame=k, kind=kind, x=x, y=y, speed=v, face=face,
                             pose=pose, lag=lag or 0, ticks=min(9, int(arrival-2)),
                             hit=int(not survived)))
    return len(shots), data


def extract(dest):
    sources = {f"manual-{i:02}": ROOT / "manual-for-calibration-20261220-221949"
               for i in range(1, 6)}
    for session in range(23, 55):
        if session in (43, 44):  # Quarantined in calibration/corpus.rs.
            continue
        folder = ROOT / f"live-{session}"
        for row in rows(folder / "runs.csv"):
            n = int(row["attempt"])
            if (session, n) == (54, 6) and row["stop_reason"] == "unknown-screen":
                continue  # Cleared before a game began.
            sources[f"live-{session}-{n:02}"] = folder / f"run-{n:02}"
    assert len(sources) == 110
    data, counts = [], []
    for run, folder in sources.items():
        presses, tracks = labels(run, folder)
        counts.append(dict(run=run, presses=presses, labelled=len(tracks)))
        data.extend(tracks)
    write(dest / "sources.csv", counts)
    write(dest / "tracks.csv", data)


def separation(r, lag, geometry=None):
    face, v = int(r["face"]), float(r["speed"])
    x, y = int(r["x"]), int(r["y"])
    if geometry is None:
        origin, delay, rise = ((-46, 14, 32) if face < 300 else
                               (-54, 16, 30) if face < 355 else (-60, 16, 25))
    else:
        origin, delay, rise = geometry(face)
    for t in range(lag, int(r["ticks"]) + 1):
        s = t-lag
        hand = face-18 + (10 + .08*(face-280))*t + .5*t*t
        dx = 38*(s+1)
        dy = face+origin+delay*(lag-1)-rise*s+.5*s*(s-1)-hand
        u, w = x-v*t/60-325, y-hand
        q = max(0, min(1, (u*dx + w*dy) / (dx*dx+dy*dy)))
        yield math.hypot(u-q*dx, w-q*dy), t


def design(data, geometry=None):
    # For each lag, fit the best reachable contact, never count a coin twice.
    x = np.empty((len(data), 3, 12))
    for i, r in enumerate(data):
        other = [(float(r["speed"])-800)/200, (int(r["face"])-300)/60, int(r["pose"])/40]
        other += [int(r["kind"] == name) for name in KINDS[1:]]
        for lag in range(1, 4):
            path = list(separation(r, lag, geometry))
            # Minimum clearance over the cast, before the last tick, and
            # through the first seven visible extension samples.
            full = min(d for d, t in path)
            before = min(d for d, t in path if t <= 8)
            outward = min(d for d, t in path if t-lag <= 6)
            x[i, lag-1] = [1, full/10, min(2, before/20), min(2, outward/20), *other]
    return x


def fit(x, y, w):
    # Penalized binomial likelihood. Pool rare prop offsets toward gold.
    w = w.ravel()
    z = x.reshape(-1,12)[w > 0]
    y = y.repeat(3)[w > 0]
    w = w[w > 0]
    penalty = np.diag([0] + [1]*6 + [8]*5)
    b = np.zeros(12)
    b[1] = -1
    for _ in range(40):
        p = 1/(1+np.exp(np.clip(-(z @ b), -60, 60)))
        grad = z.T @ ((y-p)*w) - penalty @ b
        hessian = z.T @ (z*(p*(1-p)*w)[:, None]) + penalty
        step = np.linalg.solve(hessian, grad)
        b += step * min(.7,1/max(1,np.abs(step).max()))
        if np.abs(step).max() < 1e-8:
            break
    assert b[1] < 0 and b[2] <= 0 and b[3] <= 0
    return b


def train(data, x, held):
    y = np.array([int(r["hit"]) for r in data])
    lag = np.array([int(r["lag"]) for r in data])
    included = np.array([r["run"] not in held for r in data])
    # Estimate responses per cast, never per coin. Unmeasured delays share
    # this prior. The controller supplies its own causal response mixture.
    casts = {(r["run"], r["frame"]): int(r["lag"]) for r in data
             if r["run"] not in held and int(r["lag"])}
    freq = np.bincount(list(casts.values()), minlength=4)[1:] + .5
    prior = freq / freq.sum()
    w = np.where((lag == 0)[:, None], prior, lag[:, None] == [1, 2, 3])
    return fit(x[included], y[included], w[included]), prior


def calibrate(data, x, held):
    # Delete whole runs to estimate uncertainty of the face-height slope.
    # Neither the central fit nor these inner fits may use the held run.
    b, prior = train(data, x, {held})
    runs = sorted({r["run"] for r in data if r["run"] != held})
    slopes = [train(data, x, {held, run})[0][5] / 60 for run in runs]
    error = float(np.std(slopes) * np.sqrt(len(slopes)-1))
    included = np.array([r["run"] != held for r in data])
    face = np.array([int(r["face"]) for r in data])
    low, high = int(face[included].min()), int(face[included].max())
    height = dict(low=low, high=high, slope_se=error)
    penalty = np.maximum(0, np.maximum(low - face, face - high)) * error
    sep = x[:, :, 1]*10
    old = np.where(sep < 15, .94, np.where(sep < 25, .36, 0.))
    new = 1/(1+np.exp(np.clip(penalty[:, None] - x @ b, -60, 60)))
    # Match the runtime support guard. Re-estimate it inside each fold.
    y = np.array([int(r["hit"]) for r in data])
    lag = np.array([int(r["lag"]) for r in data])
    measured = sep[np.arange(len(data)), np.where(lag > 0, lag, 2)-1]
    limit = math.ceil(measured[included & (y == 1)].max())
    new[sep >= limit] = 0.
    if held is None:
        print("upper support (pixels)", limit)
    return b, height, old @ prior, new @ prior


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--reuse", action="store_true", help="read existing tracks.csv")
    args = parser.parse_args()
    dest = args.directory
    if not args.reuse:
        dest.mkdir(parents=True, exist_ok=True)
        extract(dest)
    data = rows(dest / "tracks.csv")
    x = design(data)
    target = "live-54-05"
    predictions = []
    for run in sorted({r["run"] for r in data}):
        b, height, old, new = calibrate(data, x, run)
        if run == target:
            print("held", b.tolist())
            (dest / "held.json").write_text(json.dumps(b.tolist()))
            (dest / "held-height.json").write_text(json.dumps(height))
        for i, r in enumerate(data):
            if r["run"] == run:
                predictions.append(dict(**r, old=old[i], new=new[i]))
    write(dest / "predictions.csv", predictions)
    for cohort in ("manual", "live", target, ""):
        subset = [r for r in predictions if r["run"].startswith(cohort)]
        print(cohort or "all", len(subset), "Brier old/new",
              [float(np.mean([(r[m]-int(r["hit"]))**2 for r in subset])) for m in ("old", "new")])
    b, height, _, _ = calibrate(data, x, None)
    print("all", b.tolist())
    print("height", height)
    (dest / "all.json").write_text(json.dumps(b.tolist()))
    (dest / "all-height.json").write_text(json.dumps(height))


if __name__ == "__main__":
    main()
