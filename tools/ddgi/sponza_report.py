"""Compare linear, unshaded diffuse indirect RGB from Sponza captures and Cycles."""

import argparse
import csv
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw


def pair(values):
    return np.percentile(values, [50, 95]).tolist()


def errors(d, c, mask):
    dx = (d - c)[mask]
    return dict(
        pixels=len(dx),
        reference=float(c[mask].mean()),
        mean=float(d[mask].mean()),
        mae=float(abs(dx).mean()),
        p95=float(np.percentile(abs(dx).max(-1), 95)),
        mean_bias=float(dx.mean()),
    )


def response(curve, start, target, step=1):
    threshold = 0.10 * abs(start - target)
    hits = abs(curve - target) <= threshold
    idx = np.flatnonzero(hits[:-2] & hits[1:-1] & hits[2:])
    return int(idx[0] * step + 1) if idx.size else None


def display(rgb):
    x = np.maximum(rgb, 0)
    srgb = np.where(x < 0.0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - 0.055)
    return Image.fromarray((np.clip(srgb, 0, 1) * 255 + 0.5).astype("uint8"))


def report(root, out):
    fixture = root / "fixture"
    spec = json.loads((fixture / "fixture.json").read_text())
    h, w = spec["height"], spec["width"]
    points = (
        np.fromfile(fixture / "receivers.bin", "<f4")
        .reshape(-1, 2, 4)[: 5 * h * w]
        .reshape(5, h, w, 2, 4)
    )
    mask = points[:, :, :, 1, :3].any(axis=-1)
    modes = ("full", "budget")
    result = dict(fixture=spec, modes={}, regions={}, motion={}, raster={})
    columns = ["Cycles", "Full", "Budget", "4x |Full - Cycles|", "4x |Budget - Cycles|"]
    rows = [
        ("gallery", 119, 0, 1),
        ("moving 25%", 134, 1, 1),
        ("moving 50%", 149, 2, 1),
        ("moving 75%", 164, 3, 1),
        ("arrival", 179, 4, 1),
        ("renderer settled", 299, 4, 1),
        ("renderer off +240", 539, 4, 0),
        ("renderer off +1200", 1499, 4, 0),
    ]
    canvas = Image.new("RGB", (5 * w * 2, len(rows) * (h * 2 + 19) + 23), (20, 20, 20))
    draw = ImageDraw.Draw(canvas)
    for j, label in enumerate(columns):
        draw.text((j * w * 2 + 5, 5), label, fill="white")

    def ref(i, on):
        return np.load(fixture / f"reference-{i}-{on}.npy")

    for i, (name, frame, v, on) in enumerate(rows):
        c = ref(v, on)
        d = {}
        for mode in modes:
            p = root / mode
            buf = np.fromfile(p / f"frame-{frame}.bin", "<f4").reshape(h, w, 2, 4)
            d[mode] = buf[:, :, 0, :3]
            result["modes"].setdefault(mode, {})[name] = errors(d[mode], c, mask[v])
            result.setdefault("reference_half_difference_mae", {})[name] = float(
                abs(np.load(fixture / f"reference-{v}-{on}-delta.npy")[mask[v]]).mean()
            )
            if frame in (119, 299):
                xx, yy = np.meshgrid(np.arange(w), np.arange(h))
                rois = (
                    [("arcade ceiling", 15, 19), ("column", 72, 85)]
                    if v == 0
                    else [("courtyard floor", 80, 96)]
                )
                for tag, x, y in rois:
                    result["regions"].setdefault(tag, {})[mode] = errors(
                        d[mode], c, mask[v] & (abs(xx - x) <= 3) & (abs(yy - y) <= 3)
                    )
                raster = (
                    np.fromfile(p / f"raster-{frame}.rgba16", "<f2")
                    .reshape(4 * h, 4 * w, 4)
                    .astype("f4")
                )
                result["raster"].setdefault(mode, {})[name] = errors(
                    raster[2::4, 2::4, :3], d[mode] * spec["albedo"], mask[v]
                )
        top = 23 + i * (h * 2 + 19)
        draw.text((5, top), f"{name}  /  frame {frame}", fill="white")
        for j, img in enumerate(
            [
                c,
                d["full"],
                d["budget"],
                4 * abs(d["full"] - c),
                4 * abs(d["budget"] - c),
            ]
        ):
            canvas.paste(
                display(np.where(mask[v, :, :, None], img * spec["albedo"], 0)).resize(
                    (w * 2, h * 2), Image.Resampling.NEAREST
                ),
                (j * w * 2, top + 16),
            )
    out.mkdir(exist_ok=True, parents=True)
    canvas.save(out / "sponza-ddgi.png")
    lum = np.array([0.2126, 0.7152, 0.0722])
    valid = mask[4].ravel()[::17]
    refs = [r.reshape(-1, 3)[::17][valid].mean(0) @ lum for r in (ref(4, 1), ref(4, 0))]
    curves = {}
    for mode in modes:
        p = root / mode
        hist = np.fromfile(p / "response.bin", "<f4").reshape(1500, -1, 3)[:, valid]
        curve = hist.mean(axis=1) @ lum
        curves[mode] = curve
        start = float(curve[280:300].mean())
        end = float(curve[-20:].mean())
        gpu = np.genfromtxt(p / "frames.csv", delimiter=",", names=True)[
            "update_gpu_ms"
        ]
        raster = np.genfromtxt(p / "raster.csv", delimiter=",", names=True)[
            "offscreen_gpu_ms"
        ]
        result["motion"][mode] = dict(
            sampled_pixels=int(valid.sum()),
            before=start,
            late=end,
            at_240=float(curve[539]),
            t90_to_own_endpoint=response(curve[300:], start, end),
            t90_to_cycles_endpoint=response(curve[300:], start, refs[1]),
            cycles_lit=float(refs[0]),
            cycles_off=float(refs[1]),
            moving_update_ms=pair(gpu[120:180]),
            stable_update_ms=pair(gpu[220:290]),
            moving_offscreen_ms=pair(raster[120:180]),
            stable_offscreen_ms=pair(raster[220:290]),
            stationary_pixel_temporal_rms=float(
                np.sqrt(hist[260:300].var(axis=0).mean())
            ),
            moving_world_pixel_delta_p95=float(
                np.percentile(abs(np.diff(hist[119:180] @ lum, axis=0)), 95)
            ),
        )
        # World-space points remain fixed as the near cascade snaps over them.
        extent = np.array([12.0, 8.0, 10.0])
        counts = np.array([13, 9, 11])
        bias = 0.1 * np.min(extent / counts)
        step = (extent - 2 * bias) / (counts - 1)
        route = np.loadtxt(fixture / "route.txt")[119:180, :3]
        cells = np.sign(route) * np.floor(abs(route / step) + 0.5)
        fixed = points[4, :, :, 0, :3].reshape(-1, 3)[::17][valid]
        edge = np.clip(
            (
                (extent / 2 - abs(fixed[None, :, :] - cells[:, None, :] * step)) / step
            ).min(axis=2),
            0,
            1,
        )
        snap = np.any(np.diff(cells, axis=0) != 0, axis=1)
        changed = abs(np.diff(edge, axis=0)) > 0.1
        delta = abs(np.diff(hist[119:180] @ lum, axis=0))
        result["motion"][mode]["near_snap_frames"] = int(snap.sum())
        for group, select in [
            ("blend_weight_change", changed),
            ("stable_weight_on_snap", ~changed),
        ]:
            samples = delta[select & snap[:, None]]
            result["motion"][mode][group] = dict(
                samples=len(samples),
                p95=float(np.percentile(samples, 95)),
                maximum=float(samples.max()),
            )
    with (out / "sponza-ddgi-response.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["frame", "full", "budget"])
        writer.writerows(zip(range(1500), curves["full"], curves["budget"]))
    result["device"] = (root / "full/device.txt").read_text().splitlines()
    (out / "sponza-ddgi.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("runs", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    report(args.runs, args.output)
