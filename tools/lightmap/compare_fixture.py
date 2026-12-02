"""Export the M0 triangles as planar charts for both external lightmappers."""
import json
import os
import sys
from pathlib import Path

import numpy as np

from cycles_reference import FIXTURES, setup
from m0_baseline import export_scene


def charts(scene):
    result = []
    for mesh_index, mesh in enumerate(scene["meshes"]):
        by_normal = {}
        for triangle in np.asarray(mesh["triangles"]):
            normal = np.cross(triangle[1] - triangle[0], triangle[2] - triangle[0])
            normal /= np.linalg.norm(normal)
            by_normal.setdefault(tuple(normal.round(5)), []).extend(triangle.tolist())
        for normal, vertices in by_normal.items():
            points = np.array(vertices)
            axes = list(np.flatnonzero(np.abs(normal) < 0.001))
            if len(axes) != 2:
                raise ValueError("M0 expects axis-aligned charts")
            coords = points[:, axes].copy()
            if 2 in axes:
                coords[:, axes.index(2)] *= -1  # floor U = X, V = -Z
            extent = np.ptp(coords, axis=0)
            uv = (coords - coords.min(axis=0)) / extent
            is_floor = normal == (0, 1, 0) and np.max(abs(points[:, 1])) < 1e-6
            result.append(dict(name="floor" if is_floor else f"mesh{mesh_index}_{len(result)}",
                               vertices=vertices, normal=normal, uv=uv.tolist(), extent=extent.tolist(),
                               diffuse=mesh["diffuse"], emission=mesh["emission"]))
    if sum(c["name"] == "floor" for c in result) != 1:
        raise ValueError("missing or ambiguous floor")
    return result


if __name__ == "__main__":
    data = json.loads((FIXTURES / "scenes.json").read_text())
    scenes = {}
    for name, spec in data["scenes"].items():
        setup(data, spec, 1)
        scene = export_scene(spec, 1, 0.002)
        scenes[name] = dict(sky=scene["sky"], charts=charts(scene))
    Path(sys.argv[1]).write_text(json.dumps(scenes), encoding="utf-8")
    if sys.platform == "win32":
        os._exit(0)  # bpy 4.2 Windows teardown, as in cycles_reference.py
