"""Equal-length observation windows placed independently of the wake detector."""

import hashlib

import numpy as np

from ea_hold import WEIGHTS, gpu


def matched_windows(initial, exe, quotas, first, valid, events, expected_hashes):
    # Select one circular interval of *accepted observations* per direction per
    # repeat. Window placement uses only the count, length and diagnostic seed.
    total = events.all_n
    held = (events.prev[:, 3, 0] == 64) & events.locked_once
    size = np.where(held, events.n, 0)
    assert np.all(size <= total) and np.all(size[held] > 0)
    modulus = np.maximum(total, 1)
    starts = np.random.default_rng(73).integers(modulus, size=(4, len(size)))
    sums = np.zeros((*starts.shape, 3))
    raw = np.zeros(starts.shape)
    used = np.zeros(starts.shape, int)
    ordinal = np.zeros_like(total)
    previous = None
    with gpu.renderer(73, initial, executable=exe, validate=True) as render:
        for off, phase in ((True, "dark"), (False, "on")):
            signature = hashlib.sha256()
            for i, quota in enumerate(quotas[phase]):
                index = first + i + (0 if off else 600)
                def receive(buffer):
                    nonlocal previous
                    state = buffer[valid].reshape(-1, 5, 4)
                    recent = state[:, 1, :3]
                    if not off:
                        updated = state[:, 3, 3] == index + 1
                        limited = previous + (recent - previous) / .08
                        for j, start in enumerate(starts):
                            keep = updated & ((ordinal - start) % modulus < size)
                            sums[j, keep] += limited[keep]
                            raw[j, keep] += state[keep, 4, 3]
                            used[j] += keep
                        ordinal[:] += updated
                    previous = recent.copy()
                counts, _, _ = render(index, int(off), quota,
                                      history_sink=receive if not off or i == 599 else None)
                signature.update(counts[:, :7].tobytes())
            if signature.hexdigest() != expected_hashes[phase]:
                raise ValueError("different ray counts during matched-window replay")
    np.testing.assert_array_equal(ordinal, total)
    np.testing.assert_array_equal(previous, events.prev[:, 1, :3])
    np.testing.assert_array_equal(used, np.broadcast_to(size, used.shape))
    return sums / np.maximum(size[:, None], 1), raw / np.maximum(size, 1)


def direction_errors(events, windows, raw_windows):
    held = (events.prev[:, 3, 0] == 64) & events.locked_once
    target = events.goal[held]
    def score(x):
        diff = x - target
        return dict(signed_error=float(diff.mean()), mae=float(abs(diff).mean()))
    def compare(rgb, raw):
        return dict(limited=score(rgb[held] @ WEIGHTS), raw=score(raw[held]))
    all_n = np.maximum(events.all_n, 1)
    return dict(
        directions=int(held.sum()), all_count=int(events.all_n[held].sum()),
        selected_count=int(events.n[held].sum()),
        all=compare(events.all_clipped / all_n[:, None], events.all_raw / all_n),
        selected=compare(events.locked_mean, events.raw / np.maximum(events.n, 1)),
        blind=[compare(x, y) for x, y in zip(windows, raw_windows, strict=True)],
    )
