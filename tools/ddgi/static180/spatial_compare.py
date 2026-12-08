"""Measure spatial interpolation with native histories at two budgets in the gallery."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from decay_screen import encode
from ea_hold import Region, TARGET, WEIGHTS, digest, display, gpu, prepare_checkpoint, write_json
from normalization import phase
from run import DEFAULT_FIXTURE, EVIDENCE, SHAPE, fixture_digest


RUN = gpu.BASE.parent
OUT = RUN / "spatial-weights"
MODES = {"original": "ea-persistent", "mild": "ea-spatial-mild", "strong": "ea-spatial-strong"}
FRAMES = 600
CLIP = list(range(180)) + list(range(540, 600))


def capture(folder, budget, warm, first, dark, region, mask, panel, expected, *, assets=False, save=None):
    valid = dark["valid"]
    fixed = valid.astype("u1") * 224
    debt, overhead, cost = 0., 32 * gpu.PROBES, 1.4
    signature = hashlib.sha256()
    series, codes = [], []
    clip_index = {frame: index for index, frame in enumerate(CLIP)}
    with gpu.renderer(73, warm, save, executable=folder / "capture.exe", taps=assets, validate=True) as render:
        for i in range(FRAMES):
            q = fixed if budget == "high" else gpu.quotas(valid, dark["guide"], (TARGET + debt - overhead) / cost, False, i)
            flags = 6 if save is not None and i == FRAMES-1 else 2
            counts, _, hdr = render(first + i, flags, q)
            np.testing.assert_array_equal(counts[:, 2], q)
            signature.update(counts[:, :7].tobytes())
            totals = counts[:, :7].sum(axis=0).astype("i8")
            overhead = totals[[0, 1, 3, 4, 6]].sum()
            cost = 1 + totals[5] / max(1, totals[2])
            debt += TARGET - totals.sum()
            rgb = hdr[:, :, :3].astype("f4")
            series.append(region.means(rgb @ WEIGHTS)[mask])
            if i >= 540 or (panel is not None and i in clip_index):
                pixels = display(rgb)
                if i >= 540:
                    codes.append(region.means(pixels @ WEIGHTS)[mask])
                if panel is not None and i in clip_index:
                    panel[clip_index[i]] = pixels
    if signature.hexdigest() != expected:
        raise ValueError(f"{folder.name}/{budget}: ray counts differ from original")
    return np.array(series), np.array(codes)


def adjacent(coords):
    ids = {tuple(coord): i for i, coord in enumerate(coords)}
    return np.array([(i, ids[n]) for i, (y, x) in enumerate(coords)
                     for n in [(y, x+1), (y+1, x)] if n in ids]).T


def score(series, codes, refs, coords, groups, baseline):
    goal = refs.mean(0)
    tail = series[-60:].mean(0)
    residual = tail - goal
    a, b = adjacent(coords)
    result = {}
    for name, group in groups.items():
        error = abs(residual[group])
        result[name] = dict(blocks=int(group.sum()), mae=float(error.mean()),
                            mae_by_seed=abs(tail[group]-refs[:, group]).mean(1).tolist(),
                            closer_than_original=int((error < abs(baseline[group]-goal[group])).sum()),
                            ratio_of_means=float(tail[group].mean()/goal[group].mean()))
    def edge_error(values):
        delta = values - goal
        return float(abs(delta[a]-delta[b]).mean())
    result.update(neighbor_pairs=len(a), neighbor_error=edge_error(tail),
                  tail_code_amplitude_p95=float(np.percentile(np.ptp(codes, axis=0), 95)),
                  example_ratios={f"{y},{x}": float((tail/goal)[((coords == (y,x)).all(1))].item())
                                  for y, x in ((13,34), (30,16))},
                  response={})
    for end in (30, 60, 180):
        # Average the last six frames ending at the stated time.
        values = series[end-6:end].mean(0)
        result["response"][f"{end/60:g}s"] = dict(mae=float(abs(values-goal).mean()), neighbor_error=edge_error(values))
    # First six consecutive frames above 90% of each block's own final-second mean.
    cross = np.lib.stride_tricks.sliding_window_view(series >= .9*tail, 6, axis=0).all(-1)
    frames = np.where(cross.any(0), cross.argmax(0)+1, np.inf)
    result["own_90pct_s_p50"] = float(np.median(frames) / 60)
    result["own_90pct_s_p90"] = float(np.percentile(frames, 90) / 60)
    seconds = series[300:].reshape(5, 60, -1).mean(1)
    result["all_five_seconds_5_to_10"] = dict(
        bright_over_110pct_both_seeds=int((seconds > 1.1 * refs.max(0)).all(0).sum()),
        dark_below_90pct_both_seeds=int((seconds < .9 * refs.min(0)).all(0).sum()),
    )
    return result


def movie(panels):
    w, h = SHAPE[::-1]
    for j, frame in enumerate(CLIP):
        strip = Image.new("RGB", (len(panels)*w, h+24))
        draw = ImageDraw.Draw(strip)
        for k, (mode, panel) in enumerate(panels.items()):
            strip.paste(Image.fromarray(panel[j]), (k*w, 24))
            draw.text((k*w+5, 5), f"{mode} | ~31 rays/probe | Sun ON {(frame+1)/60:.2f} s", fill="white")
        yield strip


def error_map(coords, refs):
    w, h = SHAPE[::-1]
    with Image.open(EVIDENCE / "sponza-ddgi-cycles-indirect.png") as sheet:
        scene = sheet.crop((0, 24, w, h+24)).convert("L").convert("RGB")
    fig = Image.new("RGB", (3*w, h+58))
    draw = ImageDraw.Draw(fig)
    draw.text((8, 7), "Gallery | 31 rays/probe | 9-10 s mean | signed linear luminance error vs Cycles"
              "     Blue: darker (-0.002)    White: zero    Red: brighter (+0.002)    Scale clipped", fill="white")
    for k, mode in enumerate(MODES):
        fig.paste(scene, (k*w, 58))
        draw.text((k*w+8, 35), mode, fill="white")
        with np.load(OUT / f"low-{mode}.npz") as data:
            np.testing.assert_array_equal(data["block_yx"], coords)
            residual = data["linear"][-60:].mean(0) - refs.mean(0)
        for (by, bx), value in zip(coords, residual):
            saturation = min(1., abs(value) / .002)
            end = np.array((34, 106, 228) if value < 0 else (207, 52, 38))
            color = tuple(np.round(243*(1-saturation)+end*saturation).astype(int))
            x, y = k*w + 12*int(bx), 58 + 12*int(by)
            draw.rectangle((x+1, y+1, x+10, y+10), fill=color)
    fig.save(OUT / "error-map.png")


def main():
    OUT.mkdir(exist_ok=True)
    sun = gpu.BASE / "gallery-73-0f4f87a5c95b"
    previous = json.loads((RUN / "display-budget/comparison.json").read_bytes())
    oracle = json.loads((EVIDENCE / "sponza-ddgi-cycles-indirect.json").read_bytes())
    assert fixture_digest(DEFAULT_FIXTURE) == oracle["fixture"]
    archive = EVIDENCE / "sponza-ddgi-selection-windows.npz"
    with np.load(archive) as data:
        refs, coords, windows, snapshot = (data[k] for k in ("refs", "block_yx", "windows", "snapshot"))
    dark, lit = [dict(np.load(sun / p / "reference.npz")) for p in ("dark", "lit")]
    region = Region(np.load(sun / "geometry.npz")["mask"])
    delta = lit["linear"] - dark["linear"]
    mask = region.keep & (abs(lit["display"]-dark["display"]) >= 3) & (abs(delta) > 1e-8)
    np.testing.assert_array_equal(np.argwhere(mask), coords)
    with np.load(RUN / "ea-persistent-audit/Persistent-regions.npz") as data:
        np.testing.assert_array_equal(data["block_yx"], coords)
        old = (data["start"] == 0) & (data["progress"][-60:].mean(0) > 1.1)
    groups = dict(all=np.ones(len(coords), bool), previous_125=old,
                  persistently_bright=(windows > 1.1*refs.max(0)).all(0),
                  persistently_dark=(windows < .9*refs.min(0)).all(0))
    binaries = {k: digest(RUN / v / "capture.exe") for k, v in MODES.items()}
    assert binaries["original"] == previous["executable"]
    result = dict(seed=73, fixture=oracle["fixture"], cycles_reference=digest(archive),
                  frames=FRAMES, fps=60, active_probes=int(dark["valid"].sum()), executables=binaries)
    first = int(dark["index"]) + 1
    with TemporaryDirectory(dir=OUT) as tmp:
        work = Path(tmp)
        warm = work / "warm"
        warm.mkdir()
        prepare_checkpoint(RUN / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "initial", True)
        exe = RUN / MODES["original"] / "capture.exe"
        _, signature, _, _ = phase(exe, work / "initial", warm, first, True, False, dark)
        prior = json.loads((exe.parent / "comparison.json").read_bytes())
        assert signature == prior["gallery"]["ray_count_hashes"]["dark"]
        for budget in ("low", "high"):
            panels = {}
            result[budget] = dict(rays_per_probe=previous[budget]["rays_per_probe"], ray_hash=previous[budget]["ray_hash"])
            for mode in MODES:
                print(budget, mode, flush=True)
                if budget == "low":
                    panels[mode] = np.memmap(work / f"{mode}.rgb", "u1", "w+", shape=(len(CLIP), *SHAPE, 3))
                folder = RUN / MODES[mode]
                series, codes = capture(folder, budget, warm, first+600, dark, region, mask,
                                        panels.get(mode), result[budget]["ray_hash"],
                                        assets=False if mode == "original" else folder)
                if mode == "original":
                    baseline = series[-60:].mean(0)
                    if budget == "high":
                        np.testing.assert_allclose(series[-1], snapshot, rtol=1e-5)
                metrics = score(series, codes, refs, coords, groups, baseline)
                if mode == "original":
                    np.testing.assert_allclose(metrics["tail_code_amplitude_p95"],
                                               previous[budget]["all"]["tail_display_amplitude_p95"])
                    if budget == "high":
                        np.testing.assert_allclose(metrics["all"]["mae"], oracle["all"]["candidate"]["mae"], rtol=1e-5)
                result[budget][mode] = metrics
                np.savez_compressed(OUT / f"{budget}-{mode}.npz", linear=series, tail_codes=codes, block_yx=coords)
            if panels:
                video = work / "gallery-low.mp4"
                encode(video, movie(panels), len(CLIP))
                video.replace(OUT / video.name)
                panels.clear()
    write_json(OUT / "comparison.json", result)
    error_map(coords, refs)


if __name__ == "__main__":
    main()
