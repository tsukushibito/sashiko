"""Compare crowns on fixed, sunlit Studio views against the botanical master.

Requires Pillow and NumPy. Each subdirectory is a vegetation --clean --study
export. This checks relative coverage and a coarse spatial residual, not whether
the crowns look convincing. Inspect the images and a motion pass separately.
"""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image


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
    return mask.shape, int(mask.sum()), np.asarray(bins, dtype=np.int16)


def inspect(folder, view):
    reference = "day-master-whole" if view == "day" else f"{view}-master"
    shape, master, base = read_mask(folder / f"{reference}.png")
    for level in range(5):
        path = folder / f"{view}-{level}.png"
        current, covered, local = read_mask(path)
        if current != shape:
            raise ValueError(f"{path} uses a different image size")
        yield covered / master, np.abs(local - base).sum() / base.sum()


def report(root, names):
    worst = np.zeros((5, 2))
    for name in names:
        for view in ("day", "flank", "rear"):
            results = list(inspect(root / name, view))
            print(name, view, *[f"{a:.3f}/{e:.3f}" for a, e in results])
            for level, (area, error) in enumerate(results):
                worst[level] = np.maximum(worst[level], (abs(area - 1), error))
    print("largest absolute coverage difference / spatial residual",
          *[f"{a:.3f}/{e:.3f}" for a, e in worst])
    return worst


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("names", nargs="*", default=[
        "konara", "sugi-ravine", "arakashi", "yamatsutsuji"])
    cli.add_argument("--max-area-error", type=float)
    cli.add_argument("--max-residual", type=float)
    args = cli.parse_args()
    errors = report(args.root, args.names)
    for i, bound in enumerate([args.max_area_error, args.max_residual]):
        if bound is not None and not errors[:, i].max() <= bound:
            raise SystemExit(f"worst crown error exceeds {bound}")
