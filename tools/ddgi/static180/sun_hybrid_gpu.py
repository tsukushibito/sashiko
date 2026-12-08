"""Synchronous experiment IPC. Consume completed frames directly from the GPU runner."""

from contextlib import contextmanager
from pathlib import Path
import os
import struct
import subprocess

import numpy as np

from run import DEFAULT_FIXTURE, ROOT, SHAPE

BASE = ROOT / "task-runs/sashiko-ygej/sun-hybrid"
PROBES = 34 * 16 * 22
FULL = np.full(PROBES, 224, dtype="u1")


@contextmanager
def renderer(seed, initial=None, save=None, taps=False, validate=False, *, executable=None):
    folder = BASE / "receiver" if taps else BASE
    if isinstance(taps, Path):
        folder = taps
    env = os.environ.copy()
    if validate:
        env["STATIC180_VALIDATE"] = "1"
    command = [
        executable or folder / "capture.exe",
        DEFAULT_FIXTURE,
        str(seed),
        initial or "-",
        save or "-",
    ]
    with subprocess.Popen(
        command,
        cwd=folder if taps else ROOT,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as proc:

        def read(n):
            data = proc.stdout.read(n)
            if len(data) != n:
                raise RuntimeError(
                    f"short GPU packet ({len(data)}/{n}), exit {proc.poll()}"
                )
            return data

        def frame(index, flags, quota=FULL, *, history_sink=None, history_records=5):
            if history_sink is not None:
                flags |= 1024  # Audit executables append the directional history.
            proc.stdin.write(struct.pack("<II", index, flags) + quota.tobytes())
            proc.stdin.flush()
            number, seconds = struct.unpack("<Id", read(12))
            if number != index or not np.isfinite(seconds):
                raise ValueError("invalid frame acknowledgement")
            counts = np.frombuffer(read(PROBES * 32), "<u4").reshape(PROBES, 8)
            image = None
            if flags & 2:
                image = np.frombuffer(read(np.prod(SHAPE) * 8), "<f2").reshape(
                    *SHAPE, 4
                )
                if not np.isfinite(image).all():
                    raise ValueError("non-finite receiver output")
            if history_sink is not None:
                payload = read(PROBES * 36 * history_records * 16)
                history_sink(np.frombuffer(payload, "<f4").reshape(PROBES, 36, history_records, 4))
            return counts, seconds * 1000, image

        try:
            yield frame
        finally:
            proc.stdin.close()
            proc.stdout.close()
        if proc.wait():
            raise RuntimeError("GPU runner failed during shutdown")


def quotas(valid, weight, requested, wall, phase):
    ids = np.flatnonzero(valid)
    total = int(np.clip(requested, len(ids), 224 * len(ids)))
    # Reserve half for equal coverage. Redistribute saturated quotas before rounding.
    extra = weight[ids].astype("f8") if wall else np.ones(len(ids))
    share = np.full(len(ids), max(1.0, 0.5 * total / len(ids)))
    left = total - share.sum()
    while left > 1e-6:
        live = share < 224
        w = extra[live]
        if w.sum() == 0:
            w = np.ones(w.size)
        share[live] += np.minimum(224 - share[live], left * w / w.sum())
        left = total - share.sum()
    # Systematic rounding in cyclic probe order gives each equal fractional share a turn.
    start = phase % len(ids)
    order = np.roll(np.arange(len(ids)), -start)
    exact = np.r_[0.0, np.cumsum(share[order])]
    rounded = np.diff(np.floor(exact + 0.5)).astype(int)
    quota = np.zeros(PROBES, "u1")
    quota[ids[order]] = rounded
    if quota.sum() != total or not np.all((quota[ids] >= 1) & (quota[ids] <= 224)):
        raise ValueError("invalid probe allocation")
    return quota
