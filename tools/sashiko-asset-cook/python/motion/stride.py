"""Offline gait edits on the target skeleton, before contact windows are measured."""

import numpy as np
from scipy.spatial.transform import Rotation

from retarget import mirror, mix, solve_limb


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


def fit_stride(rig, world, offsets, profile, reach, height, bounce):
    """Fit a long in-place run to a shorter gait without scaling the skeleton."""
    if not (0 < reach <= 1 and 0 < height <= 1 and 0 < bounce <= 1):
        raise ValueError("stride fit expects positive fractions up to one")
    hip = profile.chains["body"][0]
    # Hip height is relative to the target bind pose. Keep the vertical path
    # of each ankle, including its original clearance on the return swing.
    original = rig.fk(world, offsets)
    y = original[:, hip, 1]
    offsets[:, hip, 1] += height * rig.bind[hip, 1] + bounce * (y - y.min()) - y
    positions = rig.fk(world, offsets)
    for leg in ("leg_l", "leg_r"):
        thigh, knee, ankle = profile.chains[leg]
        goal = original[:, ankle].copy()
        forward = original[:, hip, 2]
        goal[:, 2] = forward + reach * (goal[:, 2] - forward)
        # Shortening the stride can move the new hip-to-ankle line across
        # the old knee. Use the thigh's lateral axis to keep it bending forward.
        solve_limb(positions, world, (thigh, knee, ankle), goal, hinge=world[:, thigh, :, 0])


def stride_phases(frames, center, slowdown):
    """Slow each loaded step and return the time during swing, once per half-cycle."""
    if not (0 <= center < 0.5 and 0 <= slowdown < 1):
        raise ValueError("expected a mid-stance phase and a positive minimum playback rate")
    phase = np.arange(frames) / frames
    # The derivative stays positive even at maximum support. Both steps
    # share one time map so the torso and arms remain in sync with the legs.
    return (phase - slowdown * np.sin(4 * np.pi * (phase - center)) / (4 * np.pi)) % 1


def settle_feet(world, profile, support, heel=0):
    """Ease the ankle and ball together toward flat support, then restore toe-off."""
    start, flat, release, lift = support
    if not (-0.5 < start < 0 < flat < release < lift <= 0.5 and 0 <= heel <= 1):
        raise ValueError("expected ordered foot support phases and a heel pitch weight")

    def ease(u):
        u = u.clip(0, 1)
        return u * u * (3 - 2 * u)

    for i, side in enumerate(("l", "r")):
        t = (np.arange(len(world)) / len(world) - 0.5 * i + 0.5) % 1 - 0.5
        end = 0 if heel else flat
        weight = ease((t - start) / (end - start)) * ease((lift - t) / (lift - release))
        # Preserve part of the walking heel pitch until the ball comes down.
        # Leaving a bent toe on a levelled ankle would curl the toe up in IK.
        pitch = weight * (1 - heel * ease((flat - t) / flat))
        for role in ("leg_", "toe_"):
            j = profile.chains[role + side][-1]
            angles = Rotation.from_matrix(world[:, j]).as_rotvec()
            angles[:, 0] *= 1 - pitch
            angles[:, 1:] *= 1 - weight[:, None]
            world[:, j] = Rotation.from_rotvec(angles).as_matrix()
