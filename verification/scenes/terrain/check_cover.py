"""Compare the five registered ground-cover surveys, independent of grading."""
import argparse
import json
from itertools import combinations
from pathlib import Path

import numpy as np
from PIL import Image

from check import difference, require
from check_ground import KEYS, survey

STYLES = ("meadow", "green", "dry", "moss", "litter")


def registered(root, header, rows):
    sequence = [[row[k] for k in (*KEYS, "pool", "trail_depth")] for row in rows]
    return (header["scene"], sequence, (root / "audio.f32").read_bytes())


def road_control(before, after):
    prior, old = survey(before)
    header, new = survey(after)
    require(all(h["camera"] == "Road" and h["shadows"] == "Vsm"
                and not h.get("ground_style") for h in (prior, header))
            and len(old) == 241 and old[119]["rain"] == 90, "expected automatic road surveys")
    require(registered(before, prior, old) == registered(after, header, new),
            "road: changed camera, water, light or sound")
    deltas = {}
    for n in (1, 120, 168, 241):
        with Image.open(before / f"{n:03}.png") as a, Image.open(after / f"{n:03}.png") as b:
            left, right = np.asarray(a, dtype=np.float32), np.asarray(b, dtype=np.float32)
            require(min(left.std(), right.std()) > 2, f"road: empty frame {n}")
            deltas[n] = float(difference(left, right))
    require(max(deltas.values()) <= 1, f"road: unexpected change {deltas}")
    return deltas


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path, nargs=5)
    parser.add_argument("--road", type=Path, nargs=2, metavar=("OLD", "NEW"))
    args = parser.parse_args()
    pictures = {}
    reference = None
    for root in args.runs:
        header, rows = survey(root)
        style = header["ground_style"]
        require(style in STYLES and style not in pictures, f"{root}: wrong or duplicate style")
        require(header["camera"] == "Meadow" and header["shadows"] == "Vsm"
                and len(rows) == 241 and rows[119]["rain"] == 90, f"{root}: not a storm survey")
        condition = registered(root, header, rows)
        if reference is None:
            reference = condition
        require(condition == reference, f"{root}: changed camera, water, light or sound")
        samples = {}
        for n in (1, 120, 168, 241):
            with Image.open(root / f"{n:03}.png") as frame:
                samples[n] = np.array(frame, dtype=np.float32)
            require(samples[n].std() > 2, f"{root}: empty image at {n}")
        require(difference(samples[1], samples[120]) > 1, f"{root}: unchanged during rain")
        pictures[style] = samples
    # Detect duplicate bindings. This is not an aesthetic score.
    diffs = {f"{a}/{b}": round(float(min(difference(pictures[a][n], pictures[b][n])
                                        for n in pictures[a])), 3)
             for a, b in combinations(STYLES, 2)}
    require(min(diffs.values()) > 1, "indistinguishable style pair")
    result = dict(minimum_rgb_mae=diffs, frames=len(rows), styles=STYLES)
    if args.road:
        result["road_rgb_mae"] = road_control(*args.road)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
