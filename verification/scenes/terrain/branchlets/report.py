"""Compare readback against the flattened Studio mesh and report GPU draw time."""
from pathlib import Path
import sys

import numpy as np

ok = True
for sample in sys.argv[1:]:
    src = Path(sample)
    shots = np.memmap(src.with_suffix(".rgba"), mode="r", dtype=np.uint8,
                      shape=(2, 4, 1080, 1920, 4))
    times = np.loadtxt(src.with_suffix(".csv"), delimiter=",", skiprows=1)
    if (times.shape not in ((8, 6), (480, 6)) or not np.isfinite(times).all()
            or np.any(times[:, 2:] <= 0)):
        raise ValueError(f"missing GPU timestamps for {src.stem}")
    for i, d in enumerate((1.5, .61)):
        sub = times[times[:, 0] == d, 2:]
        if len(sub) != len(times) // 2:
            raise ValueError("incomplete pair of views")
        center = np.median(sub, axis=0)
        upper = np.percentile(sub, 95, axis=0)
        ref = shots[i, 0].astype("int16")
        coverage = ref[:, :, -1] > 0
        pixels = coverage.sum()
        errors = []
        for mode in range(1, 4):
            im = shots[i, mode]
            rgb = np.abs(im[:, :, :3] - ref[:, :, :3]).sum() / max(1, 3 * pixels)
            xor = np.count_nonzero((im[:, :, 3] > 0) != coverage) / max(1, pixels)
            errors.append((rgb, xor))
            if rgb > 0.5 or xor > .002 or pixels < 20000:
                ok = False
        print(src.stem, d, len(sub), pixels, "p50", " ".join(f"{t:.4f}" for t in center),
              "p95", " ".join(f"{t:.4f}" for t in upper),
              "mean error/xor", " ".join(f"{r:.4f}/{x:.6f}" for r,x in errors))
if not ok:
    raise SystemExit("image mismatch or empty frame")
