"""Measure 10 s settling, directional wake/hold errors and frozen receiver sensitivity."""

import argparse
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from ea_hold import Region, TARGET, WEIGHTS, digest, display, gpu, prepare_checkpoint, write_json
from wake_events import WakeEvents, quantiles
from wake_selection import direction_errors, matched_windows


def atlas(path, mode="r"):
    return np.memmap(path / "state-3", "<f4", mode, shape=(gpu.PROBES, 321, 4))


def directional_reference(folder, work, end):
    interior = np.arange(36)
    interior = (interior // 6 + 1) * 8 + interior % 6 + 1
    halves = np.zeros((2, gpu.PROBES, 36, 3), "f8")
    with gpu.renderer(73, folder / "lit", work, validate=True) as frame:
        for i in range(120):
            sample = i % 10 == 9
            frame(end + i + 1, 4 if sample else 0)
            if sample:
                halves[i // 60] += atlas(work)[:, interior, :3] ** 5
    halves /= 6
    return halves.mean(axis=0).astype("f4"), halves


def settling(progress):
    good = abs(progress - 1) <= .1
    windows = np.lib.stride_tricks.sliding_window_view(good, 60, axis=0).all(axis=-1)
    starts = np.where(windows.any(axis=0), windows.argmax(axis=0) + 1, 0)
    # Quantiles of the entire cohort, including right-censored blocks.
    ranks = np.sort(np.where(starts > 0, starts, 601))
    def rank(p):
        v = ranks[int(np.ceil(len(ranks) * p)) - 1]
        return float(v / 60) if v <= 600 else None
    late = progress[-60:, starts == 0].mean(axis=0)
    return starts, dict(blocks=len(starts), sustained=int(np.count_nonzero(starts)),
                        unreached=int((starts == 0).sum()), seconds_p50=rank(.5),
                        unreached_tail_above=int((late > 1.1).sum()),
                        unreached_tail_below=int((late < .9).sum()),
                        unreached_tail_median=float(np.median(late)) if late.size else None,
                        seconds_p90=rank(.9), reached_only_frames=quantiles(starts[starts > 0]))


def frozen_probes(work, exe, index, quota, events, valid, reference, region, mask,
                  lit, groups, current, *, windows=None, delta=None):
    held = ((events.prev[:, 3, 0] == 64) & events.locked_once).reshape(-1, 36)
    panels = [("original", None, held), ("episode_observation_mean", events.locked_mean, held),
              ("short_at_lock", events.locked_short, held), ("reference", reference[valid], held)]
    if windows is not None:
        full = events.all_clipped / np.maximum(events.all_n[:, None], 1)
        observed = events.all_n.reshape(-1, 36) > 0
        panels.append(("all_on_held", full, held))
        panels.extend((f"blind_{j}", rgb, held) for j, rgb in enumerate(windows))
        panels.extend((("all_on_observed", full, observed), ("reference_observed", reference[valid], observed)))
    return render_panels(work, exe, index, quota, valid, region, mask, lit, groups, current, panels, delta)


def render_panels(work, exe, index, quota, valid, region, mask, lit, groups, current, panels, delta):
    # Preserve geometry, distance tiles and unselected texels for every variant.
    tile = np.arange(64)
    x, y = tile % 8, tile // 8
    u = np.clip(np.where((y == 0) | (y == 7), 7 - x, x), 1, 6)
    v = np.clip(np.where((x == 0) | (x == 7), 7 - y, y), 1, 6)
    fold = (v - 1) * 6 + u - 1
    published = atlas(work, "r+")
    original = published[valid, :64, :3].copy()
    output = {}
    for name, replacement, selected in panels:
        if replacement is not None:
            encoded = np.maximum(replacement.reshape(-1, 36, 3), 0) ** .2
            published[valid, :64, :3] = np.where(selected[:, fold, None], encoded[:, fold], original)
        published.flush()
        with gpu.renderer(73, work, executable=exe, validate=True) as render:
            _, _, hdr = render(index, 2048 | 10, quota)
        rgb = hdr[:, :, :3].astype("f4")
        if name == "original":
            np.testing.assert_array_equal(rgb, current)
        err = abs(region.means(display(rgb) @ WEIGHTS)[mask] - lit["display"][mask])
        output[name] = {g: dict(n=int(sel.sum()), mean_code_error=float(err[sel].mean())
                                if sel.any() else None) for g, sel in groups.items()}
        if delta is not None:
            progress = 1 + (region.means(rgb @ WEIGHTS)[mask] - lit["linear"][mask]) / delta[mask]
            for g, sel in groups.items():
                if sel.any():
                    output[name][g].update(median_progress=float(np.median(progress[sel])),
                                           above=int((progress[sel] > 1.1).sum()),
                                           accurate=int((abs(progress[sel] - 1) <= .1).sum()))
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--selection", action="store_true", help="compare all, detector-selected and blind windows")
    selection = parser.parse_args().selection
    task = gpu.BASE.parent
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    ea = task / "ea-direction-history"
    out = task / "ea-persistent-audit"
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    valid = dark["valid"]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    delta = lit["linear"] - dark["linear"]
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    prior = json.loads((task / "ea-persistent/comparison.json").read_bytes())
    source = ea / "gallery-73-0be123a7c5e9/sun-dark"
    exes = {"EA": ea / "capture.exe", "Persistent": out / "capture.exe"}
    if selection:
        del exes["EA"]
    result = dict(seed=73, exe={k: digest(v) for k, v in exes.items()})
    with TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        initial = work / "initial"
        prepare_checkpoint(source, initial, True)
        reference, halves = directional_reference(sun, work, int(lit["index"]))
        result["reference_half_mae"] = float(abs((halves[1, valid] - halves[0, valid]) @ WEIGHTS).mean())
        for label, exe in exes.items():
            candidate = label == "Persistent"
            progress, codes = [], []
            events = None
            quotas = {"dark": [], "on": []}
            with gpu.renderer(73, initial if candidate else source, work, executable=exe, validate=True) as render:
                for phase in ("dark", "on"):
                    debt, overhead, cost = 0., 32 * gpu.PROBES, 1.4
                    signature = hashlib.sha256()
                    for i in range(600):
                        index = int(dark["index"]) + i + 1 + (600 if phase == "on" else 0)
                        q = gpu.quotas(valid, dark["guide"], (TARGET + debt - overhead) / cost, False, i)
                        if selection:
                            quotas[phase].append(q)
                        audit = candidate and (phase == "on" or i == 599)
                        def receive(buffer):
                            nonlocal events
                            state = buffer[valid].reshape(-1, 5, 4)
                            if phase == "dark":
                                events = WakeEvents(state, reference[valid].reshape(-1, 3),
                                                    all_observations=selection)
                            else:
                                events.update(state, index, i + 1)
                        flags = 1 if phase == "dark" else 2
                        counts, _, hdr = render(index, flags, q, history_sink=receive if audit else None)
                        np.testing.assert_array_equal(counts[:, 2], q)
                        total = counts[:, :7].sum(axis=0).astype("i8")
                        overhead = total[[0, 1, 3, 4, 6]].sum()
                        cost = 1 + total[5] / max(1, total[2])
                        debt += TARGET - total.sum()
                        signature.update(counts[:, :7].tobytes())
                        if phase == "on":
                            rgb = hdr[:, :, :3].astype("f4")
                            progress.append(((region.means(rgb @ WEIGHTS) - dark["linear"]) / np.where(mask, delta, 1))[mask])
                            if i >= 540:
                                codes.append(region.means(display(rgb) @ WEIGHTS)[mask])
                    if signature.hexdigest() != prior["gallery"]["ray_count_hashes"][phase]:
                        raise ValueError("different ray allocation")
                    print(label, phase, "complete", flush=True)
                if candidate:
                    render(index, 2048 | 8 | 4, q)
            progress, codes = np.array(progress), np.array(codes)
            starts, summary = settling(progress)
            stable = np.ptp(codes, axis=0) <= 2
            accurate = abs(codes.mean(axis=0) - lit["display"][mask]) <= 2
            assert int((stable & ~accurate).sum()) == prior["gallery"]["high_budget"][label]["stable_but_inaccurate"]
            assert int((abs(progress[179] - 1) <= .1).sum()) == prior["gallery"][label]["on"]["accurate"]
            result[label] = summary
            if not selection:
                np.savez_compressed(out / f"{label}-regions.npz", block_yx=np.argwhere(mask),
                                    progress=progress, start=starts, tail_codes=codes)
            if candidate:
                report = events.report()
                result["directions"] = report
                assert sum(v["n"] for k, v in report["wake"].items() if k.startswith("tail_") and k.endswith("_0")) == 50559
                groups = {"all": np.ones_like(stable), "stable_inaccurate": stable & ~accurate,
                          "sustained": starts > 0, "unreached": starts == 0}
                windows = None
                if selection:
                    groups["late_overbright"] = (starts == 0) & (progress[-60:].mean(axis=0) > 1.1)
                    assert groups["late_overbright"].sum() == 125
                    windows, raw = matched_windows(initial, exe, quotas, int(dark["index"]) + 1, valid,
                                                   events, prior["gallery"]["ray_count_hashes"])
                    result["observation_windows"] = direction_errors(events, windows, raw)
                result["held_replacements_at_10s"] = frozen_probes(
                    work, exe, index, q, events, valid, reference, region, mask, lit, groups, rgb,
                    windows=windows, delta=delta if selection else None)
            write_json(out / ("selection.json" if selection else "settling.json"), result)
            print(label, summary, flush=True)


if __name__ == "__main__":
    main()
