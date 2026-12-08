"""Move a single gallery probe along a measured wall transect under the same ray budget."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from cycles_compare import cycles
from ea_hold import stats
from history_cause import initialize
from probe_wall import DEFAULT_FIXTURE, EVIDENCE, GLTF, OUT as WALL, PROBE, PYTHON, RUN, SUN, atlas
from run import KINDS
from spatial_compare import (CLIP, FRAMES, SHAPE, TARGET, WEIGHTS, Region, digest, display, encode,
                             fixture_digest, gpu, movie, phase, prepare_checkpoint, score, write_json)


OUT = RUN / "wall-relocation"
EXE = RUN / "ea-persistent/capture.exe"
FRACTIONS = {"original": 0., "75pct": .75, "90pct": .90}


def references():
    with TemporaryDirectory(dir=OUT) as tmp:
        (_, first, second), _ = cycles(Path(tmp), GLTF, PYTHON)
        np.savez_compressed(OUT / "references.npz", luminance=np.stack([first @ WEIGHTS, second @ WEIGHTS]))


def positions():
    inputs = np.load(WALL / "inputs.npz")
    sample = np.load(WALL / "cycles-2.npz")
    row, = np.flatnonzero((inputs["y"] == 365) & (inputs["x"] == 197))
    assert not sample["blocked"][row]
    return inputs["probe"], sample["front"][row]


def placement(checkpoint):
    return atlas(checkpoint)[:, 320].copy()


def warm_layout(work, fraction, dark, first):
    work.mkdir()
    initial, warm = work / "initial", work / "warm"
    warm.mkdir()
    prepare_checkpoint(RUN / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", initial, True)
    probe, wall = positions()
    state = atlas(initial, "r+")
    offset = state[PROBE, 320, :3].copy() + fraction*(wall-probe)
    header = np.fromfile(initial / "state-1", "<f4", count=16).reshape(4, 4)
    assert np.linalg.norm(offset/header[2, :3]) < .45
    if fraction:
        state[PROBE, :320] = 0
        state[PROBE, 320, :3] = offset
        history = stats(initial, "r+", stride=5)
        history[PROBE] = 0
        history.flush()
        del history
    state.flush()
    del state
    _, signature, _, _ = phase(EXE, initial, warm, first, True, False, dark)
    if not fraction:
        assert signature == json.loads((EXE.parent / "comparison.json").read_bytes())["gallery"]["ray_count_hashes"]["dark"]
    metadata = placement(warm)
    np.testing.assert_array_equal(metadata[PROBE, :3], offset.astype("f4"))
    assert metadata[PROBE, 3] > 0
    return warm


def receiver_weights(checkpoint, index, work):
    with TemporaryDirectory(dir=work) as tmp:
        native = Path(tmp) / "native"
        initialize(checkpoint, native, False)
        weights = np.zeros(SHAPE, "f4")
        with gpu.renderer(73, native, taps=gpu.BASE / "receiver-geometry", validate=True) as draw:
            for corner in range(8):
                _, _, taps = draw(index, 10 | (corner << 4))
                match = (taps[:, :, 0] == PROBE % 256) & (taps[:, :, 1] == PROBE // 256)
                weights[match] += taps[:, :, 2][match]
    return weights


def explain_target(name, checkpoint, index):
    calibration = np.load(WALL / "inputs.npz")
    y, x = calibration["y"], calibration["x"]
    with TemporaryDirectory(dir=OUT) as tmp:
        native = Path(tmp) / "native"
        initialize(checkpoint, native, False)
        with gpu.renderer(73, native, taps=gpu.BASE / "receiver-geometry", validate=True) as render:
            def read(base):
                return np.stack([render(index, 10 | ((base+i) << 4))[2][y, x] for i in range(8)], axis=1).astype("f8")
            ids_weights = read(0)
            taps = read(16)[:, :, :3]
    match = (ids_weights[:, :, 0] == PROBE % 256) & (ids_weights[:, :, 1] == PROBE // 256)
    assert (match.sum(1) == 1).all()
    weight = ids_weights[:, :, 2]
    np.testing.assert_allclose(weight.sum(1), 1, atol=.001)
    weight /= weight.sum(1)[:, None]
    samples = weight[:, :, None] * taps
    goal = calibration["refs"].mean()
    def screen_ratio(terms):
        rgb = calibration["black"] + 2*calibration["scale"]*terms.sum(1)**2
        return float((rgb @ WEIGHTS).mean()/goal)
    ratio = screen_ratio(samples)
    archive = np.load(EVIDENCE / "sponza-ddgi-selection-windows.npz")
    j, = np.flatnonzero((archive["block_yx"] == [30, 16]).all(1))
    captured = np.load(OUT / f"{name}-{'original' if name=='original' else 'budget'}.npz")["linear"][-1, j]/goal
    np.testing.assert_allclose(ratio, captured, rtol=.009)
    write_json(OUT / f"target-{name}.json", dict(
        probe_irradiance_over_pi=float(((2*taps[match]**2) @ WEIGHTS).mean()),
        full_terminal_ratio=ratio, zero_4468_with_same_weights_ratio=screen_ratio(samples * ~match[:, :, None])))


def capture_layout(warm, save, first, dark, region, mask, baseline_quotas, mode, panel):
    save.mkdir()
    debt, overhead, cost = 0., 32*gpu.PROBES, 1.4
    received = hashlib.sha256()
    series, codes, ray_totals, elapsed = [], [], [], []
    image_sum = np.zeros(SHAPE, "f8")
    clip = {frame: j for j, frame in enumerate(CLIP)}
    start = placement(warm)
    with gpu.renderer(73, warm, save, executable=EXE, validate=True) as render:
        for i in range(FRAMES):
            if mode == "replay":
                quota = baseline_quotas[i]
            else:
                quota = gpu.quotas(dark["valid"], dark["guide"], (TARGET + debt-overhead)/cost, False, i)
                if mode == "original":
                    baseline_quotas[i] = quota
            inspect = i in (0, 299, 599)
            counts, ms, hdr = render(first+i, 6 if inspect else 2, quota)
            if inspect:
                np.testing.assert_array_equal(placement(save), start)
            np.testing.assert_array_equal(counts[:, 2], quota)
            received.update(counts[:, :7].tobytes())
            totals = counts[:, :7].sum(0).astype("i8")
            ray_totals.append(totals)
            overhead = totals[[0, 1, 3, 4, 6]].sum()
            cost = 1 + totals[5]/max(1, totals[2])
            debt += TARGET-totals.sum()
            elapsed.append(ms)
            rgb = hdr[:, :, :3].astype("f4")
            luminance = rgb @ WEIGHTS
            series.append(region.means(luminance)[mask])
            if i >= 540 or (panel is not None and i in clip):
                pixels = display(rgb)
                if i >= 540:
                    image_sum += luminance
                    codes.append(region.means(pixels @ WEIGHTS)[mask])
                if panel is not None and i in clip:
                    panel[clip[i]] = pixels
    rays = np.array(ray_totals)
    return dict(linear=np.array(series), codes=np.array(codes), image=image_sum/60, rays=rays,
                elapsed_ms=elapsed, signature=received.hexdigest())


def quantify(data, refs, coords, groups, baseline, pixel_refs, pixels, target_id):
    series, codes, image, rays = (data[k] for k in ("linear", "codes", "image", "rays"))
    result = score(series, codes, refs, coords, groups, baseline)
    result["rays_per_frame"] = rays.mean(0).tolist()
    result["total_rays_per_frame"] = float(rays.sum()/FRAMES)
    result["rays_per_active_probe"] = float(rays[:, 2].mean() / pixels["active_probes"])
    result["gpu_ms_median"] = float(np.median(data["elapsed_ms"]))
    result["ray_hash"] = data["signature"]
    goal = refs[:, target_id].mean()
    result["target"] = dict(mean_ratio={str(t): float(series[t-6:t, target_id].mean()/goal) for t in (30, 60, 180)},
                          tail_ratio=float(series[-60:, target_id].mean()/goal),
                          tail_code_amplitude=float(np.ptp(codes[:, target_id])))
    original = pixels["baseline_image"]
    result["screen_pixels"] = {}
    for label, selected in pixels["groups"].items():
        if not selected.any():
            continue
        v, before, r = image[selected], original[selected], pixel_refs[:, selected]
        goal = r.mean(0)
        result["screen_pixels"][label] = dict(count=int(selected.sum()), mean=float(v.mean()), cycles_mean=float(goal.mean()),
            mae=float(abs(v-goal).mean()), mae_by_seed=abs(v-r).mean(1).tolist(),
            closer=int((abs(v-goal) < abs(before-goal)).sum()), further=int((abs(v-goal) > abs(before-goal)).sum()))
    return result


def publish_comparison():
    """Summarize paired pixel errors and mark the measured wall in all three layouts."""
    path = OUT / "comparison.json"
    summary = json.loads(path.read_bytes())
    summary["ray_categories"] = KINDS
    summary["executable_sha256"] = digest(EXE)
    summary["fixture_sha256"] = fixture_digest(DEFAULT_FIXTURE)
    summary["reference_blocks_sha256"] = digest(EVIDENCE / "sponza-ddgi-selection-windows.npz")
    refs = np.load(OUT / "references.npz")["luminance"]
    anchor = np.load(WALL / "inputs.npz")
    y, x = anchor["y"], anchor["x"]
    wall_refs = refs[:, y, x]
    goal = refs.mean(0)
    with np.load(OUT / "original-original.npz") as data:
        original, weights = data["image"], data["weight"]
    outside = weights > 0
    outside[360:372, 192:204] = False
    gray = display(np.repeat(goal[:, :, None], 3, axis=2)) // 2
    ys, xs = np.where(weights > 0)
    left, top = max(0, int(xs.min())-20), max(0, int(ys.min())-12)
    right, bottom = min(SHAPE[1], int(xs.max())+21), min(SHAPE[0], int(ys.max())+13)
    w, h = 2*(right-left), 2*(bottom-top)
    image = Image.new("RGB", (3*w, h+52))
    draw = ImageDraw.Draw(image)
    draw.text((8, 4), "Gallery | 9-10 s mean indirect luminance minus Cycles | original probe receivers | blue -0.002   white 0   red +0.002", fill="white")
    for k, (name, layout) in enumerate(summary["layouts"].items()):
        layout["terminal_4468"] = json.loads((OUT / f"target-{name}.json").read_bytes())
        for mode in (("original",) if name == "original" else ("budget", "replay")):
            metrics = layout[mode]
            with np.load(OUT / f"{name}-{mode}.npz") as data:
                v = data["image"]
            metrics["target_pixels_vs_both_cycles_seeds"] = dict(
                below_90pct=int((v[y, x] < .9*wall_refs.min(0)).sum()),
                above_110pct=int((v[y, x] > 1.1*wall_refs.max(0)).sum()))
            # Count only pixels for which the change in absolute error exceeds the
            # disagreement between Cycles seeds, with the same sign against both.
            delta = abs(v-refs) - abs(original-refs)
            noise = abs(refs[0]-refs[1])
            further = outside & (delta.min(0) > noise)
            metrics["other_pixels_beyond_seed_difference"] = dict(
                closer=int((outside & (delta.max(0) < -noise)).sum()),
                further=int(further.sum()),
                further_and_now_too_bright=int((further & (v > refs.max(0))).sum()),
                crossed_from_dark_to_too_bright=int((further & (original < refs.min(0)) & (v > refs.max(0))).sum()))
            if mode == "replay":
                continue
            residual = v-goal
            scale = np.minimum(abs(residual)/.002, 1)[..., None]
            hue = np.where((residual<0)[..., None], (34, 106, 228), (207, 52, 38))
            panel = gray.copy()
            used = weights > 0
            panel[used] = (243*(1-scale) + hue*scale)[used].astype("u1")
            zoom = Image.fromarray(panel[top:bottom, left:right]).resize((w, h), Image.Resampling.NEAREST)
            image.paste(zoom, (k*w, 52))
            draw.text((k*w+8, 29), f"4468 to wall anchor: {100*layout['distance_to_anchor_metres']:.1f} cm", fill="white")
            draw.rectangle((k*w+2*(192-left)-1, 52+2*(360-top)-1, k*w+2*(204-left), 52+2*(372-top)),
                           outline=(240, 200, 0), width=1)
    image.save(OUT / "wall-relocation.png")
    write_json(path, summary)


def main():
    OUT.mkdir(exist_ok=True)
    prior = json.loads((EVIDENCE / "sponza-ddgi-spatial-weights.json").read_bytes())
    assert digest(EXE) == prior["executables"]["original"] and fixture_digest(DEFAULT_FIXTURE) == prior["fixture"]
    assert digest(GLTF) == json.loads((EVIDENCE / "sponza-ddgi-cycles-indirect.json").read_bytes())["gltf"]
    if not (OUT / "references.npz").is_file():
        references()
    pixel_refs = np.load(OUT / "references.npz")["luminance"]
    archive = EVIDENCE / "sponza-ddgi-selection-windows.npz"
    assert digest(archive) == prior["cycles_reference"]
    selection = np.load(archive)
    coords, refs = selection["block_yx"], selection["refs"]
    region = Region(np.load(SUN / "geometry.npz")["mask"])
    mask = np.zeros_like(region.keep)
    mask[tuple(coords.T)] = True
    np.testing.assert_array_equal(np.argwhere(mask), coords)
    rerender_delta = abs(np.stack([region.means(v)[mask] for v in pixel_refs]) - refs)
    seed_mae = float(abs(refs[0] - refs[1]).mean())
    assert rerender_delta.max() < seed_mae and rerender_delta.mean() < .01 * seed_mae
    dark = dict(np.load(SUN / "dark/reference.npz"))
    first = int(dark["index"])+1
    quotas = np.empty((FRAMES, gpu.PROBES), "u1")
    previous = np.load(RUN / "spatial-weights/low-original.npz")
    original_series = previous["linear"]
    original_tail = original_series[-60:].mean(0)
    bright = (original_series[300:].reshape(5, 60, -1).mean(1)>1.1*refs.max(0)).all(0)
    groups = dict(all=np.ones(len(coords), bool), originally_bright=bright)
    assert bright.sum() == 60
    target_id, = np.flatnonzero((coords == [30, 16]).all(1))
    target_block = np.zeros(SHAPE, bool)
    target_block[360:372, 192:204] = True
    target = target_block & region.mask.astype(bool)
    assert target.sum() == 125
    probe, wall = positions()
    summary = dict(seed=73, frames=FRAMES, total_budget=TARGET, original_position=probe.tolist(),
                   wall_anchor=wall.tolist(), reference_rerender_max=float(rerender_delta.max()),
                   reference_rerender_mae=float(rerender_delta.mean()), cycles_seed_mae=seed_mae, layouts={})
    with TemporaryDirectory(dir=OUT) as tmp:
        work = Path(tmp)
        panels = {}
        for name, fraction in FRACTIONS.items():
            print("warming", name, flush=True)
            root = work / name
            warm = warm_layout(root, fraction, dark, first)
            metadata = placement(warm)
            if not fraction:
                original_metadata = metadata
            np.testing.assert_array_equal(np.delete(metadata, PROBE, axis=0), np.delete(original_metadata, PROBE, axis=0))
            info = summary["layouts"][name] = dict(fraction=fraction, position=(probe+fraction*(wall-probe)).tolist(),
                distance_to_anchor_metres=float((1-fraction)*np.linalg.norm(wall-probe)))
            panels[name] = np.memmap(root / "clip.rgb", "u1", "w+", shape=(len(CLIP), *SHAPE, 3))
            for mode in (("original",) if not fraction else ("budget", "replay")):
                print("sun on", name, mode, flush=True)
                end = root / mode
                result = capture_layout(warm, end, first+600, dark, region, mask, quotas, mode,
                                        None if mode == "replay" else panels[name])
                w = receiver_weights(end, first+1199, root)
                if mode == "original":
                    np.testing.assert_array_equal(result["linear"], original_series)
                    assert result["signature"] == prior["low"]["ray_hash"]
                    np.testing.assert_allclose(w[target].mean(), .855266, atol=.001)
                    old_weight = w
                    pixels = dict(baseline_image=result["image"], active_probes=int(dark["valid"].sum()), groups={
                        "target": target, "other_original_receivers": (w>0) & ~target_block,
                        "other_original_weight_over_half": (w>.5) & ~target_block})
                    groups["other_blocks_using_probe"] = (region.means(w)[mask] > 0) & (np.arange(len(coords)) != target_id)
                metrics = quantify(result, refs, coords, groups, original_tail, pixel_refs, pixels, target_id)
                metrics["target_weight"] = float(w[target].mean())
                metrics["mean_weight_other_receivers"] = float(w[pixels["groups"]["other_original_receivers"]].mean())
                metrics["new_receivers"] = int(((w>0) & (old_weight==0)).sum())
                info[mode] = metrics
                np.savez_compressed(OUT / f"{name}-{mode}.npz", linear=result["linear"], codes=result["codes"],
                                    image=result["image"], weight=w, rays=result["rays"])
                if mode != "replay":
                    explain_target(name, end, first+1199)
        video = work / "gallery-relocation.mp4"
        encode(video, movie(panels), len(CLIP))
        video.replace(OUT / video.name)
        panels.clear()
    write_json(OUT / "comparison.json", summary)
    publish_comparison()


if __name__ == "__main__":
    main()
