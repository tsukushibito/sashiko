"""Canonical import space: metres, Y up, +Z forward, +X actor's left.

Use bind-space positions and model-space rotation deltas. A source bone's
local axes then never leak into another skeleton. Skin transforms are
delta rotations about the model-space bind positions.
"""

from dataclasses import dataclass

import numpy as np
from scipy.spatial.transform import Rotation


def normalize(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def apply(r, v):
    return (r @ np.asarray(v)[..., None])[..., 0]


def transpose(r):
    return np.swapaxes(r, -2, -1)


def yaw(angle):
    return Rotation.from_euler("y", angle).as_matrix()


def rotation_between(a, b):
    a, b = np.broadcast_arrays(normalize(a), normalize(b))
    axis = np.cross(a, b)
    dot = (a * b).sum(axis=-1)
    # Pick a reproducible bend axis for the exact half-turn.
    perp = np.cross(a, np.eye(3)[np.argmin(np.abs(a), axis=-1)])
    axis = np.where(
        ((dot < 0) & (np.linalg.norm(axis, axis=-1) < 1e-9))[..., None], normalize(perp), axis
    )
    angle = np.arccos(np.clip(dot, -1, 1))
    v = normalize(axis) * angle[..., None]
    return Rotation.from_rotvec(v.reshape(-1, 3)).as_matrix().reshape(v.shape[:-1] + (3, 3))


def relative(world, parents):
    local = world.copy()
    for i, p in enumerate(parents):
        if p is not None:
            local[:, i] = transpose(world[:, p]) @ world[:, i]
    return local


@dataclass
class Rig:
    names: list
    parents: list
    bind: np.ndarray

    def __post_init__(self):
        if (
            not self.names
            or not all(isinstance(n, str) and n for n in self.names)
            or len(set(self.names)) != len(self.names)
            or len(self.names) != len(self.parents)
            or self.bind.shape != (len(self.names), 3)
            or not np.isfinite(self.bind).all()
            or any(p is not None and not 0 <= p < i for i, p in enumerate(self.parents))
        ):
            raise ValueError("invalid skeleton or parent order")
        self.offsets = self.bind.copy()
        for i, parent in enumerate(self.parents):
            if parent is not None:
                self.offsets[i] -= self.bind[parent]

    def fk(self, rotations, offsets=None):
        local = self.offsets if offsets is None else offsets
        result = np.broadcast_to(local, rotations.shape[:2] + (3,)).copy()
        for i, p in enumerate(self.parents):
            if p is not None:
                result[:, i] = result[:, p] + apply(rotations[:, p], result[:, i])
        return result


@dataclass
class ImportedRig(Rig):
    rest_translation: np.ndarray
    rest_rotation: np.ndarray
    rest_scale: np.ndarray
    axes: np.ndarray

    @classmethod
    def from_rest(cls, data):
        """Keep the imported joint frames alongside the axis-independent rig."""
        joints = data["joints"]
        parents = [j["parent"] for j in joints]
        local = [j["local"] for j in joints]
        t, q, s = (np.array([v[k] for v in local], float)
                   for k in ("translation", "rotation", "scale"))
        rotations = Rotation.from_quat(q).as_matrix()
        linear = rotations * s[:, None, :]
        bind = t.copy()
        for i, p in enumerate(parents):
            if p is not None:
                bind[i] = bind[p] + linear[p] @ t[i]
                rotations[i] = rotations[p] @ rotations[i]
                linear[i] = linear[p] @ linear[i]
        return cls([j["name"] for j in joints], parents, bind, t, q, s, rotations)

    def local_pose(self, world, offsets):
        """Undo each posed parent's basis, including inherited scale."""
        rotation = relative(world @ self.axes, self.parents)
        linear = rotation * self.rest_scale[:, None, :]
        translation = offsets.copy()
        for i, p in enumerate(self.parents):
            if p is not None:
                displacement = apply(world[:, p], offsets[:, i])
                translation[:, i] = apply(np.linalg.inv(linear[:, p]), displacement)
                linear[:, i] = linear[:, p] @ linear[:, i]
        return translation, rotation


@dataclass
class Motion:
    rig: Rig
    positions: np.ndarray
    rotations: np.ndarray
    hz: int

    def __post_init__(self):
        expected = (len(self.positions), len(self.rig.names), 3)
        if (
            self.hz <= 0
            or not len(self.positions)
            or self.positions.shape != expected
            or self.rotations.shape != (*expected, 3)
            or not np.isfinite(self.positions).all()
            or not np.isfinite(self.rotations).all()
        ):
            raise ValueError("invalid motion samples")

    def section(self, start, end):
        if not 0 <= start < end <= len(self.rotations):
            raise ValueError("motion trim outside source")
        return Motion(
            self.rig, self.positions[start:end].copy(), self.rotations[start:end].copy(), self.hz
        )
