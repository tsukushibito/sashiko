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
    # Camera 19. The bottom patch is open soil beyond the visible stems.
    "verge": {
        "foliage": (748, 110, 1057, 270),
        "stems_and_soil": (748, 430, 1057, 649),
        "path": (748, 886, 1057, 1024),
    },
    # Camera 17, 30 cm above ground.
    "thicket": {
        "near_blade": (965, 297, 1050, 619),
        "lower_leaves": (570, 684, 1160, 967),
    },
    # Camera 18, autumn at 15:10. These crops include the background
    # between the fine strands. They are not estimates of organ coverage.
    "backlight": {
        "central_plume": (614, 350, 660, 475),
        "leaves": (813, 860, 1153, 1010),
        "cliff": (1500, 169, 1720, 352),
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
    # Display levels (sRGB), not scene-referred exposure or illuminance.
    low, high = np.percentile(light, [10, 90])
    result.update(p10_luma=float(low), p90_luma=float(high),
                  near_black_percent=float((region.max(axis=2) <= 5).mean() * 100),
                  near_white_percent=float((region.min(axis=2) >= 250).mean() * 100))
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


def check_lighting(before, after, *, changed_casters=False, boundary=False):
    """Require matching frame histories, including the light-based meter."""
    if before.name != after.name or not before.stem.isdecimal():
        raise ValueError("expected the same numbered frame from both captures")
    target = int(before.stem)
    if target < 1:
        raise ValueError("expected a positive frame number")
    for path in (before, after):
        if not (path.parent / "grass.ndjson").is_file():
            raise ValueError(f"{path}: missing grass.ndjson")
    with (before.parent / "grass.ndjson").open() as ref, (after.parent / "grass.ndjson").open() as new:
        for frame in range(1, target + 1):
            a, b = json.loads(next(ref, "null")), json.loads(next(new, "null"))
            if not a or not b or a.get("frame") != frame or b.get("frame") != frame:
                raise ValueError(f"missing or out-of-order frame {frame}")
            if any(a.get(key) is None for key in ("eye", "sun", "cloud_cover", "sky_ev")):
                raise ValueError(f"frame {frame} needs a capture with --sky-exposure")
            if a.get("faults") != 0 or b.get("faults") != 0:
                raise ValueError(f"capture faults at frame {frame}")
            if changed_casters or boundary:
                for row in (a, b):
                    for key in ("shadow_instances", "shadow_triangles"):
                        if row.pop(key, 0) <= 0:
                            raise ValueError(f"no grass casters at frame {frame}")
            if boundary:
                # Only the registered 2 mm camera translation is allowed.
                x, y, z = a["eye"]
                other = b.get("eye", [])
                if (len(other) != 3 or [x, y] != other[:2] or x != -4.25
                        or abs(z - 8.599073) > .00001 or abs(other[2] - z - .002) > .00001
                        or abs(a.get("yaw", 0) + .22) > .00001
                        or abs(a.get("pitch", 0) + .34) > .00001):
                    raise ValueError(f"expected inside/outside at frame {frame}")
                del a["eye"], b["eye"]
            if a != b:
                keys = sorted(k for k in a.keys() | b.keys() if k not in a or k not in b or a[k] != b[k])
                raise ValueError(f"frame {frame} differs in {', '.join(keys)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("view", choices=VIEWS)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--without-grass", type=Path, help="same weather, viewpoint and frame")
    checks = parser.add_mutually_exclusive_group()
    checks.add_argument("--check-lighting", action="store_true",
                        help="check grass.ndjson through both numbered frames, including sky EV")
    checks.add_argument("--changed-casters", action="store_true",
                        help="check lighting and pose, allowing different positive caster counts")
    args = parser.parse_args()
    if args.check_lighting or args.changed_casters:
        check_lighting(args.before, args.after, changed_casters=args.changed_casters)
    frames = {"before": load(args.before), "after": load(args.after)}
    bare = load(args.without_grass) if args.without_grass else None
    print(json.dumps({
        area: {key: measure(frame, bounds, bare) for key, frame in frames.items()}
        for area, bounds in VIEWS[args.view].items()
    }, indent=2))


if __name__ == "__main__":
    main()
