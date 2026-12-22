"""Build the optional collection motion tables from recorded observations.

Run after calibrate.py and the height_history replay. Never use post-press
face innovations as labels for the unpressed continuation.
"""
import argparse
import collections
import json
from pathlib import Path

import numpy as np
import calibrate as cal


def tips(sources):
    result = []
    for entry in sources:
        run = entry["run"]
        if not int(entry["presses"]):
            continue
        directory = (cal.ROOT / "manual-for-calibration-20261220-221949"
                     if run.startswith("manual") else cal.ROOT / run[:7] / ("run-" + run[-2:]))
        hud, presses, path = cal.labelling_frames(run, directory)
        assert len(presses) == int(entry["presses"])
        slots = collections.defaultdict(list)
        for r in cal.rows(path):
            if r["kind"] == "hook":
                slots[int(r["frame"])].append(((int(r["left"]) + int(r["right"])) // 2,
                                               (int(r["top"]) + int(r["bottom"])) // 2))
        for k in presses:
            if not hud[k]["face_y"]:
                continue
            face = int(hud[k]["face_y"])
            world = 0
            for j in range(k+1, min(k+13, len(hud))):
                step = hud[j]["step"]
                if not step:
                    break
                world += int(step)
                if world > 9:
                    break
                if not int(step):
                    continue
                for x, y in slots[j]:
                    slot = round((x-363)/38)
                    lag = world-slot
                    if 1 <= lag <= 3 and slot >= 0 and abs(x-363-38*slot) <= 5:
                        result.append(dict(run=run, frame=k, face=face, slot=slot,
                                           lag=lag, delta=y-face))
    return result


def robust(x, y, scale, ridge=0.):
    penalty = np.eye(x.shape[1]) * ridge
    penalty[0, 0] = 0
    b = np.linalg.lstsq(x, y, rcond=None)[0]
    for _ in range(30):
        w = 1 / np.maximum(1, np.abs(y - x @ b)/scale)
        b = np.linalg.solve(x.T @ (x*w[:, None]) + penalty, x.T @ (w*y))
    return b


KNOTS = np.arange(250, 401, 30)


def basis(f, d, s):
    u = (np.clip(f, KNOTS[0], KNOTS[-1])-300)/60
    cols = [np.interp(f, KNOTS, v) for v in np.eye(len(KNOTS))]
    return np.column_stack([*cols, d, d*u, s, s*u])


def geometry(beta):
    def launch(face):
        u = (min(400, max(250, face))-300)/60
        return (np.interp(face, KNOTS, beta[:6]), beta[6]+u*beta[7], -beta[8]-u*beta[9])
    return launch


def error(delta):
    return dict(n=len(delta), mae=float(np.abs(delta).mean()),
                median=float(np.median(abs(delta))), p90=float(np.quantile(abs(delta), .9)))


def fit_geometry(samples, data, dest):
    f, d, s, y = np.array([[int(r[name]) for name in ("face", "lag", "slot", "delta")]
                           for r in samples]).T
    d -= 1
    y = y - .5*s*(s-1)
    x = basis(f, d, s)
    old = (np.where(f < 300, -46, np.where(f < 355, -54, -60)) +
           d*np.where(f < 300, 14, 16) - s*np.where(f < 300, 32, np.where(f < 355, 30, 25)))
    # Freeze the geometry before live-54. Refit within every validation
    # split so an item's own run cannot select its new tip geometry.
    training = np.array([not r["run"].startswith("live-54-") for r in samples])
    def coefficients(held):
        sel = training & np.array([r["run"] != held for r in samples])
        return robust(x[sel], y[sel], 1.)
    beta = coefficients(None)
    print("tip coefficients", beta.tolist())
    for tag, mask in [("training", training), ("live-54", ~training)]:
        print(tag, "tip old", error((y-old)[mask]), "new", error((y-x@beta)[mask]))
    before = cal.design(data)
    after = cal.design(data, geometry(beta))
    runs = sorted({r["run"] for r in data})
    predictions = []
    for key in runs + [None]:
        design = (after if key is None or key.startswith("live-54-") else
                  cal.design(data, geometry(coefficients(key))))
        b, h, _, new = cal.calibrate(data, design, key)
        if key is None or key == "live-54-05":
            tag = "all" if key is None else "held"
            out = dict(tip=beta.tolist(), conditional=b.tolist(), height=h)
            (dest / (tag + ".json")).write_text(json.dumps(out, indent=2))
            if key is None:
                break
        prior = cal.calibrate(data, before, key)[-1]
        for i, r in enumerate(data):
            if r["run"] == key:
                predictions.append(dict(**r, old=prior[i], new=new[i]))
    cal.write(dest / "pickup-check.csv", predictions)
    for group in ["manual", "live", "live-54", ""]:
        subset = [r for r in predictions if r["run"].startswith(group)]
        print(group or "all",len(subset),"Brier",
              [float(np.mean([(r[k]-int(r["hit"]))**2 for r in subset])) for k in ("old","new")])

def fit_pose(folder, dest):
    files = sorted(folder.glob("*.csv"))
    assert len(files) == 105
    samples = [(int(p.stem[:2]), k, *[float(v) for v in r.values()])
               for k,p in enumerate(files) for r in cal.rows(p)]
    (session, run, frame, step, face, drop, pose, feet,
     margin, curve, actual) = np.array(samples).T
    # Train on live-23..42. Use separate runs to discretize the residual
    # distribution, then evaluate on all the subsequent live games.
    train = session <= 42
    calibration = (session >= 45) & (session <= 49)
    test = session >= 50
    f = (face-280)/60
    v = np.minimum(drop, 30)/10
    h = (feet-face-32)/10
    s = pose/40
    m = (margin-.2)/.1
    z = (curve-face)/step/10
    features = np.column_stack([np.ones_like(f), f, v, h, s, m, z, f*f, f*s, f*v, f*m, m*v])
    delta = actual-face
    prediction = curve.copy()
    center = []
    residual = []
    states = {}
    for i in range(1,17):
        select = step == i
        sample = train & select
        beta = robust(features[sample], delta[sample], 3., 5.)
        center.append(beta)
        prediction[select] = face[select]+features[select]@beta
        errors = actual-prediction
        ids = np.flatnonzero(select & calibration)
        groups = np.array_split(ids[np.argsort(errors[ids])], 3)
        residual.append([float(np.mean(errors[group])) for group in groups])
        for label, group in enumerate(groups):
            for j in group:
                states[run[j],frame[j],i] = label
    # Direct transitions between observed residual thirds for one step,
    # skipped observations, and the four-tick pose recovery path.
    matrices = []
    for jump in range(1,5):
        counts = np.full((3,3),.5)
        for (r,k,i), state in states.items():
            nxt = states.get((r,k,i+jump))
            if nxt is not None:
                counts[state,nxt] += 1
        matrices.append(counts / counts.sum(axis=1)[:,None])
    print("coast counts",int(train.sum()),int(calibration.sum()),int(test.sum()))
    for lead in (0,1,2,4,8,16):
        ix = test & ((step == lead) if lead else (step <= 16))
        mean = prediction[ix] + np.array(residual).mean(axis=1)[step[ix].astype(int)-1]
        print("lead",lead, "old",error(actual[ix]-curve[ix]),"new",error(actual[ix]-mean))

    def row(values):
        return "["+", ".join(f"{v:.10f}" for v in values)+"]"
    def table(name, values):
        return ("#[rustfmt::skip]\npub(super) const "+name+
                f": [[f64; {len(values[0])}]; {len(values)}] = [\n"+
                "".join("    "+row(x)+",\n" for x in values)+"];\n")
    txt = "//! Generated by trajectory.py from pre-live-50 unpressed coasts.\n"
    txt += table("MOTION",center) + table("RESIDUAL",residual)
    txt += "#[rustfmt::skip]\npub(super) const TRANSITION: [[[f64; 3]; 3]; 4] = [\n"
    txt += "".join("    ["+", ".join(row(r) for r in rows)+"],\n" for rows in matrices)
    (dest / "coast_fit.rs").write_text(txt+"];\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="calibrate.py output")
    parser.add_argument("poses", type=Path, help="height_history paired/pose directory")
    parser.add_argument("dest", type=Path, help="fresh calibration directory")
    args = parser.parse_args()
    args.dest.mkdir(parents=True)
    fit_pose(args.poses, args.dest)
    training = tips(cal.rows(args.source / "sources.csv"))
    cal.write(args.dest / "tips.csv", training)
    fit_geometry(training, cal.rows(args.source / "tracks.csv"), args.dest)
