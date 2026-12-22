"""Compare matched 1080p Terrain Lab captures, highlighting lost local detail."""
import argparse
import json
from pathlib import Path

import cv2
import numpy as np

from check_ground import FRAMES


RECOVERY_MAE = 0.5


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


def settling(errors):
    # The reference image can't demonstrate that we converged to itself.
    last = max((i for i, error in enumerate(errors) if error > RECOVERY_MAE), default=-1)
    return dict(stable_from=last + 1 if last + 1 < len(errors) else None,
                rgb_mae=[round(v, 5) for v in errors])


def recovery(root, frame, reference):
    """Compare the landing and 119 subsequent frames with this run's own frozen endpoint."""
    if frame < 1:
        raise ValueError("expected a positive landing frame")
    full, near = [], []
    for elapsed in range(120):
        name = f"hold-{elapsed:03}.png" if elapsed else f"{frame:03}.png"
        delta = cv2.absdiff(read(root / name)[0], reference)
        full.append(float(delta.mean()))
        near.append(float(delta[648:, :960].mean()))
    return dict(full=settling(full), near=settling(near))


def compare_recovery(before, after, frame):
    # A fast return to a different endpoint is not evidence of matching detail.
    left, a = read(before / "hold-120.png")
    right, b = read(after / "hold-120.png")
    return dict(landing=frame, reference=120, tolerance=RECOVERY_MAE,
                before=recovery(before, frame, left), after=recovery(after, frame, right),
                endpoint=dict(rgb_mae=float(cv2.absdiff(left, right).mean()), **measure(a, b)))


def comparison_frames(direct, paged, still, motion_through):
    if motion_through is not None:
        if motion_through < 1:
            raise ValueError("expected a positive final frame")
        # Sample at 10 Hz on the 60 Hz route. Ignore any frozen hold-*.png.
        return range(1, motion_through + 1, 6), False

    def indices(root):
        return tuple(sorted(int(p.stem) for p in root.glob("*.png")))

    frames = indices(direct)
    complete = frames == tuple(range(1, 242))
    valid = frames == (1,) if still else complete or frames == FRAMES
    if frames != indices(paged) or not valid:
        expected = "one 001.png" if still else "241 frames or a registered 10-frame subset"
        raise ValueError(f"expected {expected} in both directories")
    return frames, complete


def bottom_detail(gray):
    residual = gray - cv2.GaussianBlur(gray, (0, 0), 2.0)
    return float(residual[-236:].std())


def compare(direct, paged, still=False, motion_through=None):
    frames, complete = comparison_frames(direct, paged, still, motion_through)
    rows = []
    previous = None
    for n in frames:
        left, a = read(direct / f"{n:03}.png")
        right, b = read(paged / f"{n:03}.png")
        row = measure(a, b)
        row.update(frame=n, rgb_mae=float(cv2.absdiff(left, right).mean()))
        if motion_through is not None:
            ref = bottom_detail(a)
            # A smooth patch (e.g. water) still counts towards SSIM.
            # Only form a ratio where the reference has measurable detail.
            if ref > 1.5:
                row["bottom_ratio"] = bottom_detail(b) / ref
        if complete:
            # Difference of signed frame-to-frame luma changes in each run.
            delta = b - a
            if previous is not None:
                row["temporal_mae"] = float(np.abs(delta - previous).mean())
            previous = delta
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
    if motion_through is not None:
        detailed = [r for r in rows if "bottom_ratio" in r]
        weakest = min(detailed, key=lambda r: r["bottom_ratio"], default=None)
        result.update(bottom_samples=len(detailed),
                      lowest_bottom_ratio=round(weakest["bottom_ratio"], 5) if weakest else None,
                      lowest_bottom_frame=weakest["frame"] if weakest else None)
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
    scope.add_argument("--recovery-at", type=int, help="measure recovery after a cut with --all-frames")
    scope.add_argument("--motion-through", type=int, help="compare every sixth frame from 1 through N")
    args = parser.parse_args()
    cv2.setNumThreads(1)
    if args.recovery_at is not None:
        result = compare_recovery(args.direct, args.paged, args.recovery_at)
    elif args.settle_at is not None:
        result = compare_hold(args.direct, args.paged, args.settle_at)
    else:
        result = compare(args.direct, args.paged, args.still, args.motion_through)
    print(json.dumps(result, indent=2))
