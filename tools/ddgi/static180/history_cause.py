"""Cross the source of hit lighting with the history filter on identical observations."""

import hashlib
import json
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from ea_history import PREFIX
from ea_hold import Region, WEIGHTS, digest, gpu, prepare_checkpoint, stats, write_json
from normalization import phase
from wake_convergence import atlas, render_panels


CONTROLS = ("standard", "encoded_ema", "without_bright_limit", "without_fast_dark",
            "without_minimum_dark_step", "linear_ema")
SNAPSHOTS = (540, 570, 600)


def initialize(warm, dest, extended):
    dest.mkdir()
    for name in ("state-1", "state-4"):
        shutil.copyfile(warm / name, dest / name)
    with (warm / "state-3").open("rb") as src, (dest / "state-3").open("wb") as dst:
        dst.write(src.read(PREFIX))
        if extended:
            dst.truncate(PREFIX + gpu.PROBES * 36 * 11 * 16)
    if extended:
        state = stats(dest, "r+", stride=11)
        state[:, :, :5] = stats(warm, stride=5)
        i = np.arange(36)
        encoded = atlas(warm)[:, (i // 6 + 1) * 8 + i % 6 + 1, :3]
        state[:, :, 5:10, :3] = encoded[:, :, None, :]
        state[:, :, 10, :3] = encoded ** 5
        state.flush()


def main():
    root = gpu.BASE.parent
    out = root / "ea-history-cause"
    exe = out / "capture.exe"
    candidate = root / "ea-persistent/capture.exe"
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    delta = lit["linear"] - dark["linear"]
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    valid = dark["valid"]
    quota = valid.astype("u1") * 224
    with np.load(root / "ea-persistent-audit/Persistent-regions.npz") as old:
        np.testing.assert_array_equal(np.argwhere(mask), old["block_yx"])
        over = (old["start"] == 0) & (old["progress"][-60:].mean(0) > 1.1)
    groups = {"all": np.ones(mask.sum(), bool), "late_overbright": over}
    first = int(dark["index"]) + 1
    baseline = json.loads((root / "display-budget/comparison.json").read_bytes())
    prior = json.loads((candidate.parent / "comparison.json").read_bytes())
    assert digest(candidate) == baseline["executable"]
    result = dict(seed=73, rays=224, executable=digest(exe))
    with TemporaryDirectory(dir=out) as temp:
        work = Path(temp)
        warm = work / "warm"
        warm.mkdir()
        prepare_checkpoint(root / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "init", True)
        _, signature, _, _ = phase(candidate, work / "init", warm, first, True, False, dark)
        assert signature == prior["gallery"]["ray_count_hashes"]["dark"]
        initialize(warm, work / "extended", True)
        initialize(warm, work / "native", False)
        native = {}
        with gpu.renderer(73, work / "native", validate=True) as render:
            for t in range(1, 601):
                _, _, hdr = render(first + 599 + t, 2 if t in SNAPSHOTS else 0, quota)
                if hdr is not None:
                    native[t] = hdr[:, :, :3].astype("f4")
        for driver, flag in (("standard", 256), ("candidate", 0)):
            result[driver] = {}
            signature = hashlib.sha256()
            tail = []
            with gpu.renderer(73, work / "extended", work, executable=exe, validate=True) as render:
                for t in range(1, 601):
                    snapshot = t in SNAPSHOTS
                    index = first + 599 + t
                    counts, _, hdr = render(index, flag | (4 if snapshot else 0) | (2 if t >= 540 else 0), quota)
                    np.testing.assert_array_equal(counts[:, 2], quota)
                    signature.update(counts[:, :7].tobytes())
                    if hdr is None:
                        continue
                    rgb = hdr[:, :, :3].astype("f4")
                    if t > 540:
                        tail.append((region.means(rgb @ WEIGHTS)[mask] - dark["linear"][mask]) / delta[mask])
                    if snapshot:
                        if driver == "standard":
                            np.testing.assert_array_equal(rgb, native[t])
                        state = stats(work, stride=11)[valid]
                        selected = np.ones(state.shape[:2], bool)
                        panels = [("original", None, selected), ("candidate", state[:, :, 0, :3], selected)]
                        for j, name in enumerate(CONTROLS):
                            values = state[:, :, 5 + j, :3]
                            panels.append((name, values if name == "linear_ema" else values ** 5, selected))
                        scores = render_panels(work, exe, index, quota, valid, region, mask, lit,
                                               groups, rgb, panels, delta)
                        result[driver][str(t)] = scores
                        print(driver, t, {k: round(v["late_overbright"]["median_progress"], 3)
                                          for k, v in scores.items()}, flush=True)
            assert signature.hexdigest() == baseline["high"]["ray_hash"]
            for name, group in groups.items():
                value = float(np.median(np.mean(tail, axis=0)[group]))
                result[driver][name + "_tail_median"] = value
                if driver == "candidate":
                    np.testing.assert_allclose(value, baseline["high"][name]["tail_median_progress"], rtol=1e-6)
    write_json(out / "comparison.json", result)


if __name__ == "__main__":
    main()
