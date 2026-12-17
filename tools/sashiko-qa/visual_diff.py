"""Compare two PNG images in sRGB byte space and package failures for inspection."""

import argparse
import json
from pathlib import Path
import sys

import numpy as np
from PIL import Image


def compare(baseline, candidate, output, channel=0, fraction=0.0):
    if not 0 <= channel <= 255 or not 0 <= fraction <= 1:
        raise ValueError("channel tolerance must be 0..255 and pixel fraction 0..1")
    with Image.open(baseline, formats=["PNG"]) as a, Image.open(candidate, formats=["PNG"]) as b:
        row = {"baseline_size": a.size, "candidate_size": b.size}
        diff = None
        if a.size != b.size:
            row.update(passed=False, reason="extent mismatch")
        else:
            delta = np.abs(
                np.asarray(a.convert("RGBA"), dtype=np.int16)
                - np.asarray(b.convert("RGBA"), dtype=np.int16)
            )
            pixel = delta.max(axis=2)
            changed = int(np.count_nonzero(pixel > channel))
            row.update(
                changed=changed, pixels=pixel.size, max_error=int(pixel.max()),
                passed=bool(changed <= fraction * pixel.size),
            )
            if not row["passed"]:
                diff = Image.fromarray(np.minimum(pixel * 8, 255).astype("uint8"))
        output.mkdir(parents=True, exist_ok=False)
        if not row["passed"]:
            for name, image in (("baseline", a), ("candidate", b), ("diff", diff)):
                if image is not None:
                    row[name] = name + ".png"
                    image.save(output / row[name])
    report = {
        "space": "sRGB byte channels including alpha",
        "channel_tolerance": channel,
        "allowed_changed_fraction": fraction,
        "frames": [row],
        "passed": row["passed"],
    }
    (output / "comparison.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    return row["passed"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    cmp = sub.add_parser("compare")
    for name in ("baseline", "candidate", "output"):
        cmp.add_argument(name, type=Path)
    cmp.add_argument("--channel-tolerance", type=int, default=0)
    cmp.add_argument("--changed-fraction", type=float, default=0.0)
    args = parser.parse_args()
    if not compare(
        args.baseline,
        args.candidate,
        args.output,
        args.channel_tolerance,
        args.changed_fraction,
    ):
        print(f"visual regression: {args.output/'comparison.json'}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
