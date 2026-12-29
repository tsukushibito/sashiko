"""Compare the Satoyama stream route across changes to visibility or pass layout."""
import argparse
import json
import math
from pathlib import Path

from ground_pages import summarize


def profiles(before, after, warmup):
    # A visibility or lighting change can legitimately alter draws and counters.
    # Never filter long frames or add percentiles from independent passes.
    a, b = (summarize([p], warmup, warmup + 600) for p in (before, after))
    if a["frames"] != 600 or b["frames"] != 600:
        raise ValueError("expected 600 measured frames in each trace")
    old, new = (s["ms"]["combined_gpu"]["p95"] for s in (a, b))
    # GPU timestamps are integral nanoseconds. Avoid a binary rounding
    # error at exactly +200,000 ns (e.g. 13.2 to 13.4 ms).
    delta = round(new * 1e6) - round(old * 1e6)
    return dict(before=a, after=b, delta_ms=delta / 1e6,
                within_background_budget=new <= 13.7 and delta <= 200_000)


def track(folder, count):
    with (folder / "grass.ndjson").open(encoding="utf-8") as stream:
        rows = [json.loads(line) for line in stream]
    if len(rows) != count:
        raise ValueError(f"{folder}: expected {count} camera samples")
    for n, row in enumerate(rows, 1):
        if row["frame"] != n or row["faults"]:
            raise ValueError(f"{folder}: invalid frame {n}")
    return rows


def paired_frames(before, after, gallery):
    count = 360 if gallery else 600
    a, b = track(before, count), track(after, count)
    for n, (first, second) in enumerate(zip(a, b, strict=True), 1):
        for key in ("eye", "pitch", "yaw", "sun", "sky_ev", "cloud_cover", "water_view", "water"):
            if first[key] != second[key]:
                raise ValueError(f"different {key} at frame {n}")
    numbers = range(60, 361, 60) if gallery else range(1, 601)
    for folder in (before, after):
        if {p.name for p in folder.glob("*.png")} != {f"{n:03}.png" for n in numbers}:
            raise ValueError(f"{folder}: incomplete or unexpected PNG sequence")
    return numbers


def differences(frames, continuous):
    import numpy as np

    previous = None
    absolute = square = changed = temporal = 0
    peak = (-1, None)
    count = 0
    for n, a, b in frames:
        if a.shape != b.shape or a.ndim != 3 or a.shape[2] != 3:
            raise ValueError(f"different or invalid RGB surfaces at frame {n}")
        if previous is not None and a.shape != previous.shape:
            raise ValueError(f"resolution changed at frame {n}")
        delta = np.subtract(b, a, dtype=np.int16)
        # abs((b[t]-b[t-1]) - (a[t]-a[t-1])) preserves direction.
        if continuous and previous is not None:
            temporal += int(np.abs(delta - previous).sum())
        error = np.abs(delta)
        absolute += int(error.sum())
        square += int(np.square(error, dtype=np.int32).sum(dtype=np.int64))
        pixels = int(np.count_nonzero((error > 8).any(axis=2)))
        changed += pixels
        if pixels > peak[0]:
            peak = (pixels, n)
        previous = delta
        count += 1
    if not count or continuous and count < 2:
        raise ValueError("insufficient frames")
    channels = previous.size
    total = count * channels
    return dict(frames=count, size=list(previous.shape[1::-1]), mae=absolute / total,
                psnr_db=10 * math.log10(255**2 * total / square) if square else None,
                fraction_over_8=3 * changed / total,
                worst_frame=peak[1], worst_fraction_over_8=3 * peak[0] / channels,
                temporal_mae=temporal / ((count - 1) * channels) if continuous else None)


def images(before, after, gallery):
    import numpy as np
    from PIL import Image

    def rgb(folder, n):
        with Image.open(folder / f"{n:03}.png") as image:
            if image.mode != "RGB":
                raise ValueError(f"{folder}: expected RGB capture at frame {n}")
            return np.asarray(image)

    numbers = paired_frames(before, after, gallery)
    return differences(((n, rgb(before, n), rgb(after, n)) for n in numbers), not gallery)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    visual = modes.add_parser("images", help="compare the 600-frame route or six gallery views")
    visual.add_argument("--gallery", action="store_true")
    timings = modes.add_parser("profiles", help="compare two frame profiles of the same workload")
    timings.add_argument("--fixed", action="store_true", help="600 warmup frames instead of 1200")
    timings.add_argument("--require-budget", action="store_true", help="apply the background p95 limits")
    for command in (visual, timings):
        command.add_argument("before", type=Path)
        command.add_argument("after", type=Path)
    args = parser.parse_args()
    if args.mode == "images":
        result = images(args.before, args.after, args.gallery)
    else:
        result = profiles(args.before, args.after, 600 if args.fixed else 1200)
    print(json.dumps(result, indent=2, allow_nan=False))
    if args.mode == "profiles" and args.require_budget and not result["within_background_budget"]:
        raise SystemExit("exceeded the stream background GPU p95 budget")


if __name__ == "__main__":
    main()
