"""Content-addressed motion objects for imported skeletons."""

import hashlib
import json
import struct

import numpy as np
from scipy.spatial.transform import Rotation


def compact(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def output(folder, kind, data):
    key = hashlib.sha256(data).hexdigest()
    path = folder / f"{key}.{kind}"
    if not path.is_file() or path.read_bytes() != data:
        path.write_bytes(data)
    return key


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
    translation, local = rig.local_pose(world, offsets)
    quat = (
        Rotation.from_matrix(local.reshape(-1, 3, 3))
        .as_quat(canonical=True)
        .reshape(frames, joints, 4)
    )
    # Remove numerical drift from rigidly inherited transforms.
    quat[np.abs(quat) < 1.0e-10] = 0
    translation = np.where(
        np.abs(translation - rig.rest_translation) < 1e-10, rig.rest_translation, translation
    )
    for j in range(joints):
        payload.extend(channel(translation[:, j], rig.rest_translation[j]))
        payload.extend(channel(quat[:, j], rig.rest_rotation[j]))
        payload.append(0)  # inherit imported scale
    return output(folder, "sclip", payload)
