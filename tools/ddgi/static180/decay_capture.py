"""Validated captures and ordered-observation replay for the decay study."""

import hashlib
import json
import os
import subprocess
from pathlib import Path

import numpy as np

from boundary import checkpoints, read_hdr
from flicker_study import VIEWS
from frame_history import PROBES
from run import DEFAULT_FIXTURE, OUT, ROOT, digest, fixture_digest, write_json

BASE = OUT.parent / "decay"
NEVER = 2**32 - 1


def run_root():
    signature = dict(
        binary=digest(BASE / "capture.exe"),
        checkpoints=checkpoints(),
        fixture=fixture_digest(DEFAULT_FIXTURE),
        driver=digest(Path(__file__)),
    )
    key = hashlib.sha256(json.dumps(signature, sort_keys=True).encode()).hexdigest()[
        :12
    ]
    root = BASE / f"study-{key}"
    root.mkdir(exist_ok=True)
    write_json(root / "inputs.json", signature)
    return root


def capture(
    dest,
    view,
    seed,
    mode,
    start,
    end,
    frames,
    *,
    duration=NEVER,
    scope=0,
    off=NEVER,
    on=NEVER,
    oracle=False,
    indirect=False,
    trace=False,
):
    frames = sorted(set(frames))
    params = dict(
        start=start,
        end=end,
        frames=",".join(map(str, frames)),
        mode=mode,
        duration=duration,
        scope=scope,
        off=off,
        on=on,
        oracle=int(oracle),
        indirect=int(indirect),
        trace=int(trace),
    )
    signature = dict(view=view, seed=seed, params=params)
    dest.mkdir(exist_ok=True, parents=True)
    stamp = dest / "verified.json"
    if stamp.exists():
        record = json.loads(stamp.read_bytes())
        if record["input"] != signature or any(
            digest(dest / name) != sha for name, sha in record["files"].items()
        ):
            raise ValueError(f"capture or provenance changed: {dest}")
        return record
    print(f"GPU {dest.name} ({end-start} frames)", flush=True)
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [
                BASE / "capture.exe",
                DEFAULT_FIXTURE,
                view,
                str(seed),
                "16",
                "decay",
                dest,
                OUT / f"{view}-{seed}-checkpoint",
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            stdout=log,
            stderr=subprocess.STDOUT,
            env={
                **os.environ,
                "STATIC180_VALIDATE": "1",
                **{f"DECAY_{k.upper()}": str(v) for k, v in params.items()},
            },
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-3000:])
    timings = np.loadtxt(dest / "instrumented-gpu-ms.csv", delimiter=",", ndmin=2)
    np.testing.assert_array_equal(timings[:, 0], np.arange(start + 1, end + 1))
    if not np.isfinite(timings).all() or (timings[:, 1] <= 0).any():
        raise ValueError("invalid timestamps")
    counts = []
    files = ["instrumented-gpu-ms.csv"]
    for first in range(start, end, 180):
        last = min(end, first + 180)
        name = f"counts-{last-1}.bin"
        files.append(name)
        counts.extend(
            np.fromfile(dest / name, "<u4").reshape(180, 16)[: last - first, 9:]
        )
    counts = np.asarray(counts)
    if (counts[:, 2] > 16 * PROBES).any() or not counts[:, 2].any():
        raise ValueError("invalid fixed-budget static counts")
    for i in frames:
        read_hdr(dest, i)
        files.append(f"frame-{i}.hdr")
    if trace or scope or off < end:
        files.extend(f"status-{i}.bin" for i in range(start, end))
    if trace:
        files.extend(f"trace-{i}.bin" for i in range(start, end))
    record = dict(
        input=signature,
        files={n: digest(dest / n) for n in files},
        rays=counts.sum(axis=0, dtype=np.uint64).tolist(),
        instrumented_gpu_ms_median=float(np.median(timings[:, 1])),
    )
    write_json(stamp, record)
    return record


def replay(dest, view):
    start, end = 180, 184
    record = capture(dest, view, 73, 2, start, end, [], trace=True)
    checkpoint = np.fromfile(OUT / f"{view}-73-checkpoint/state-5", "<u4")
    base = 384 + 3 * PROBES
    bins = (
        checkpoint[base : base + 1106 * PROBES]
        .reshape(PROBES, 1106)[:, 74:330]
        .copy()
        .reshape(-1, 4)
    )
    old = bins[:, 1:].copy().view("<f4").astype(float)
    frame_history, sequential = old.copy(), old.copy()
    summaries = []
    for i in range(start, end):
        status = np.fromfile(dest / f"status-{i}.bin", "<u4")
        n = int(status[6])
        rows = np.fromfile(dest / f"trace-{i}.bin", "<u4").reshape(-1, 5)
        if not 0 < n <= len(rows):
            raise ValueError("ordered trace overflow or empty frame")
        rows = rows[:n]
        rows = rows[np.lexsort((rows[:, 1], rows[:, 0]))]
        ids, starts, counts = np.unique(
            rows[:, 0], return_index=True, return_counts=True
        )
        ordinal = rows[:, 1]
        np.testing.assert_array_equal(ordinal, np.arange(n) - np.repeat(starts, counts))
        x = rows[:, 2:].copy().view("<f4").astype(float)
        if not np.isfinite(x).all() or ids[-1] >= len(old):
            raise ValueError("invalid observation")
        # Use one common gain to isolate within-frame ordering. Strong gain makes the
        # difference measurable and exercises the same conversion as small gains.
        A = 0.5
        a = -np.expm1(np.log1p(-A) / counts)
        np.testing.assert_allclose((1 - a) ** counts, 1 - A, atol=1e-12)
        weights = np.repeat(a, counts) * np.repeat(1 - a, counts) ** (
            np.repeat(counts, counts) - 1 - ordinal
        )
        mean = np.add.reduceat(x, starts, axis=0) / counts[:, None]
        contribution = np.add.reduceat(x * weights[:, None], starts, axis=0)
        np.testing.assert_allclose(contribution[counts == 1], A * mean[counts == 1])
        # Independent recursive check on the most contended actual bin.
        j = int(counts.argmax())
        v = np.zeros(3)
        for sample in x[starts[j] : starts[j] + counts[j]]:
            v += a[j] * (sample - v)
        np.testing.assert_allclose(v, contribution[j], atol=1e-10)
        frame_history[ids] = (1 - A) * frame_history[ids] + A * mean
        sequential[ids] = (1 - A) * sequential[ids] + contribution
        summaries.append(
            dict(
                frame=i,
                observations=n,
                single=int((counts == 1).sum()),
                multiple=int((counts > 1).sum()),
                max_count=int(counts.max()),
                max_rgb_difference=float(abs(frame_history - sequential).max()),
            )
        )
    # Pilot measurements can include rays without a stored sample. For even
    # frames in this static capture the only light observations are static rays.
    counters = np.fromfile(dest / f"counts-{end-1}.bin", "<u4").reshape(180, 16)
    for s in summaries[::2]:
        row = counters[s["frame"] % 180]
        if row[12] or s["observations"] != row[11]:
            raise ValueError("trace does not account for all static observations")
    write_json(
        dest / "replay.json", dict(frames=summaries, gain=0.5, rays=record["rays"])
    )


if __name__ == "__main__":
    root = run_root()
    for view in VIEWS:
        replay(root / f"replay-{view}", view)
