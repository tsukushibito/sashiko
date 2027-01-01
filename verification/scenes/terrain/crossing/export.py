"""Export the Satoyama part library from Blender in frame-local metres."""
import hashlib
from pathlib import Path
import struct
import sys

import bpy
import numpy as np


def order(obj):
    # Keep the solid before the separate binding, pins and anchor heads.
    label, _, *suffix = obj.name.split("_")
    layer = {"Cord": 1, "Pin": 1, "Crosspin": 1, "Anchor": 2}.get(label, 0)
    return obj["Profile"], layer, *(int(i) for i in suffix)


def unit(value):
    return value / max(np.sqrt(np.sum(value ** 2)), 1e-12)


def vertex(mesh, index, patch, profile, size):
    loop = mesh.loops[index]
    position = np.asarray(mesh.vertices[loop.vertex_index].co) / size
    normal = np.asarray(loop.normal)
    tangent = np.asarray(loop.tangent)
    sign = loop.bitangent_sign
    tangent = tangent - normal * (tangent @ normal)
    if np.linalg.norm(tangent) < 1e-6:
        axis = [0., 1., 0.] if abs(normal[1]) < .92 else [1., 0., 0.]
        tangent = np.cross(normal, axis)
        sign = 1.
    # The assembly scales each profile back up in its own basis.
    n = unit(normal * size)
    t = unit(tangent / size)
    uv = mesh.uv_layers["Fibre"].data[index].uv
    if not all(0. <= x <= 1. for x in uv) or patch not in range(4):
        raise ValueError(f"invalid timber surface in {mesh.name}")
    return struct.pack("<14f", *position[[1, 2, 0]], *n[[1, 2, 0]], *t[[1, 2, 0]],
                       sign, *uv, profile, patch)


def encode(objects):
    records = {}
    indices = []
    sizes = {}
    for obj in sorted(objects, key=order):
        profile = obj["Profile"]
        fit = tuple(obj["Fit_m"])
        if not 0 <= profile <= len(sizes) or profile > 255 or min(fit) <= 0:
            raise ValueError(f"invalid profile or nominal size in {obj.name}")
        if sizes.setdefault(profile, fit) != fit:
            raise ValueError(f"inconsistent nominal size in {obj.name}")
        size = np.asarray(fit)
        mesh = obj.data
        mesh.calc_loop_triangles()
        mesh.calc_tangents(uvmap="Fibre")
        for tri in mesh.loop_triangles:
            for i in tri.loops:
                data = vertex(mesh, i, tri.material_index, profile, size)
                indices.append(records.setdefault(data, len(records)))
    if not indices or len(indices) > 3 * 512_000:
        raise ValueError("empty or oversized timber library")
    header = struct.pack("<8sII", b"RMESH002", len(records), len(indices))
    return header + b"".join(records) + np.asarray(indices, dtype="<u4").tobytes()


if __name__ == "__main__":
    path = Path(sys.argv[sys.argv.index("--") + 1])
    data = encode(obj for obj in bpy.context.scene.objects if "Profile" in obj)
    with path.open("xb") as output:
        output.write(data)
    print(path, len(data), hashlib.sha256(data).hexdigest())
