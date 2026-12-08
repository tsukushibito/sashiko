"""Compare the persistent-wake receiver output at two lighting-ray budgets."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from decay_screen import encode
from ea_hold import Region, TARGET, WEIGHTS, digest, display, gpu, prepare_checkpoint, response, write_json
from normalization import phase
from wake_convergence import settling


def score(progress, codes, target):
    _, summary = settling(progress)
    amplitude = np.ptp(codes, axis=0)
    error = abs(codes.mean(axis=0) - target)
    summary.update(response_3s=response(progress[:180]),
                   tail_median_progress=float(np.median(progress[-60:].mean(axis=0))),
                   tail_in_band=int((abs(progress[-60:] - 1) <= .1).all(axis=0).sum()),
                   tail_display_mae=float(error.mean()),
                   tail_display_amplitude_p95=float(np.percentile(amplitude, 95)),
                   tail_stable_accurate=int(((amplitude <= 2) & (error <= 2)).sum()))
    return summary


def capture(renderers, first, dark, delta, region, mask, samples):
    valid = dark["valid"]
    fixed = valid.astype("u1") * 224
    debt, overhead, cost = 0., 32 * gpu.PROBES, 1.4
    for i in range(600):
        low = gpu.quotas(valid, dark["guide"], (TARGET + debt - overhead) / cost, False, i)
        panels = []
        for label, render, quota in zip(("low", "high"), renderers, (low, fixed)):
            counts, _, hdr = render(first + i, 2, quota)
            np.testing.assert_array_equal(counts[:, 2], quota)
            data = samples[label]
            data["hash"].update(counts[:, :7].tobytes())
            data["lighting_rays"] += int(quota.sum())
            if label == "low":
                totals = counts[:, :7].sum(axis=0).astype("i8")
                overhead = totals[[0, 1, 3, 4, 6]].sum()
                cost = 1 + totals[5] / max(1, totals[2])
                debt += TARGET - totals.sum()
            rgb = hdr[:, :, :3].astype("f4")
            linear = region.means(rgb @ WEIGHTS)[mask]
            data["progress"].append((linear - dark["linear"][mask]) / delta[mask])
            pixels = display(rgb)
            if i >= 540:
                data["codes"].append(region.means(pixels @ WEIGHTS)[mask])
            panels.append(Image.fromarray(pixels))
        w, h = panels[0].size
        pair = Image.new("RGB", (2 * w, h + 24))
        draw = ImageDraw.Draw(pair)
        for column, (panel, label) in enumerate(zip(panels, ("~31", "224"))):
            pair.paste(panel, (column * w, 24))
            draw.text((column * w + 4, 4), f"{label} rays/probe | Sun ON {(i + 1) / 60:.2f} s", fill="white")
        yield pair


def main():
    root = gpu.BASE.parent
    out = root / "display-budget"
    out.mkdir(exist_ok=True)
    exe = root / "ea-persistent/capture.exe"
    prior = json.loads((exe.parent / "comparison.json").read_bytes())
    assert digest(exe) == prior["executables"]["Persistent"]
    previous = json.loads((gpu.ROOT / "docs/verification/lighting/ddgi/sponza-ddgi-normalization.json").read_bytes())
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    delta = lit["linear"] - dark["linear"]
    mask = region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    with np.load(root / "ea-persistent-audit/Persistent-regions.npz") as audit:
        np.testing.assert_array_equal(audit["block_yx"], np.argwhere(mask))
        old_progress, old_codes = audit["progress"], audit["tail_codes"]
        excessive = (audit["start"] == 0) & (old_progress[-60:].mean(0) > 1.1)
    groups = {"all": np.ones(mask.sum(), bool), "late_overbright": excessive}
    samples = {k: dict(hash=hashlib.sha256(), lighting_rays=0, progress=[], codes=[]) for k in ("low", "high")}
    first = int(dark["index"]) + 1
    result = dict(seed=73, executable=digest(exe), active_probes=int(dark["valid"].sum()), frames=600)
    with TemporaryDirectory(dir=out) as temp:
        work = Path(temp)
        warm = work / "warm"
        warm.mkdir()
        initial = work / "initial"
        prepare_checkpoint(root / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", initial, True)
        _, signature, _, _ = phase(exe, initial, warm, first, True, False, dark)
        assert signature == prior["gallery"]["ray_count_hashes"]["dark"]
        print("Common dark checkpoint verified", flush=True)
        video = work / "gallery-31-vs-224.mp4"
        with (gpu.renderer(73, warm, executable=exe, validate=True) as low,
              gpu.renderer(73, warm, executable=exe, validate=True) as high):
            encode(video, capture((low, high), first + 600, dark, delta, region, mask, samples), 600)
        for label, data in samples.items():
            signature = data["hash"].hexdigest()
            assert signature == previous[label]["ray_hash"]
            progress, codes = np.array(data["progress"]), np.array(data["codes"])
            if label == "low":
                np.testing.assert_allclose(progress, old_progress, rtol=1e-6, atol=1e-7)
                np.testing.assert_allclose(codes, old_codes, rtol=0, atol=1e-6)
            result[label] = dict(ray_hash=signature, rays_per_probe=data["lighting_rays"] / (600 * result["active_probes"]))
            for name, selected in groups.items():
                result[label][name] = score(progress[:, selected], codes[:, selected], lit["display"][mask][selected])
        video.replace(out / video.name)
    write_json(out / "comparison.json", result)
    print(json.dumps(result, indent=2), flush=True)


if __name__ == "__main__":
    main()
