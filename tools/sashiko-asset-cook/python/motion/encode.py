"""Content-addressed geometry, rest hierarchy and selected animation tracks."""

import hashlib
import json
import struct

import numpy as np
from PIL import Image
from scipy.spatial.transform import Rotation

from scene import normalize, relative


def compact(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def output(folder, kind, data):
    key = hashlib.sha256(data).hexdigest()
    path = folder / f"{key}.{kind}"
    if not path.is_file() or path.read_bytes() != data:
        path.write_bytes(data)
    return key


def rest(folder, rig):
    joints = [
        {
            "name": name,
            "parent": p,
            "local": {"translation": offset.tolist(), "rotation": [0, 0, 0, 1], "scale": [1, 1, 1]},
        }
        for name, p, offset in zip(rig.names, rig.parents, rig.offsets.astype("<f4"))
    ]
    return output(folder, "srig", b"SKRIG001" + compact({"joints": joints}))


def channel(values, default):
    """Lossless at f32 precision. Skip rest channels and pack exact runs."""
    data = np.asarray(values, dtype="<f4")
    starts = np.r_[0, 1 + np.flatnonzero(np.any(data[:-1] != data[1:], axis=1))]
    if len(starts) == 1:
        if np.array_equal(data[0], np.asarray(default, dtype="<f4")):
            return b"\x00"
        return b"\x01" + data[0].tobytes()
    if len(starts) * (4 + data[0].nbytes) >= data.nbytes:
        return b"\x02" + data.tobytes()
    ends = np.r_[starts[1:], len(data)]
    return b"\x03" + b"".join(
        struct.pack("<I", b - a) + data[a].tobytes() for a, b in zip(starts, ends)
    )


def animation(folder, key, rig, world, offsets, looping, tracks, hz=60):
    frames, joints = world.shape[:2]
    if (
        frames < 1
        or joints != len(rig.names)
        or not (np.isfinite(world).all() and np.isfinite(offsets).all())
    ):
        raise ValueError("invalid pose array")
    timeline = compact(dict(frames=frames, hz=hz, looping=looping, tracks=tracks))
    payload = bytearray(
        struct.pack("<8s32sII", b"SKCLIP01", bytes.fromhex(key), joints, len(timeline))
    )
    payload.extend(timeline)
    local = relative(world, rig.parents)
    quat = (
        Rotation.from_matrix(local.reshape(-1, 3, 3))
        .as_quat(canonical=True)
        .reshape(frames, joints, 4)
    )
    # Remove numerical drift from rigidly inherited transforms.
    quat[np.abs(quat) < 1.0e-10] = 0
    for j in range(joints):
        payload.extend(channel(offsets[:, j], rig.offsets[j]))
        payload.extend(channel(quat[:, j], [0.0, 0.0, 0.0, 1.0]))
        payload.append(0)  # unit scale
    return output(folder, "sclip", payload)


def atlas(parts, path, tile=512):
    if all(max(part.color.size) <= 8 and part.color.getcolors(1) for part in parts):
        # Solid GLB materials only need their swatch and a filtering border.
        tile = 16
    n = int(np.ceil(np.sqrt(len(parts))))
    image = Image.new("RGBA", (n * tile, n * tile))
    result = []
    for i, part in enumerate(parts):
        x, y = tile * (i % n), tile * (i // n)
        color = part.color.resize((tile - 8, tile - 8), Image.Resampling.LANCZOS)
        padded = Image.fromarray(np.pad(np.asarray(color), ((4, 4), (4, 4), (0, 0)), "edge"))
        image.paste(padded, (x, y))
        result.append(([x + 4.5, y + 4.5] + part.uv.clip(0, 1) * (tile - 9)) / (n * tile))
    image.save(path, compress_level=9)
    return result


def normals_and_tangents(part):
    i = part.triangles
    a, b, c = part.points[i].transpose(1, 0, 2)
    normal = part.normals
    if normal is None:
        normal = np.zeros_like(part.points)
        np.add.at(normal, i, np.cross(b - a, c - a)[:, None, :])
    normal = normalize(normal)
    normal[np.linalg.norm(normal, axis=1) < 0.5] = [0.0, 1.0, 0.0]
    t = np.zeros_like(part.points)
    v = np.zeros_like(part.points)
    x, y, z = part.uv[i].transpose(1, 0, 2)
    u1, v1 = (y - x).T
    u2, v2 = (z - x).T
    sign = np.sign(u1 * v2 - u2 * v1)[:, None]
    np.add.at(t, i, (sign * ((b - a) * v2[:, None] - (c - a) * v1[:, None]))[:, None, :])
    np.add.at(v, i, (sign * ((c - a) * u1[:, None] - (b - a) * u2[:, None]))[:, None, :])
    t -= normal * (normal * t).sum(axis=1, keepdims=True)
    missing = np.linalg.norm(t, axis=1) < 1e-8
    t[missing] = np.cross(normal[missing], np.eye(3)[np.argmin(np.abs(normal[missing]), axis=1)])
    tangent = normalize(t)
    hand = np.where((np.cross(normal, tangent) * v).sum(axis=1) < 0.0, -1.0, 1.0)
    return normal, np.column_stack((tangent, hand))


def geometry(folder, key, rig, parts, texture):
    if not parts or len(rig.names) > 65536:
        raise ValueError("missing mesh or excessive palette")
    # A prepacked material set (matching color and normal atlases) already has final UVs.
    texcoords = atlas(parts, folder / texture) if texture else [part.uv for part in parts]
    dtype = np.dtype(
        [
            ("p", "<f4", 3),
            ("n", "<f4", 3),
            ("t", "<f4", 4),
            ("uv", "<f4", 2),
            ("j", "<u2", 4),
            ("w", "<f4", 4),
        ]
    )
    vertices, triangles = [], []
    offset = 0
    for part, uv in zip(parts, texcoords):
        if (
            part.joints.min() < 0
            or part.joints.max() >= len(rig.names)
            or part.weights.min() < 0
            or part.weights.sum(axis=1).min() <= 0
            or part.triangles.min() < 0
            or part.triangles.max() >= len(part.points)
        ):
            raise ValueError("invalid vertex influences or triangle")
        values = np.empty(len(part.points), dtype=dtype)
        values["p"], values["uv"] = part.points, uv
        values["n"], values["t"] = normals_and_tangents(part)
        values["j"] = part.joints
        values["w"] = part.weights / part.weights.sum(axis=1, keepdims=True)
        if not all(np.isfinite(values[f]).all() for f in values.dtype.names):
            raise ValueError("non-finite skinned vertex")
        vertices.append(values)
        triangles.append(part.triangles.astype("<u4") + offset)
        offset += len(values)
    triangles = np.concatenate(triangles)
    skin = bytearray(
        struct.pack(
            "<8s32sIII", b"SKMESH01", bytes.fromhex(key), offset, triangles.size, len(rig.names)
        )
    )
    skin.extend(np.concatenate(vertices).tobytes())
    skin.extend(triangles.tobytes())
    for j, p in enumerate(rig.bind):
        skin.extend(struct.pack("<I12f", j, *np.column_stack((np.eye(3), -p)).flatten()))
    return output(folder, "smesh", skin)
