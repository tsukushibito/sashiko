"""Offline gait edits on the target skeleton, before contact windows are measured."""

import numpy as np
from scipy.interpolate import CubicSpline
from scipy.spatial.transform import Rotation

from retarget import mirror, mix
from scene import normalize


def mirror_blend(rig, world, offsets, weight, alternating):
    """Soften an asymmetric rest pose, or combine corresponding left and right steps."""
    if not 0 <= weight <= 1 or (alternating and len(world) % 2):
        raise ValueError("expected a mirror blend weight and two equal steps")
    other, delta = mirror(rig, world, offsets)
    shift = len(world) // 2 if alternating else 0
    return (
        mix(world, np.roll(other, shift, axis=0), weight),
        offsets * (1 - weight) + np.roll(delta, shift, axis=0) * weight,
    )


def shape_stride(world, profile, keys):
    """Add paired, periodic sagittal offsets to the recorded model-space rotations.

    Positive leg angles swing forward. Positive foot angles point down, and
    the arm on the same side goes back. The opposite side follows half a
    period later. The original twist, sway and heading remain in the take.
    """
    table = np.asarray(keys, dtype=float)
    if (
        table.ndim != 2 or table.shape[1] != 7 or len(table) < 3
        or table[0, 0] != 0 or table[-1, 0] != len(world) or len(world) % 2
    ):
        raise ValueError("expected tick and six angles spanning an even stride")
    pitch = CubicSpline(table[:, 0], table[:, 1:], bc_type="periodic")
    for i, side in enumerate(("l", "r")):
        hip, knee, ankle = profile.chains["leg_" + side]
        toe, = profile.chains["toe_" + side]
        shoulder, elbow, wrist = profile.chains["arm_" + side]
        times = (np.arange(len(world)) - i * (len(world) // 2)) % len(world)
        thigh, shin, foot, ball, upper, lower = pitch(times).T
        for joint, angle in (
            (hip, -thigh), (knee, -shin), (ankle, foot), (toe, ball),
            (shoulder, upper), (elbow, lower), (wrist, lower),
        ):
            swing = Rotation.from_euler("x", angle, degrees=True).as_matrix()
            world[:, joint] = swing @ world[:, joint]


def settle_roll(rig, world, offsets, profile, feet, limits):
    """Remove residual ankle pitch near flat support without flattening heel strike."""
    flat, free = limits
    if not 0 <= flat < free < 90 or len(feet) != 2 or len(world) % 2:
        raise ValueError("expected two foot rolls and increasing pitch limits in degrees")
    positions = rig.fk(world, offsets)

    def sole(j):
        return positions[:, j] - world[:, j, :, 1] * rig.bind[j, 1]

    for i, (leg, toe) in enumerate(feet):
        ankle = profile.contacts[leg]
        ball = profile.chains[toe][-1]
        direction = sole(ball) - sole(ankle)
        angle = np.arctan2(direction[:, 1], np.hypot(direction[:, 0], direction[:, 2]))
        u = ((np.degrees(abs(angle)) - flat) / (free - flat)).clip(0, 1)
        phase = (np.arange(len(world)) / len(world) - 0.5 * i) % 1
        weight = (1 - u * u * (3 - 2 * u)) * ((0.5 - phase) / 0.1).clip(0, 1)
        axis = normalize(np.cross([0.0, 1.0, 0.0], direction))
        rotation = Rotation.from_rotvec(axis * (angle * weight)[:, None]).as_matrix()
        world[:, ankle] = rotation @ world[:, ankle]
        world[:, ball] = rotation @ world[:, ball]
