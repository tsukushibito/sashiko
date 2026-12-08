"""Compare two ways of combining the same accepted DDGI ray sums, before history."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from ea_hold import Region, TARGET, WEIGHTS, digest, gpu, prepare_checkpoint, write_json
from wake_convergence import directional_reference, render_panels


class RaySums:
    def __init__(self, valid):
        self.valid = valid
        shape = (int(valid.sum()), 36)
        self.count = np.zeros(shape, int)
        self.denominator = np.zeros(shape)
        self.numerator = np.zeros((*shape, 3))
        self.ratios = np.zeros_like(self.numerator)

    def observe(self, buffer, index):
        records = buffer[self.valid]
        accepted = records[:, :, 3, 3] == index + 1
        data = records[:, :, 5][accepted].astype("f8")
        numerator = data[:, :3]
        denominator = data[:, 3]
        if not np.isfinite(data).all() or np.any(denominator <= 0):
            raise ValueError("invalid accepted ray sum")
        ratio = numerator / denominator[:, None]
        raw = records[:, :, 4, 3][accepted]
        np.testing.assert_allclose(ratio @ WEIGHTS, raw, rtol=2e-6, atol=1e-10)
        self.count += accepted
        self.numerator[accepted] += numerator
        self.denominator[accepted] += denominator
        self.ratios[accepted] += ratio

    def estimates(self):
        mean = self.ratios / np.maximum(1, self.count)[:, :, None]
        pooled = self.numerator / np.where(self.count, self.denominator, 1)[:, :, None]
        return {"mean_of_ratios": mean, "ratio_of_sums": pooled}


def phase(exe, initial, save, first, dark, high, ref):
    valid = ref["valid"]
    sums = None if dark else RaySums(valid)
    debt, overhead, cost = 0., 32 * gpu.PROBES, 1.4
    ray_hash = hashlib.sha256()
    budget = valid.astype("u1") * 224
    rgb = None
    with gpu.renderer(73, initial, save, executable=exe, validate=True) as render:
        for i in range(600):
            q = budget if high else gpu.quotas(valid, ref["guide"], (TARGET + debt - overhead) / cost, False, i)
            index = first + i
            flags = int(dark)
            if i == 599:
                flags |= 4 if dark else 2
            counts, _, image = render(index, flags, q, history_records=6,
                                      history_sink=None if dark else lambda buf: sums.observe(buf, index))
            np.testing.assert_array_equal(counts[:, 2], q)
            ray_hash.update(counts[:, :7].tobytes())
            total = counts[:, :7].sum(axis=0).astype("i8")
            overhead = total[[0, 1, 3, 4, 6]].sum()
            cost = 1 + total[5] / max(1, total[2])
            debt += TARGET - total.sum()
        if not dark:
            rgb = image[:, :, :3].astype("f4")
            if save:
                render(index, 2048 | 8 | 4, q)
    return sums, ray_hash.hexdigest(), rgb, q


def error(x, target, mask):
    delta = (x[mask] - target[mask]) @ WEIGHTS
    return dict(texels=len(delta), signed=float(delta.mean()), mae=float(abs(delta).mean()))


def main():
    root = gpu.BASE.parent
    folder = root / "ea-normalization"
    exe = folder / "capture.exe"
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    source = root / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark"
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    first, valid = int(dark["index"]) + 1, dark["valid"]
    delta = lit["linear"] - dark["linear"]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    with np.load(root / "ea-persistent-audit/Persistent-regions.npz") as history:
        np.testing.assert_array_equal(history["block_yx"], np.argwhere(mask))
        groups = {"all": np.ones(mask.sum(), bool),
                  "late_overbright": (history["start"] == 0) & (history["progress"][-60:].mean(0) > 1.1)}
        prior_endpoint = history["progress"][-1]
    assert groups["late_overbright"].sum() == 125
    hashes = json.loads((root / "ea-persistent/comparison.json").read_bytes())["gallery"]["ray_count_hashes"]
    result = dict(seed=73, executable=digest(exe))
    with TemporaryDirectory(dir=folder) as temp:
        work = Path(temp)
        warm, end = work / "warm", work / "low_endpoint"
        warm.mkdir()
        end.mkdir()
        init = work / "initial"
        prepare_checkpoint(source, init, True, stride=6)
        reference, _ = directional_reference(sun, work, int(lit["index"]))
        target = reference[valid]
        _, signature, _, _ = phase(exe, init, warm, first, True, False, dark)
        assert signature == hashes["dark"]
        estimates = {}
        panels = []
        coverage = {}
        for label in ("low", "high"):
            high = label == "high"
            sums, signature, rgb, q = phase(exe, warm, None if high else end, first + 600, False, high, dark)
            used = sums.count > 0
            coverage[label] = used
            estimates[label] = sums.estimates()
            if not high:
                assert signature == hashes["on"]
                actual = (region.means(rgb @ WEIGHTS)[mask] - dark["linear"][mask]) / delta[mask]
                np.testing.assert_allclose(actual, prior_endpoint, rtol=1e-6, atol=1e-7)
                original, final_quota = rgb, q
                panels.append(("original", None, used))
            for name, values in estimates[label].items():
                panels.append((label + "_" + name, values, used))
            panels.append((label + "_reference", target, used))
            result[label] = dict(ray_hash=signature, directions=int(used.sum()), valid_updates=int(sums.count.sum()),
                                 against_reference={k: error(v, target, used) for k, v in estimates[label].items()})
            print(label, result[label], flush=True)
        common = coverage["low"] & coverage["high"]
        result["against_high_raw"] = {
            k: error(v, estimates["high"]["ratio_of_sums"], common) for k, v in estimates["low"].items()
        }
        result["screen"] = render_panels(end, exe, first + 1199, final_quota, valid, region, mask, lit,
                                         groups, original, panels, delta)
        write_json(folder / "comparison.json", result)
        print({k: v["late_overbright"] for k, v in result["screen"].items()}, flush=True)


if __name__ == "__main__":
    main()
