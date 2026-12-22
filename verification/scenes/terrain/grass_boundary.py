"""Registered summer grass shadow step across the old 4.5 m cutoff (15:10)."""
import argparse
import json
from pathlib import Path

import numpy as np

from grass_distance import check_lighting, load, luma


def difference(a, b):
    delta = np.abs(a - b)
    return {"mean_abs_delta": float(delta.mean()),
            "changed_over_20_percent": float(100 * (delta > 20).mean()),
            "inside_mean": float(a.mean()), "outside_mean": float(b.mean())}


def compare(inside, outside):
    check_lighting(inside, outside, boundary=True)
    a, b = luma(load(inside)), luma(load(outside))
    # Compare the swept shadow, plus a sunlit strip of the same trail.
    # The latter tracks the underlying change from camera translation.
    return {name: difference(a[450:575, x:x + 150], b[450:575, x:x + 150])
            for name, x in (("shadow", 969), ("path", 1135))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("old_inside", "old_outside", "new_inside", "new_outside"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    check_lighting(args.old_inside, args.new_inside, changed_casters=True)
    check_lighting(args.old_outside, args.new_outside, changed_casters=True)
    print(json.dumps(dict(before=compare(args.old_inside, args.old_outside),
                          after=compare(args.new_inside, args.new_outside)), indent=2))


if __name__ == "__main__":
    main()
