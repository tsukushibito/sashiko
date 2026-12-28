"""Compare crowns on fixed, sunlit Studio views against the botanical master.

Requires Pillow and NumPy. Each subdirectory is a vegetation --clean --study
export. This checks relative coverage and a coarse spatial residual, not whether
the crowns look convincing. Inspect the images and a motion pass separately.
"""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image


LEVELS = 6


def read_mask(path):
    with Image.open(path) as image:
        # Exclude the receiver disk, projected shadow and foot of the bole.
        upper = image.crop((0, 0, image.width, round(image.height * 0.64)))
        pixels = np.asarray(upper.convert("RGB"), dtype=np.int16)
    mask = (np.ptp(pixels, axis=-1) > 22) | (pixels.sum(-1) < 519)
    if mask.sum() < 0.01 * mask.size or mask.mean() > 0.84:
        raise ValueError(f"{path} has no isolated crown")
    # Average over small blocks before comparison. A surviving leaf may cover
    # its missing neighbours without matching their individual pixel locations.
    area = Image.fromarray(mask.astype("uint8") * 255)
    bins = area.resize((40, 15), Image.Resampling.BOX)
    # Encoded display values, not a scene-linear irradiance measurement.
    luma = pixels[mask].mean(axis=0) @ (0.2126, 0.7152, 0.0722)
    return mask.shape, int(mask.sum()), np.asarray(bins, dtype=np.int16), luma


def inspect(folder, view):
    reference = "day-master-whole" if view == "day" else f"{view}-master"
    shape, master, base, _ = read_mask(folder / f"{reference}.png")
    for level in range(LEVELS):
        path = folder / f"{view}-{level}.png"
        current, covered, local, _ = read_mask(path)
        if current != shape:
            raise ValueError(f"{path} uses a different image size")
        yield covered / master, np.abs(local - base).sum() / base.sum()


def report(root, names):
    worst = np.zeros((LEVELS, 2))
    for name in names:
        for view in ("day", "flank", "rear"):
            results = list(inspect(root / name, view))
            print(name, view, *[f"{a:.3f}/{e:.3f}" for a, e in results])
            for level, (area, error) in enumerate(results):
                worst[level] = np.maximum(worst[level], (abs(area - 1), error))
    print("largest absolute coverage difference / spatial residual",
          *[f"{a:.3f}/{e:.3f}" for a, e in worst])
    return worst


def lighting(root, names):
    print("Mean display luma of covered pixels, master followed by LOD 0–5")
    for name in names:
        for view in ("day", "front", "side", "back"):
            paths = (root / name / f"{view}-{key}.png"
                     for key in ("master-whole", *range(LEVELS)))
            values = [read_mask(path)[3] for path in paths]
            print(name, view, *(f"{v:.2f}" for v in values))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("names", nargs="*", default=[
        "konara", "sugi-ravine", "arakashi", "yamatsutsuji"])
    cli.add_argument("--max-area-error", type=float)
    cli.add_argument("--max-residual", type=float)
    cli.add_argument("--lighting", action="store_true",
                     help="also compare each level under all four Studio lights")
    args = cli.parse_args()
    errors = report(args.root, args.names)
    if args.lighting:
        lighting(args.root, args.names)
    for i, bound in enumerate([args.max_area_error, args.max_residual]):
        if bound is not None and not errors[:, i].max() <= bound:
            raise SystemExit(f"worst crown error exceeds {bound}")
