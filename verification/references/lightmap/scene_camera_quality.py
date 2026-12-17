"""Compare renderer PNGs with two linear Cycles EXRs under the same display transform."""

import argparse
import json
import os
from pathlib import Path

import numpy as np
from PIL import Image


def display_agx(hdr, lut, exposure):
    matrix = np.array(
        [
            [0.55946305, 0.30477581, 0.13581294],
            [0.07623326, 0.78795240, 0.13577485],
            [0.06553751, 0.16454273, 0.76974153],
        ],
        dtype=np.float32,
    )
    coord = np.clip((np.log2(np.maximum(hdr @ matrix.T * exposure, 1e-10)) + 12.47393) / 25, 0, 1) * 56
    base = np.minimum(coord.astype(int), 55)
    frac = coord - base
    order = np.argsort(-frac, axis=-1)
    w = np.take_along_axis(frac, order, axis=-1)
    axes = np.eye(3, dtype=int)

    def sample(indices):
        return lut[indices[..., 2], indices[..., 1], indices[..., 0], :3]

    tone = (
        sample(base) * (1 - w[..., 0:1])
        + sample(base + axes[order[..., 0]]) * (w[..., 0:1] - w[..., 1:2])
        + sample(base + 1 - axes[order[..., 2]]) * (w[..., 1:2] - w[..., 2:3])
        + sample(base + 1) * w[..., 2:3]
    )
    linear = np.maximum(tone, 0) ** 2.4
    srgb = np.where(linear <= 0.0031308, 12.92 * linear, 1.055 * linear ** (1 / 2.4) - 0.055)
    return np.rint(255 * np.clip(srgb, 0, 1)).astype(np.uint8)


def region_contrast(error, mask, capture_size, regions):
    """Mean absolute error in signed RGB differences at 1, 2 and 4 reference pixels."""
    height, width = mask.shape
    sx, sy = width / capture_size[0], height / capture_size[1]
    scores = {}
    for name, (x, y, w, h) in regions.items():
        if min(x, y) < 0 or min(w, h) <= 0 or x + w > capture_size[0] or y + h > capture_size[1]:
            raise ValueError(f"region outside the source capture: {name}")
        rows = slice(round(y * sy), round((y + h) * sy))
        cols = slice(round(x * sx), round((x + w) * sx))
        losses = []
        for axis in (0, 1):
            residual = np.moveaxis(error[rows, cols], axis, 0)
            covered = np.moveaxis(mask[rows, cols], axis, 0)
            for lag in (1, 2, 4):
                valid = covered[lag:] & covered[:-lag]
                if not valid.any():
                    raise ValueError(f"region lacks covered pairs at lag {lag}: {name}")
                losses.append(np.abs((residual[lag:] - residual[:-lag])[valid]).mean())
        scores[name] = float(np.mean(losses))
    return scores


def compare(args):
    os.environ["OPENCV_IO_ENABLE_OPENEXR"] = "1"
    import cv2

    frames = []
    for path in args.exr:
        image = cv2.imread(str(path), cv2.IMREAD_UNCHANGED)
        if image is None or image.shape[-1] != 4 or not np.isfinite(image).all():
            raise ValueError(f"invalid linear RGBA reference {path}")
        frames.append(image[..., [2, 1, 0, 3]])
    a, b = frames
    mask = np.minimum(a[..., 3], b[..., 3]) >= 0.999
    if not mask.any():
        raise ValueError("no fully covered pixels")
    lut = np.fromfile(args.package / "agx-base.rgba16f", "<f2").reshape(57, 57, 57, 4).astype(np.float32)

    def receipt(path):
        data = json.loads(path.with_suffix(".display.json").read_bytes())
        if data["curve"] != "agx":
            raise ValueError("comparison requires AgX")
        return data["capture"]["effective_scale"]

    exposure = receipt(args.capture)
    ref = display_agx((a[..., :3] + b[..., :3]) * 0.5, lut, exposure)

    def delta(x, y):
        return x.astype(float) - y.astype(float)

    seeds = [display_agx(frame[..., :3], lut, exposure) for frame in frames]
    noise = delta(*seeds)
    result = dict(
        pixel_count=int(mask.sum()),
        coverage=float(mask.mean()),
        exposure_scale=exposure,
        cycles_half_seed_mae=float(abs(noise[mask]).mean() * 0.5),
    )
    if args.images:
        args.images.mkdir(parents=True, exist_ok=True)
        Image.fromarray(np.where(mask[..., None], ref, 0)).save(args.images / "cycles.png")
    for label, path in (("area", args.capture), ("control", args.control)):
        if path is None:
            continue
        if not np.isclose(receipt(path), exposure, rtol=1e-6, atol=0):
            raise ValueError("exposures differ")
        with Image.open(path) as src:
            capture_size = src.size
            image = np.array(
                src.convert("RGB").resize((ref.shape[1], ref.shape[0]), Image.Resampling.LANCZOS)
            )
        error = delta(image, ref)
        result[label] = dict(
            mae=float(abs(error[mask]).mean()),
            mae_per_seed=[float(abs(delta(image, seed)[mask]).mean()) for seed in seeds],
            bias=float(error[mask].mean()),
            p95_max_rgb=float(np.percentile(abs(error[mask]).max(axis=1), 95)),
        )
        if regions := getattr(args, "regions", None):
            result[label]["contrast"] = region_contrast(error, mask, capture_size, regions)
        if args.images:
            Image.fromarray(np.where(mask[..., None], image, 0)).save(args.images / (label + ".png"))
            if label == "area":
                Image.fromarray(
                    np.where(mask[..., None], np.minimum(abs(error) * 4, 255), 0).astype(np.uint8)
                ).save(args.images / "error.png")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("capture", type=Path)
    parser.add_argument("exr", type=Path, nargs=2)
    parser.add_argument("--control", type=Path)
    parser.add_argument("--images", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--regions", type=Path, help="JSON map of names to [x, y, width, height] in capture pixels")
    args = parser.parse_args()
    if args.regions:
        args.regions = json.loads(args.regions.read_bytes().decode("utf-8-sig"))
    payload = json.dumps(compare(args), indent=2, allow_nan=False)
    if args.output:
        args.output.write_text(payload + "\n", encoding="utf-8")
    else:
        print(payload)
