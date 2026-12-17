"""Check the direct EON + GGX layer under uniform radiance and a collimated light."""

import argparse
import json
from pathlib import Path

import numpy as np

from reference import diffuse, geometry, specular, vector


def measure(order):
    nodes, weights = np.polynomial.legendre.leggauss(order)
    mu = (nodes + 1) / 2
    phi = (np.arange(4 * order) + 0.5) * (np.pi / (2 * order))
    directions = vector(np.arccos(mu[:, None]), phi)
    weight = (weights * mu * np.pi / (4 * order))[:, None, None]
    rows = []
    for angle in (0, 30, 60, 75, 85, 89):
        fixed = vector(np.radians(angle), 0)
        g = geometry(fixed, directions)
        reverse = geometry(directions, fixed)
        for spec in (0.35, 0.55, 0.79, 1.0):
            mirror = specular(g, 0.04, spec)
            for rough in sorted({0.0, 0.5, spec, 1.0}):
                white = diffuse("eon", g, 1.0, 0.04, rough, spec)
                swapped = diffuse("eon", reverse, 1.0, 0.04, rough, spec)
                dark = diffuse("eon", g, 0.2, 0.04, rough, spec)
                rows.append(
                    dict(
                        degrees=angle,
                        specular_roughness=spec,
                        diffuse_roughness=rough,
                        outgoing=float(np.sum(weight * (white + mirror))),
                        incoming=float(
                            np.sum(weight * (swapped + specular(reverse, 0.04, spec)))
                        ),
                        dark=float(np.sum(weight * (dark + mirror))),
                        reciprocity=float(np.max(abs(white - swapped))),
                    )
                )
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--order", type=int, default=192)
    args = parser.parse_args()
    values = measure(args.order)
    args.output.write_text(json.dumps(values, indent=2))
    error = max(abs(row[key] - 1) for row in values for key in ("incoming", "outgoing"))
    print("Worst white energy error:", error)
    if (
        not np.isfinite([list(row.values()) for row in values]).all()
        or error > 0.01
        or any(r["reciprocity"] > 1e-9 or not 0 <= r["dark"] <= 1 for r in values)
    ):
        raise SystemExit("Reflectance outside acceptance limits")
