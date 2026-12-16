"""Retarget by chain roles in a canonical, axis-independent bind space."""

from dataclasses import dataclass
import re

import numpy as np
from scipy.spatial.transform import Rotation

from scene import apply, normalize, rotation_between, transpose, yaw


def key(name):
    name = name.rsplit(":", 1)[-1].lower().removeprefix("mixamorig")
    if name.startswith("b_"):
        name = re.sub(r"_0\d+$", "", name[2:])
    # Normalize side markers without altering names such as 'lowerarm'.
    name = re.sub(r"^left(.+)", r"\1_l", name)
    name = re.sub(r"^right(.+)", r"\1_r", name)
    return re.sub("[^a-z0-9]", "", name)


@dataclass
class SkeletonProfile:
    chains: dict
    contacts: dict
    aim: dict

    @staticmethod
    def resolve(rig, recipe, sockets=None):
        """A chain is the complete path between two named joints. Exact
        overrides win over aliases. Ambiguities never pick an arbitrary bone."""
        auto = {}
        for i, name in enumerate(rig.names):
            auto.setdefault(key(name), []).append(i)

        def joint(spec):
            if isinstance(spec, str) and spec in rig.names:
                return rig.names.index(spec)
            choices = [spec] if isinstance(spec, str) else spec
            found = {j for name in choices for j in auto.get(key(name), [])}
            if len(found) != 1:
                raise ValueError(f"missing or ambiguous {choices}: {[rig.names[i] for i in found]}")
            return found.pop()

        chains = {}
        for role, endpoints in recipe["chains"].items():
            start, end = map(joint, endpoints)
            nodes = [end]
            while nodes[-1] != start:
                parent = rig.parents[nodes[-1]]
                if parent is None:
                    raise ValueError(f"{role}: endpoint is not a descendant")
                nodes.append(parent)
            chains[role] = nodes[::-1]
        if "body" not in chains:
            raise ValueError("missing body chain")
        contacts = {role: joint(name) for role, name in recipe.get("contacts", {}).items()}
        if any(
            role not in chains or chains[role][-1] != j or len(chains[role]) < 3
            for role, j in contacts.items()
        ):
            raise ValueError("contacts must end a chain of at least three joints")
        aim = {role: joint(name) for role, name in recipe.get("aim", {}).items()}
        # Runtime attachment points are single-joint paths, independent of the
        # mapping. A source need not have the target's fingers or equipment.
        for role, name in (sockets or {}).items():
            if not role or role in chains:
                raise ValueError(f"invalid or duplicate socket role: {role}")
            chains[role] = [joint(name)]
        return SkeletonProfile(chains, contacts, aim)


def fractions(points):
    lengths = np.linalg.norm(np.diff(points, axis=0), axis=1)
    if np.any(lengths < 1e-7):
        raise ValueError("zero length retarget segment")
    return np.r_[0.0, np.cumsum(lengths)] / lengths.sum()


def mix(a, b, weight):
    """Shortest arc between orientation arrays."""
    if weight == 0.0:
        return a
    delta = Rotation.from_matrix((transpose(a) @ b).reshape(-1, 3, 3)).as_rotvec()
    return a @ Rotation.from_rotvec(delta * weight).as_matrix().reshape(a.shape)


class RetargetMap:
    def __init__(self, source, target, source_profile, target_profile):
        self.source = source
        self.target = target
        self.src = SkeletonProfile.resolve(source, source_profile)
        self.dst = SkeletonProfile.resolve(target, target_profile)
        self.pivot = self.src.chains["body"][0]
        self.hip = self.dst.chains["body"][0]
        self.mapping = {}
        self.swing = {}
        if source_profile.get("family") != target_profile.get("family"):
            raise ValueError("incompatible skeleton families")
        if self.src.contacts.keys() != self.dst.contacts.keys():
            raise ValueError("contact roles differ")
        for role, dest in self.dst.chains.items():
            if role not in self.src.chains:
                raise ValueError(f"missing required source chain {role}")
            src = self.src.chains[role]
            if len(src) == 1 or len(dest) == 1:
                if len(src) != len(dest):
                    raise ValueError(f"{role}: incompatible point and chain")
                if dest[0] in self.mapping:
                    raise ValueError(f"{role}: duplicate point mapping")
                self.mapping[dest[0]] = (src[0], src[0], 0.0, np.eye(3))
                continue
            a, b = fractions(source.bind[src]), fractions(target.bind[dest])
            for i, bone in enumerate(dest[:-1]):
                # Equal-count chains keep hinges aligned. Unequal chains
                # distribute net model rotation along normalized arc length.
                x = a[i] if len(src) == len(dest) else b[i]
                j = min(len(a) - 2, np.searchsorted(a, x, side="right") - 1)
                t = (x - a[j]) / (a[j + 1] - a[j])
                sv = source.bind[src[j + 1]] - source.bind[src[j]]
                dv = target.bind[dest[i + 1]] - target.bind[bone]
                align = (
                    rotation_between(dv, sv)
                    if role in target_profile.get("align", [])
                    else np.eye(3)
                )
                if bone in self.mapping:
                    raise ValueError(f"{role}: joint assigned twice: {target.names[bone]}")
                self.mapping[bone] = (src[j], src[j + 1], t, align)
            align = np.eye(3)
            if role in self.dst.aim:
                # A motion capture wrist often has no fingers. In that case
                # extend the forearm's rest direction through the wrist.
                dv = target.bind[self.dst.aim[role]] - target.bind[dest[-1]]
                sv = source.bind[src[-1]] - source.bind[src[-2]]
                if role in self.src.aim:
                    sv = source.bind[self.src.aim[role]] - source.bind[src[-1]]
                align = rotation_between(dv, sv)
            if role in source_profile.get("end_correction", {}):
                angles = source_profile["end_correction"][role]
                align = Rotation.from_euler("xyz", angles, degrees=True).as_matrix() @ align
            if role in source_profile.get("swing", {}):
                angles = source_profile["swing"][role]
                rotation = Rotation.from_euler("xyz", angles, degrees=True).as_matrix()
                self.swing.update((j, rotation) for j in dest)
            self.mapping.setdefault(dest[-1], (src[-1], src[-1], 0.0, align))
        height = source.bind[self.pivot, 1]
        self.scale = target.bind[self.hip, 1] / height if height > 1e-6 else 1.0

    def _match_torso(self, motion, world):
        """Match the capture's hip-to-neck direction without tipping the hips.

        Opt-in body paths run from hips through the spine and neck to the head.
        Rotate the spine as a unit about its first joint. The neck, head and
        limbs keep their mapped model-space orientations.
        """
        src = self.src.chains["body"]
        dst = self.dst.chains["body"]
        if len(src) < 3 or len(dst) < 4:
            raise ValueError("torso alignment requires a neck and a movable target spine")
        axis = motion.positions[:, src[-2]] - motion.positions[:, src[0]]
        if np.any(np.linalg.norm(axis, axis=1) < 1e-6):
            raise ValueError("coincident source hips and neck")
        axis = normalize(axis)
        # The hip-to-first-joint offset is fixed by the pelvis. Intersect the
        # ray from the hips with the sphere traced by the neck about that joint.
        spine = dst[1:-2]
        base = apply(world[:, dst[0]], self.target.offsets[dst[1]])
        reach = apply(world[:, spine], self.target.offsets[dst[2:-1]]).sum(axis=1)
        along = (base * axis).sum(axis=1, keepdims=True)
        side = base - along * axis
        squared = (reach * reach - side * side).sum(axis=1, keepdims=True)
        forward = np.sqrt(np.maximum(squared, 0.0))
        if np.any(forward <= 0) or np.any(along + forward <= 0):
            raise ValueError("target spine cannot reach the source torso direction")
        correction = rotation_between(reach, forward * axis - side)
        world[:, spine] = correction[:, None] @ world[:, spine]

    def convert(self, motion, *, match_torso=False):
        if motion.rig is not self.source:
            raise ValueError("source hierarchy changed")
        n = len(motion.positions)
        r = np.empty((n, len(self.target.names), 3, 3))
        for i, (a, b, weight, align) in self.mapping.items():
            r[:, i] = mix(motion.rotations[:, a], motion.rotations[:, b], weight) @ align
            if i in self.swing:
                r[:, i] = self.swing[i] @ r[:, i]
        if match_torso:
            self._match_torso(motion, r)
        # Attach untracked children to the corrected parent orientation.
        for i, parent in enumerate(self.target.parents):
            if i not in self.mapping:
                r[:, i] = np.eye(3) if parent is None else r[:, parent]
        local = np.tile(self.target.offsets, (n, 1, 1))
        local[:, self.hip] += (
            motion.positions[:, self.pivot] - self.source.bind[self.pivot]
        ) * self.scale
        return r, local

    def pose_unmapped(self, world, local_angles):
        """Set local rotation vectors (degrees) on untracked joints only.

        Rebuild descendants from the final parent sample, including corrections
        and mirroring. This keeps a constant posture constant on disk.
        """
        if not local_angles:
            return
        indices = {name: j for j, name in enumerate(self.target.names)}
        rotations = {}
        for name, angles in local_angles.items():
            index = indices.get(name)
            if index is None or index in self.mapping:
                raise ValueError(f"expected an unmapped destination joint: {name}")
            if np.shape(angles) != (3,) or not np.isfinite(angles).all():
                raise ValueError(f"invalid local rotation vector: {name}")
            rotations[index] = Rotation.from_rotvec(angles, degrees=True).as_matrix()
        for i, parent in enumerate(self.target.parents):
            if i not in self.mapping:
                inherited = np.eye(3) if parent is None else world[:, parent]
                world[:, i] = inherited @ rotations[i] if i in rotations else inherited

    def pin(self, motion, r, local):
        """Transfer each contact's trajectory relative to its own limb root.
        Preserve segment lengths and bend side with an analytic two-link solve."""
        for role, end in self.dst.contacts.items():
            chain = self.dst.chains[role]
            src = self.src.chains[role]
            if len(chain) < 3 or end != chain[-1]:
                raise ValueError(f"expected an end effector for {role}")
            p = self.target.fk(r, local)
            a, b, c = chain[:3]
            s = self.src.contacts[role]
            source_reach = np.linalg.norm(np.diff(self.source.bind[src], axis=0), axis=1).sum()
            reach = np.linalg.norm(np.diff(self.target.bind[chain], axis=0), axis=1).sum()
            delta = motion.positions[:, s] - motion.positions[:, src[0]]
            goal = p[:, a] + delta * (reach / source_reach)
            if len(chain) > 3:
                # Keep the stance width and hock arrangement of the new animal.
                goal += (
                    self.target.bind[end]
                    - self.target.bind[a]
                    - (self.source.bind[s] - self.source.bind[src[0]]) * (reach / source_reach)
                )
            goal -= p[:, end] - p[:, c]
            solve_limb(p, r, (a, b, c), goal)


def solve_limb(p, r, chain, goal, hinge=None):
    """Rotate two rigid segments toward a reachable endpoint, keeping the end orientation."""
    a, b, c = chain
    u, v = p[:, b] - p[:, a], p[:, c] - p[:, b]
    axis = normalize(goal - p[:, a])
    upper, lower = np.linalg.norm(u, axis=1), np.linalg.norm(v, axis=1)
    length = np.clip(
        np.linalg.norm(goal - p[:, a], axis=1),
        abs(upper - lower) + 1e-6,
        upper + lower - 1e-6,
    )
    along = (upper**2 - lower**2 + length**2) / (2 * length)
    if hinge is None:
        side = u - (u * axis).sum(axis=1, keepdims=True) * axis
    else:
        side = np.cross(axis, hinge)
    side = np.where(
        np.linalg.norm(side, axis=1, keepdims=True) < 1.0e-7,
        np.cross(axis, [1.0, 0.0, 0.0]),
        side,
    )
    knee = (
        axis * along[:, None]
        + normalize(side) * np.sqrt(np.maximum(upper**2 - along**2, 0))[:, None]
    )
    r[:, a] = rotation_between(u, knee) @ r[:, a]
    r[:, b] = rotation_between(v, axis * length[:, None] - knee) @ r[:, b]


def extract_turn(motion, hip, left, right):
    """Split a curved path from an in-place pose, retaining signed revolutions."""
    across = motion.positions[:, left] - motion.positions[:, right]
    if np.any(np.linalg.norm(across[:, [0, 2]], axis=1) < 1e-6):
        raise ValueError("undefined heading")
    heading = np.unwrap(np.arctan2(-across[:, 2], across[:, 0]))
    trajectory = motion.positions[:, hip].copy()
    trajectory[:, 1] = 0.0
    basis = yaw(-heading)[:, None]
    motion.positions = apply(basis, motion.positions - trajectory[:, None])
    motion.rotations = basis @ motion.rotations
    return apply(basis[0, 0], trajectory - trajectory[0]), heading - heading[0]


def center_stride(motion, hip, left, right):
    """Remove horizontal travel and mean heading, retaining pelvis sway."""
    across = motion.positions[:, left] - motion.positions[:, right]
    basis = yaw(-np.arctan2(-across[:, 2].mean(), across[:, 0].mean()))
    p = motion.positions[:, hip].copy()
    trajectory = np.linspace(p[0], p[-1], len(p))
    trajectory[:, 1] = 0.0
    motion.positions = apply(basis, motion.positions - trajectory[:, None])
    motion.rotations = basis @ motion.rotations
    return apply(basis, trajectory - trajectory[0])


def seamless(world, offsets, overlap=6):
    """Fold the measured endpoint error into the final few samples."""
    n = min(overlap, len(world) - 1)
    delta = transpose(world[-1]) @ world[0]
    d = offsets[0] - offsets[-1]
    for i in range(n):
        weight = 0.5 - 0.5 * np.cos(np.pi * (i + 1) / n)
        offsets[-n + i] += d * weight
        world[-n + i] = world[-n + i] @ mix(np.broadcast_to(np.eye(3), delta.shape), delta, weight)


def mirror(rig, world, offsets):
    side = {name: i for i, name in enumerate(rig.names)}
    other = [
        (
            side.get(name[:-2] + ("_r" if name.endswith("_l") else "_l"), i)
            if name.endswith(("_l", "_r"))
            else i
        )
        for i, name in enumerate(rig.names)
    ]
    reflection = np.diag([-1.0, 1.0, 1.0])
    delta = offsets[:, other] - rig.offsets[other]
    return reflection @ world[:, other] @ reflection, rig.offsets + delta @ reflection
