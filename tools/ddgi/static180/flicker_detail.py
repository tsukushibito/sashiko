"""Trace the receiver's strongest observed lighting changes to individual probe bins."""

import json
import sys
from functools import cache

import numpy as np

from flicker_receiver import RECEIVER
from flicker_study import BASE, OUT, Y, hdr, masks, means, replay, write_json

PROBES = 11968


def json_at(path):
    return json.loads(path.read_bytes())


def taps(view):
    events = {
        key: event
        for key, event in json_at(BASE / f"{view}-cross.json").items()
        if event["reproduced"]
    }
    if not events:
        write_json(BASE / f"{view}-single.json", {})
        return
    indices = sorted({e[k] for e in events.values() for k in ("first", "second")})
    dest = BASE / f"{view}-taps"
    jobs = [
        (i, i, 0, 0, PROBES, code)
        for i in indices
        for code in [*range(8), *range(16, 24)]
    ]
    replay(view, dest, jobs, RECEIVER)
    regions = masks(view)
    jobs = []
    for key, e in events.items():
        name = key.split("-")[0]
        mask = regions[name]
        # The receiver emits logical probe IDs. In this stationary single grid the ring is zero.
        for i in (e["first"], e["second"]):
            u = np.fromfile(BASE / view / f"uniform-{i}.bin", "<u4")
            assert u[3] == 1 and np.all(u[156:159] == 0)
        score = np.zeros(PROBES)
        totals = np.zeros((2, mask.sum()))
        for c in range(8):
            for endpoint, sgn in [("first", -1), ("second", 1)]:
                n = 180 + 16 * indices.index(e[endpoint]) + c
                info = hdr(dest, n)[mask].astype(float)
                ids = (info[:, 0] + 256 * info[:, 1]).astype(int)
                w = info[:, 2]
                valid = (ids >= 0) & (ids < PROBES) & (w > 0)
                totals[int(sgn == 1)] += np.where(valid, w, 0)
                light = hdr(dest, n + 8)[mask].astype(float) @ Y
                score += sgn * np.bincount(
                    ids[valid], weights=(w * light)[valid], minlength=PROBES
                )
        coverage = (abs(totals - 1) < 0.005).mean(axis=1)
        if min(coverage) < 0.95:
            raise ValueError(f"{key}: receiver coverage {coverage}")
        candidates = np.argsort(np.sign(e["delta"]) * score)[-4:][::-1].tolist()
        e["candidates"] = candidates
        e["coverage"] = coverage.tolist()
        jobs.extend((e["first"], e["second"], 1, p, p + 1) for p in candidates)
    dest = BASE / f"{view}-single"
    replay(view, dest, jobs)
    for j, (key, e) in enumerate(events.items()):
        name = key.split("-")[0]
        scores = [
            means(hdr(dest, 180 + 4 * j + i), {name: regions[name]})[name]
            - e["levels"][0]
            for i in range(4)
        ]
        idx = int(np.argmax(np.sign(e["delta"]) * np.array(scores)))
        e.update(
            probe=e["candidates"][idx], single_delta=scores[idx], single_deltas=scores
        )
    write_json(BASE / f"{view}-single.json", events)


def decode(uv):
    x, y = uv
    z = 1 - abs(x) - abs(y)
    if z < 0:
        x, y = (1 - abs(y)) * (1 if x >= 0 else -1), (1 - abs(x)) * (
            1 if y >= 0 else -1
        )
    v = np.array([x, y, z])
    return v / np.linalg.norm(v)


@cache
def integration():
    def area(a, b, c):
        return 2 * np.arctan2(abs(a @ np.cross(b, c)), 1 + a @ b + b @ c + c @ a)

    directions, omega = [], []
    for i in range(64):
        uv = np.array([i % 8, i // 8]) * 0.25 - 1
        a, b, c, d = [
            decode(uv + offset)
            for offset in ([0, 0], [0.25, 0], [0.25, 0.25], [0, 0.25])
        ]
        omega.append(
            area(a, b, d) + area(b, c, d)
            if uv.prod() >= 0
            else area(a, b, c) + area(a, c, d)
        )
        directions.append(decode(uv + 0.125))
    normals = np.array(
        [decode((np.array([i % 6, i // 6]) + 0.5) / 3 - 1) for i in range(36)]
    )
    assert abs(sum(omega) - 4 * np.pi) < 1e-6
    return np.maximum(normals @ np.array(directions).T, 0) * omega


def tile(rgb, counts):
    kernel = integration() * (counts > 0)
    result = (
        np.maximum(
            0, (kernel @ rgb) / np.maximum(2 * kernel.sum(axis=1)[:, None], 1e-12)
        )
        ** 0.2
    )
    a = np.ones((8, 8, 4), "<f4")
    a[1:-1, 1:-1, :3] = result.reshape(6, 6, 3)
    a[0, 1:-1] = a[1, -2:0:-1]
    a[-1, 1:-1] = a[-2, -2:0:-1]
    a[1:-1, 0] = a[-2:0:-1, 1]
    a[1:-1, -1] = a[-2:0:-1, -2]
    for y in (0, 7):
        for x in (0, 7):
            a[y, x] = a[6 if y == 0 else 1, 6 if x == 0 else 1]
    return a


def snapshots(view, events):
    ids = sorted({e["probe"] for e in events.values()})
    raw = np.fromfile(OUT / f"{view}-73-checkpoint/state-5", "<u4")
    rec = raw[384 + 3 * PROBES : 384 + (3 + 1106) * PROBES].reshape(PROBES, 1106)
    cache0 = rec[ids, 74:330].reshape(len(ids), 64, 4)
    counts = cache0[:, :, 0].copy()
    rgb = cache0[:, :, 1:].copy().view("<f4").astype(float)
    frames, records = {}, {}
    required = {e[k] for e in events.values() for k in ("first", "second")}
    for i in range(180, max(required) + 1):
        logs = np.fromfile(BASE / view / f"observations-{i}.bin", "<u4").reshape(-1, 9)
        active = np.flatnonzero((logs[:, 0] == i + 1) & np.isin(logs[:, 1] // 64, ids))
        records[i] = {}
        for j, p in enumerate(ids):
            take = active[logs[active, 1] // 64 == p]
            data = logs[take]
            bins = (data[:, 1] % 64).astype(int)
            old = data[:, 3:6].copy().view("<f4").astype(float)
            new = data[:, 6:9].copy().view("<f4").astype(float)
            diff = (new - old) / (data[:, 2:3] + 1)
            np.add.at(rgb[j], bins, diff)
            np.maximum.at(counts[j], bins, np.minimum(data[:, 2] + 1, 63))
            records[i][p] = (bins, data[:, 2], old, new, diff, take)
        if i in required:
            frames[i] = {
                p: (rgb[j].copy(), counts[j].copy()) for j, p in enumerate(ids)
            }
    return frames, records


def bins(view):
    events = json_at(BASE / f"{view}-single.json")
    if not events:
        write_json(BASE / f"{view}-detail.json", {})
        return
    frames, records = snapshots(view, events)
    dest = BASE / f"{view}-bins"
    dest.mkdir(exist_ok=True)
    jobs = []
    slices = {}
    for key, e in events.items():
        p, a, b = e["probe"], e["first"], e["second"]
        before, prior = frames[a][p]
        after, counts = frames[b][p]
        for idx, rgb, n in [(a, before, prior), (b, after, counts)]:
            ref = np.memmap(
                BASE / view / f"atlas-{idx}.bin",
                "<f4",
                mode="r",
                offset=p * 321 * 16,
                shape=(8, 8, 4),
            )
            np.testing.assert_allclose(
                tile(rgb, n)[:, :, :3], ref[:, :, :3], atol=0.001, rtol=0.003
            )
        start = len(jobs)
        # Test every changed directional bin in isolation through the original receiver.
        for k in np.flatnonzero(np.any(before != after, axis=1) | (prior != counts)):
            light = before.copy()
            n = prior.copy()
            light[k] = after[k]
            n[k] = counts[k]
            tile(light, n).tofile(dest / f"tile-{180+len(jobs)}.bin")
            jobs.append((a, a, 0, p, p + 1))
        slices[key] = (
            start,
            len(jobs),
            np.flatnonzero(np.any(before != after, axis=1) | (prior != counts)),
        )
    replay(view, dest, jobs)
    regions = masks(view)
    for key, e in events.items():
        start, end, changed = slices[key]
        name = key.split("-")[0]
        scores = [
            means(hdr(dest, 180 + j), {name: regions[name]})[name] - e["levels"][0]
            for j in range(start, end)
        ]
        idx = int(np.argmax(np.sign(e["delta"]) * np.array(scores)))
        k = int(changed[idx])
        p = e["probe"]
        a, b = e["first"], e["second"]
        rows = []
        for i in range(a + 1, b + 1):
            bins0, n, old, new, diff, slots = records[i][p]
            for j in np.flatnonzero(bins0 == k):
                rows.append(
                    dict(
                        frame=i,
                        count=int(n[j]),
                        prior=old[j].tolist(),
                        sample=new[j].tolist(),
                        change=float(diff[j] @ Y),
                        slot=int(slots[j]),
                        pilot=bool(slots[j] >= 16 * PROBES),
                    )
                )
        largest = max(rows, key=lambda r: np.sign(e["delta"]) * r["change"])
        e.update(
            bin=k,
            bin_delta=scores[idx],
            all_bin_deltas=dict(zip(map(str, changed), scores)),
            before_rgb=frames[a][p][0][k].tolist(),
            after_rgb=frames[b][p][0][k].tolist(),
            count_before=int(frames[a][p][1][k]),
            hits=len(rows),
            pilot_hits=sum(r["pilot"] for r in rows),
            hits_on_brightest_frame=sum(r["frame"] == largest["frame"] for r in rows),
            largest=largest,
            observations=rows,
        )
    write_json(BASE / f"{view}-detail.json", events)


if __name__ == "__main__":
    stage, view = sys.argv[1:]
    {"taps": taps, "bins": bins}[stage](view)
