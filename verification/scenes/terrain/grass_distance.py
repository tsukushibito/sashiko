"""Compare registered 1080p Terrain Lab shots without counting dark soil as a leaf mask."""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

# Half-open pixel bounds in the 1920 x 1080 captures of the small valley.
VIEWS = {
    "valley": {
        "bend": (428, 432, 678, 478),
        "bank": (935, 464, 1130, 516),
        "far": (675, 395, 928, 411),
        "middle": (170, 602, 630, 807),
        # Open strip below the tall clumps in the camera 5 summer/autumn shots.
        "short_grass": (1460, 612, 1640, 638),
    },
    "road": {
        "slope": (30, 458, 262, 493),
        "bank": (1110, 511, 1500, 557),
        "near": (805, 724, 1031, 887),
        "path": (505, 757, 699, 883),
    },
}


def load(path):
    with Image.open(path) as src:
        if src.size != (1920, 1080):
            raise ValueError(f"{path}: expected an uncropped 1920 x 1080 frame")
        return np.asarray(src.convert("RGB"), dtype=np.float32)


def luma(rgb):
    return .2126 * rgb[..., 0] + .7152 * rgb[..., 1] + .0722 * rgb[..., 2]


def green_share(rgb):
    return rgb[..., 1] / (rgb.sum(axis=2) + 1.)


def measure(frame, bounds, bare=None):
    x, y, right, bottom = bounds
    region = frame[y:bottom, x:right]
    border = frame[y-3:bottom+3, x-3:right+3]
    light = luma(region)
    neighborhoods = np.lib.stride_tricks.sliding_window_view(luma(border), (7, 7))
    local = np.median(neighborhoods, axis=(2, 3))
    # An absolute gate also rejects quantization noise in deep shade.
    dark = (light < .5 * local) & (local - light >= 18)
    result = {"dark_percent": float(dark.mean() * 100), "mean_luma": float(light.mean())}
    # At this scale the old colour steps cross several rows. Compare
    # within the crop only. This is contrast, not a vegetation count.
    if light.shape[0] > 4:
        result["vertical_contrast_4px"] = float(np.abs(light[4:] - light[:-4]).mean())
    if bare is not None:
        soil = bare[y:bottom, x:right]
        delta = green_share(region) - green_share(soil)
        # Includes projected ground cover as well as leaf geometry.
        result["greener_percent"] = float((delta > .035).mean() * 100)
        # Autumn blades and silver heads need not be greener than soil.
        # Use the same absolute gate as for specks. Shadows and changes
        # to lighting also register, so this is not a geometry mask.
        change = np.max(np.abs(region - soil), axis=2)
        result["changed_rgb_percent"] = float((change >= 18).mean() * 100)
    return {key: round(value, 3) for key, value in result.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("view", choices=VIEWS)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--without-grass", type=Path, help="same weather, viewpoint and frame")
    args = parser.parse_args()
    frames = {"before": load(args.before), "after": load(args.after)}
    bare = load(args.without_grass) if args.without_grass else None
    print(json.dumps({
        area: {key: measure(frame, bounds, bare) for key, frame in frames.items()}
        for area, bounds in VIEWS[args.view].items()
    }, indent=2))


if __name__ == "__main__":
    main()
