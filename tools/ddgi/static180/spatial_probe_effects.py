"""Attribute a frozen camera-weight change to its contributing probe samples."""

import numpy as np

from history_cause import initialize
from probe_substitution import frozen, receiver_taps, selection
from ea_hold import WEIGHTS, gpu
from wake_convergence import atlas


def measure(checkpoint, native, index, coords, original, screen):
    y, x, group, blocks, _, refs = selection()
    initialize(checkpoint, native, False)
    data = receiver_taps(native, index, y, x)
    ids, slots = data["ids"], data["slots"]
    with gpu.renderer(73, native, taps=gpu.BASE / "receiver-geometry", validate=True) as render:
        taps = np.stack([render(index, 10 | ((16+i) << 4))[2][y, x, :3] for i in range(8)], axis=1).astype("f8")
    # Measure the per-pixel RGB material response to a known unit of irradiance.
    values = atlas(native, "r+")
    old = values[slots, :64, :3].copy()
    try:
        values[slots, :64, :3] = 0
        values.flush()
        black = frozen(native, index, y, x)
        values[slots, :64, :3] = .5**.2
        values.flush()
        scale = (frozen(native, index, y, x)-black) / (2*float(np.float16(.5**.2))**5)
    finally:
        values[slots, :64, :3] = old
        values.flush()
        del values
    header = np.fromfile(native / "state-1", "<f4", count=16).reshape(-1, 4)
    counts = header[3, :3].view("<u4")
    cell = np.clip((data["biased"]-header[1, :3])/header[2, :3], 0, counts-1)
    f = cell-np.minimum(cell.astype(int), counts-2)
    corner = (np.arange(8)[:, None] >> np.arange(3)) & 1
    axis = np.where(corner, f[:, None], 1-f[:, None])
    ratio = (np.maximum(.001, axis+axis*(1-axis)*(1-2*axis)) / np.maximum(.001, axis)).prod(2)
    w0 = data["weight"].astype("f8")
    w0 /= w0.sum(1)[:, None]
    w1 = w0*ratio
    w1 /= w1.sum(1)[:, None]
    a, b = ((w[:, :, None]*taps).sum(1) for w in (w0, w1))
    # Sum of (w1-w0) is zero. Centering each tap on the old mean attributes a
    # positive change to adding an above-average tap or downweighting a dim tap.
    per_tap = (2*scale[:, None]*(a+b)[:, None]*(w1-w0)[:, :, None]*(taps-a[:, None])) @ WEIGHTS
    expected = ((2*scale*(b**2-a**2)) @ WEIGHTS)
    np.testing.assert_allclose(per_tap.sum(1), expected, atol=1e-12)
    result = {}
    for j, (row, col) in enumerate(blocks):
        keep = group == j
        goal = refs[:, j].mean()
        reconstructed = [float(((black+2*scale*m**2) @ WEIGHTS)[keep].mean()) for m in (a, b)]
        block = (coords == (row, col)).all(1)
        observed = [original[block].item(), screen[block].item()]
        np.testing.assert_allclose(reconstructed, observed, rtol=.005)
        np.testing.assert_allclose(np.diff(reconstructed), np.diff(observed), rtol=.03, atol=1e-7)
        by_probe = []
        for slot in np.unique(ids[keep]):
            if slot < 0:
                continue
            match = ids[keep] == slot
            by_probe.append(dict(id=int(slot),
                original_weight=float((match*w0[keep]).sum(1).mean()),
                screen_weight=float((match*w1[keep]).sum(1).mean()),
                delta_over_cycles=float((match*per_tap[keep]).sum(1).mean()/goal)))
        result[f"{row},{col}"] = dict(observed_delta_over_cycles=(observed[1]-observed[0])/goal,
            reconstructed_delta_over_cycles=(reconstructed[1]-reconstructed[0])/goal,
            probes=sorted(by_probe, key=lambda p: -abs(p["delta_over_cycles"])))
    return result
