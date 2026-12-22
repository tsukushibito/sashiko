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


def mask_contrast(patch, x, y):
    """Compare display levels across the old, screen-locked LOD mask."""
    height, width = patch.shape
    yy, xx = np.mgrid[y:y + height, x:x + width].astype(np.float32)
    # Same integer pixel coordinates as geometry/lod.hlsli. Average over
    # each half, so isolated leaves or small rounding differences do not
    # decide the result. Natural texture can also contribute to this gap.
    rank = np.modf(52.982 * np.modf(.06711 * xx + .00584 * yy)[0])[0]
    return float(abs(patch[rank < .5].mean() - patch[rank >= .5].mean()))


def compare(inside, outside):
    check_lighting(inside, outside, boundary=True)
    a, b = luma(load(inside)), luma(load(outside))
    # Compare the swept shadow, plus a sunlit strip of the same trail.
    # The latter tracks the underlying change from camera translation.
    result = {name: difference(a[450:575, x:x + 150], b[450:575, x:x + 150])
              for name, x in (("shadow", 969), ("path", 1135))}
    # Open edge of the stand across the trail. A coverage change can
    # leave the mean unchanged while the mask itself becomes visible.
    result["verge"] = {
        view: {"mask_contrast": mask_contrast(frame[308:356, 1232:1280], 1232, 308),
               "mean_luma": float(frame[308:356, 1232:1280].mean())}
        for view, frame in (("inside", a), ("outside", b))
    }
    return result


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
