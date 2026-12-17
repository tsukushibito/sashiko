"""Compare different packed UVs at the same triangle points on Stanford Lucy."""
import hashlib
import json

import numpy as np


class LucySurface:
    def __init__(self, inputs, reference, expected_uv_hash):
        self.mesh, = [i for i, mesh in enumerate(inputs["meshes"]) if "bake_uv" in mesh]
        uv = np.asarray(inputs["meshes"][self.mesh]["bake_uv"], dtype="<f4")
        if hashlib.sha256(uv.tobytes()).hexdigest() != expected_uv_hash:
            raise ValueError("Lucy topology/UV order differs from Cycles reference")
        self.uv = uv.reshape(-1, 3, 2)
        h, w = reference.shape[:2]
        owner = np.full((h, w), -1)
        weights = np.zeros((h, w, 3))
        for i, tri in enumerate(self.uv):
            points = tri.astype(float) * [w, h] - 0.5
            x0, y0 = np.maximum(0, np.ceil(points.min(axis=0)).astype(int))
            x1, y1 = np.minimum([w-1, h-1], np.floor(points.max(axis=0)).astype(int))
            if x1 < x0 or y1 < y0:
                continue
            a, b = points[1:] - points[0]
            det = np.cross(a, b)
            if abs(det) < 1e-12:
                continue
            y, x = np.mgrid[y0:y1+1, x0:x1+1]
            offset = np.stack((x, y), axis=-1) - points[0]
            u, v = np.cross(offset, b)/det, np.cross(a, offset)/det
            bary = np.stack((1-u-v, u, v), axis=-1)
            inside = bary.min(axis=-1) > 1e-6  # Discard ambiguous shared edges.
            y, x = y[inside], x[inside]
            if np.any(owner[y, x] >= 0):
                raise ValueError("overlapping Lucy reference UVs")
            owner[y, x] = i
            weights[y, x] = bary[inside]
        self.mask = (owner >= 0) & (reference[:, :, 3] > 0.99)
        self.ids = owner[self.mask]
        self.weights = weights[self.mask, :, None]
        self.reference = reference[self.mask, :3]
        if not self.ids.size:
            raise ValueError("no covered Lucy surface receivers")

    def coordinates(self, backend, folder, meta):
        if backend == "sashiko":
            triangles = np.full(self.uv.shape, np.nan)
            for chart in json.loads((folder / "mapping.json").read_bytes()):
                if chart["mesh"] == self.mesh:
                    first = chart["first_triangle"]
                    triangles[first:first+len(chart["uv"])] = chart["uv"]
        elif backend == "glim":
            triangles = np.load(folder / "lucy-uv.npy").reshape(self.uv.shape)
        else:
            rect = np.array(meta["lucy_mapping"]["rect"])
            triangles = rect[:2] + self.uv * rect[2:]
        if not np.isfinite(triangles).all() or np.any((triangles < 0) | (triangles > 1)):
            raise ValueError("invalid Lucy atlas mapping")
        return (triangles[self.ids] * self.weights).sum(axis=1)

    def compare(self, folder, signals):
        indirect = signals["indirect"] if "indirect" in signals else signals["full"] - signals["direct"]
        delta = indirect - self.reference
        image = np.full((*self.mask.shape, 3), np.nan, dtype="<f4")
        image[self.mask] = delta
        np.save(folder / "lucy-surface-minus-cycles.npy", image)
        return dict(texels=int(self.ids.size), rgb_mae=float(abs(delta).mean()),
                    p95_max_channel=float(np.percentile(abs(delta).max(axis=1), 95)))
