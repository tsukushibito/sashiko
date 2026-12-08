"""Replace only the contributing probe tiles and independently gate obstructed taps."""

import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageDraw

from cycles_compare import DEFAULT_FIXTURE, EVIDENCE, ROOT, WEIGHTS, gpu, initialize, phase, prepare_checkpoint, write_json
from wake_convergence import atlas


ROOT_RUN = gpu.BASE.parent
OUT = ROOT_RUN / "probe-substitution"
SUN = gpu.BASE / "gallery-73-0f4f87a5c95b"
PYTHON = ROOT / ".tools/namaqualand-blender/Scripts/python.exe"
GLTF = DEFAULT_FIXTURE.parent / "khronos/Models/Sponza/glTF/Sponza.gltf"
AUDIT = ROOT_RUN / "ea-persistent-audit/capture.exe"


def selection():
    old = np.load(EVIDENCE / "sponza-ddgi-selection-windows.npz")
    windows = old["windows"]
    low, high = old["refs"].min(0), old["refs"].max(0)
    def pick(margin, eligible):
        assert eligible.any()
        return int(np.argmax(np.where(eligible, margin.min(0), -np.inf)))
    chosen = [pick(windows - high, (windows > 1.1 * high).all(0)),
              pick(low - windows, (windows < .9 * low).all(0))]
    blocks = old["block_yx"][chosen]
    mask = np.load(SUN / "geometry.npz")["mask"]
    ys, xs, group = [], [], []
    for j, (by, bx) in enumerate(blocks):
        y, x = np.where(mask[12*by:12*by+12, 12*bx:12*bx+12])
        ys.extend(12*by + y)
        xs.extend(12*bx + x)
        group.extend([j] * len(y))
    return np.array(ys), np.array(xs), np.array(group), blocks, old["snapshot"][chosen], old["refs"][:, chosen]


def checkpoint(dest, work):
    dark = dict(np.load(SUN / "dark/reference.npz"))
    first = int(dark["index"]) + 1
    quota = dark["valid"].astype("u1") * 224
    exe = ROOT_RUN / "ea-persistent/capture.exe"
    warm, end = work / "warm", work / "end"
    warm.mkdir()
    end.mkdir()
    prepare_checkpoint(ROOT_RUN / "ea-direction-history/gallery-73-0be123a7c5e9/sun-dark", work / "init", True)
    _, sig, _, _ = phase(exe, work / "init", warm, first, True, False, dark)
    assert sig == json.loads((exe.parent / "comparison.json").read_bytes())["gallery"]["ray_count_hashes"]["dark"]
    with gpu.renderer(73, warm, end, executable=exe, validate=True) as render:
        for i in range(600):
            index = first + 600 + i
            _, _, hdr = render(index, 6 if i == 599 else 0, quota)
    initialize(end, dest, False)
    return hdr[:, :, :3].astype("f4"), index


def prepare():
    y, x, group, blocks, expected, refs = selection()
    native = OUT / "native"
    with TemporaryDirectory(dir=OUT) as tmp:
        work = Path(tmp)
        rgb, index = checkpoint(work / "native", work)
        native.mkdir(exist_ok=True)
        for state in (work / "native").iterdir():
            state.replace(native / state.name)
    baseline = rgb[y, x] @ WEIGHTS
    np.testing.assert_allclose([baseline[group == j].mean(dtype="f8") for j in range(2)], expected, rtol=1e-5)
    taps = receiver_taps(native, index, y, x)
    np.savez(OUT / "inputs.npz", y=y, x=x, group=group, blocks=blocks, refs=refs, rgb=rgb[y,x],
             index=index, **taps)
    print("Selected block (row, column)", blocks.tolist(), "probes", taps["slots"].tolist(), flush=True)


def receiver_taps(native, index, y, x):
    folder = gpu.BASE / "receiver-geometry"
    with gpu.renderer(73, native, taps=folder, validate=True) as render:
        def tap(code):
            return render(index, 10 | (code << 4))[2][y, x].astype("f4")
        t = np.stack([tap(i) for i in range(8)], axis=1)
        coords = np.stack([tap(40+i) for i in range(8)], axis=1)
        active = coords[:, :, 3] == 1
        ids = np.where(active, (t[:, :, 0] + 256*t[:, :, 1]).astype(int), -1)
        np.testing.assert_allclose(t[:, :, 2].sum(1), 1, atol=.001)
        surface = (tap(32) + tap(34))[:, :3]
        biased = (tap(33) + tap(35))[:, :3]
        dist = np.stack([tap(8+i)[:, 2] for i in range(8)], axis=1)
    frame = np.fromfile(native / "state-1", "<u4").reshape(-1, 4)
    assert (frame[33, :3] == 0).all() and frame[0, 3] == 1
    origin, step = frame[1:3, :3].view("<f4")
    slots = np.unique(ids[active])
    sizes = frame[3, :3]
    ijk = np.array(np.unravel_index(slots, sizes[::-1])).T[:, ::-1]
    pos = origin + ijk * step + atlas(native)[slots, 320, :3]
    actual = pos[np.searchsorted(slots, ids[active])]
    np.testing.assert_allclose(actual, coords[:, :, :3][active], atol=.012, rtol=0)
    np.testing.assert_allclose(np.linalg.norm(actual - np.broadcast_to(biased[:, None], coords[:,:,:3].shape)[active], axis=1),
                               dist[active], atol=.006, rtol=.001)
    return dict(ids=ids, weight=t[:, :, 2], slots=slots, positions=pos, surface=surface, biased=biased)


def frozen(native, index, y, x):
    with gpu.renderer(73, native, executable=AUDIT, validate=True) as render:
        return render(index, 2048 | 10)[2][y, x, :3].astype("f4")


def light_tiles(values):
    tile = np.arange(64)
    u, v = tile % 8, tile // 8
    fold = (np.clip(np.where((u == 0) | (u == 7), 7-v, v), 1, 6)-1)*6
    fold += np.clip(np.where((v == 0) | (v == 7), 7-u, u), 1, 6)-1
    return np.maximum(values[:, fold], 0) ** .2


def location_image(data):
    # The reference column is the two-seed Cycles diffuse indirect image at fixed exposure.
    with Image.open(EVIDENCE / "sponza-ddgi-cycles-indirect.png") as sheet:
        image = sheet.crop((0, 24, 576, 468)).convert("RGB")
    draw = ImageDraw.Draw(image)
    for (by, bx), label, color in zip(data["blocks"], ("Too bright", "Too dark"), ("#ff7649", "#6edcff")):
        left, top = 12 * int(bx), 12 * int(by)
        draw.rectangle((left-2, top-2, left+13, top+13), outline=color, width=2)
        draw.text((left+16, top-2), label, fill=color, stroke_width=1, stroke_fill="black")
    image.save(OUT / "locations.png")


def weight_factors(data, normal, visibility, taps, scale, black, visible):
    """Hold Cycles tiles and the visible neighbors fixed while removing weight factors."""
    native = OUT / "native"
    header = np.fromfile(native / "state-1", "<f4", count=16).reshape(-1, 4)
    origin, spacing = header[1:3, :3]
    counts = header[3, :3].view("<u4")
    cell = np.clip((data["biased"] - origin) / spacing, 0, counts - 1)
    f = cell - np.minimum(cell.astype(int), counts - 2)
    corners = ((np.arange(8)[:, None] >> np.arange(3)) & 1).astype(bool)
    tri = np.maximum(.001, np.where(corners, f[:, None], 1 - f[:, None])).prod(2)
    active = data["ids"] >= 0
    pos = data["positions"][np.searchsorted(data["slots"], data["ids"])]
    to_probe = pos - data["surface"][:, None]
    unit = to_probe / np.maximum(1e-8, np.linalg.norm(to_probe, axis=2, keepdims=True))
    wrap = .5 + .5 * (unit * normal[:, None]).sum(2)
    facing = wrap**2 + .2
    w = facing * np.maximum(.05, visibility)
    w = tri * active * np.where(w < .2, 25 * w**3, w)
    np.testing.assert_allclose(w / w.sum(1)[:, None], data["weight"], atol=.0015)
    variants = {"binary": visible * tri * facing, "only_trilinear": visible * tri,
                "only_facing": visible * facing, "equal": visible.astype(float)}
    scores = {}
    for label, weights in variants.items():
        mean = (taps * weights[:, :, None]).sum(1) / np.maximum(1e-20, weights.sum(1)[:, None])
        linear = (black + scale * (2 * mean**2)) @ WEIGHTS
        scores[label] = [float(linear[data["group"] == j].mean() / data["refs"][:, j].mean()) for j in range(2)]
    return scores


def weight_bounds(data):
    """Conservative RGB envelopes for any nonnegative normalized mix of these taps."""
    native = OUT / "native"
    y, x, index = data["y"], data["x"], int(data["index"])
    slots = data["slots"]
    published = atlas(native, "r+")
    original = published[slots, :64, :3].copy()
    try:
        published[slots, :64, :3] = 0
        published.flush()
        black = frozen(native, index, y, x)
        published[slots, :64, :3] = .5 ** .2
        published.flush()
        # Account for fp16 quantization in the published unit-irradiance atlas.
        unit = float(np.float16(.5 ** .2)) ** 5 * 2
        scale = (frozen(native, index, y, x) - black) / unit
        assert scale.min() >= 0
        published[slots, :64, :3] = light_tiles(np.load(OUT / "tiles-2.npy"))
        published.flush()
        actual = frozen(native, index, y, x)
        with gpu.renderer(73, native, taps=gpu.BASE / "receiver-geometry", validate=True) as render:
            def read(code):
                return render(index, 10 | (code << 4))[2][y, x].astype("f4")
            taps = np.stack([read(16+i)[:, :3] for i in range(8)], axis=1)
            visibility = np.stack([read(i)[:, 3] for i in range(8)], axis=1)
            normals = np.stack([read(24+i)[:, :3] for i in range(8)], axis=1)
        w = data["weight"]
        mean = (w[:, :, None] * taps).sum(1) / w.sum(1)[:, None]
        rebuilt = black + scale * (2 * mean**2)
        # Two separately rounded diagnostic passes and one half-precision receiver output.
        np.testing.assert_allclose(rebuilt, actual, rtol=.008, atol=2e-6)
        active = data["ids"] >= 0
        lo = np.where(active[:, :, None], taps, np.inf).min(1)
        hi = np.where(active[:, :, None], taps, -np.inf).max(1)
        lower, upper = [(black + scale * (2 * t**2)) @ WEIGHTS for t in (lo, hi)]
        bounds = [dict(min_ratio=float(lower[data["group"] == j].mean() / data["refs"][:, j].mean()),
                       max_ratio=float(upper[data["group"] == j].mean() / data["refs"][:, j].mean()))
                  for j in range(2)]
        single = (black[:, None] + scale[:, None] * (2 * taps**2)) @ WEIGHTS
        visible = active & ~np.load(OUT / "visibility.npz")["front"]
        for j, bound in enumerate(bounds):
            rows = data["group"] == j
            choices = visible[rows]
            if choices.any(1).all():
                reference = data["refs"][:, j].mean()
                bound["dimmest_visible_ratio"] = float(np.where(choices, single[rows], np.inf).min(1).mean() / reference)
                bound["brightest_visible_ratio"] = float(np.where(choices, single[rows], -np.inf).max(1).mean() / reference)
        normal = normals[np.arange(len(active)), active.argmax(1)]
        return bounds, weight_factors(data, normal, visibility, taps, scale, black, visible)
    finally:
        published[slots, :64, :3] = original
        published.flush()


def evaluate(data):
    y, x, index = data["y"], data["x"], int(data["index"])
    ids, slots = data["ids"], data["slots"]
    group, refs = data["group"], data["refs"]
    native = OUT / "native"
    published = atlas(native, "r+")
    original = published[slots].copy()
    np.testing.assert_array_equal(frozen(native, index, y, x), data["rgb"])
    vis = dict(np.load(OUT / "visibility.npz"))
    # Each frozen draw is shared by pixels requiring exactly the same exclusions.
    patterns = {}
    for method, blocked in vis.items():
        for row in range(len(ids)):
            key = tuple(sorted(ids[row, blocked[row]].tolist()))
            patterns.setdefault(key, {}).setdefault(method, []).append(row)
    result = dict(blocks_yx=data["blocks"].tolist(), pixels=np.bincount(group).tolist(),
                  probe_ids=slots.tolist(), cycles_by_seed=refs.tolist(), measurements={})
    with np.load(OUT / "geometry-check.npz") as geometry:
        for key in geometry.files:
            result[key + "_metres"] = [np.percentile(abs(geometry[key][group == j]), [50, 95, 100]).tolist()
                                       for j in range(2)]
    try:
        for label in ("candidate", "cycles_1", "cycles_2"):
            if label != "candidate":
                tiles = np.load(OUT / ("tiles-" + label[-1] + ".npy"))
                published[slots, :64, :3] = light_tiles(tiles)
            variants = {}
            for restore_visible in (False, True):
                if restore_visible:
                    limit = np.fromfile(native / "state-1", "<f4", count=12)[11]
                    published[slots, 64:320, :2] = .5 * np.array([limit, limit**2])
                else:
                    published[slots, 64:320, :2] = original[:, 64:320, :2]
                published.flush()
                base = frozen(native, index, y, x)
                suffix = "_binary" if restore_visible else "_gate"
                variants["all_visible" if restore_visible else "unchanged_visibility"] = base
                for method in vis:
                    variants[method + suffix] = base.copy()
                for excluded, methods in patterns.items():
                    if not excluded:
                        continue
                    ix = np.array(excluded)
                    published[ix, 320, 3] = -1
                    published.flush()
                    rendered = frozen(native, index, y, x)
                    for method, rows in methods.items():
                        variants[method + suffix][rows] = rendered[rows]
                    published[ix, 320, 3] = original[np.searchsorted(slots, ix), 320, 3]
            measured = {}
            for method, rgb in variants.items():
                linear = rgb @ WEIGHTS
                avg = np.array([linear[group == j].mean(dtype="f8") for j in range(2)])
                measured[method] = dict(mean=avg.tolist(), ratio=(avg / refs.mean(0)).tolist())
            result["measurements"][label] = measured
            print("Measured frozen draws", label, flush=True)
    finally:
        published[slots] = original
        published.flush()
    for name, blocked in vis.items():
        removed = (data["weight"] * blocked).sum(1)
        result[name + "_occlusion"] = [dict(mean_excluded_weight=float(removed[group == j].mean()),
            no_visible_pixels=int((~((ids >= 0) & ~blocked).any(1) & (group == j)).sum())) for j in range(2)]
    result["weights_only_envelope"], result["visible_weight_factors"] = weight_bounds(data)
    np.testing.assert_allclose(result["visible_weight_factors"]["binary"],
                               result["measurements"]["cycles_2"]["front_binary"]["ratio"], rtol=.005)
    write_json(OUT / "comparison.json", result)
    location_image(data)
    print(json.dumps(result, indent=2), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--prepared", action="store_true", help="reuse verified capture in the task directory")
    args = p.parse_args()
    OUT.mkdir(exist_ok=True)
    if not args.prepared:
        prepare()
    data = np.load(OUT / "inputs.npz")
    subprocess.run([PYTHON, Path(__file__).with_name("cycles_probe_oracle.py"), GLTF, DEFAULT_FIXTURE, OUT], check=True)
    evaluate(data)


if __name__ == "__main__":
    main()
