"""Compare matched 1080p Terrain Lab captures, highlighting lost local detail."""
import argparse
import json
from pathlib import Path

import cv2
import numpy as np

from check_ground import FRAMES


def read(path):
    image = cv2.imread(str(path))
    if image is None or image.shape != (1080, 1920, 3) or image.std() <= 2:
        raise ValueError(f"{path}: expected a non-empty 1080p image")
    return image, cv2.cvtColor(image, cv2.COLOR_BGR2GRAY).astype(np.float32)


def blur(image):
    return cv2.GaussianBlur(image, (11, 11), 1.5)


def contrast(residual):
    # Start at the bottom of the frame. An incomplete block at the top is ignored.
    h, w = (32 * (n // 32) for n in residual.shape)
    return residual[-h:, :w].reshape(h // 32, 32, w // 32, 32).std(axis=(1, 3))


def measure(a, b):
    u, v = blur(a), blur(b)
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    ssim = ((2 * u * v + c1) * (2 * (blur(a * b) - u * v) + c2)
            / ((u * u + v * v + c1) * (blur(a * a) - u * u + blur(b * b) - v * v + c2)))
    left, right = contrast(a - u), contrast(b - v)
    mask = left > 1.5
    ratio = right[mask] / left[mask]
    return dict(ssim=float(ssim.mean()), textured=int(mask.sum()),
                below_20=int((ratio < 0.2).sum()), below_45=int((ratio < 0.45).sum()))


def compare_hold(direct, paged, frame):
    """Same lower-left native crop as the close-up comparison video."""
    rows = []
    for elapsed in (0, 1, 10, 30, 60, 120):
        name = f"hold-{elapsed:03}.png" if elapsed else f"{frame:03}.png"
        a, b = (read(root / name)[1][648:, :960] for root in (direct, paged))
        ref = float((a - blur(a)).std())
        if ref <= 1.5:
            raise ValueError(f"{name}: insufficient reference detail")
        rows.append(dict(elapsed=elapsed, contrast_ratio=round(float((b - blur(b)).std()) / ref, 5),
                         **measure(a, b)))
    return rows


def compare(direct, paged, still=False):
    def indices(root):
        return tuple(sorted(int(p.stem) for p in root.glob("*.png")))

    frames = indices(direct)
    complete = frames == tuple(range(1, 242))
    valid = frames == (1,) if still else complete or frames == FRAMES
    if frames != indices(paged) or not valid:
        expected = "one 001.png" if still else "241 frames or a registered 10-frame subset"
        raise ValueError(f"expected {expected} in both directories")
    rows = []
    previous = None
    for n in frames:
        left, a = read(direct / f"{n:03}.png")
        right, b = read(paged / f"{n:03}.png")
        row = measure(a, b)
        row.update(frame=n, rgb_mae=float(cv2.absdiff(left, right).mean()))
        if complete and previous is not None:
            # Difference of signed frame-to-frame luma changes in each run.
            row["temporal_mae"] = float(np.abs((b - a) - previous).mean())
        previous = b - a
        rows.append(row)

    def average(key):
        return round(float(np.mean([r[key] for r in rows if key in r])), 5)

    def worst(key):
        samples = (r for r in rows if key in r)
        return [r["frame"] for r in sorted(samples, key=lambda r: -r[key])[:4]]

    lowest = min(rows, key=lambda r: r["ssim"])
    result = dict(frames=len(rows), rgb_mae=average("rgb_mae"), ssim=average("ssim"),
                  lowest_ssim=round(lowest["ssim"], 5), lowest_frame=lowest["frame"],
                  inspect_detail=worst("below_45"))
    for key in ("textured", "below_20", "below_45"):
        result[key] = sum(r[key] for r in rows)
    if complete:
        result["temporal_mae"] = average("temporal_mae")
        result["inspect_motion"] = worst("temporal_mae")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("direct", type=Path)
    parser.add_argument("paged", type=Path)
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("--still", action="store_true", help="compare two single-frame captures")
    scope.add_argument("--settle-at", type=int, help="compare the 960x432 crop on a frozen shot")
    args = parser.parse_args()
    cv2.setNumThreads(1)
    if args.settle_at is not None:
        result = compare_hold(args.direct, args.paged, args.settle_at)
    else:
        result = compare(args.direct, args.paged, args.still)
    print(json.dumps(result, indent=2))
