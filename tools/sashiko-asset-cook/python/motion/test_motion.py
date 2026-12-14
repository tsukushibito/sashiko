"""Small offline contract tests, independent of the downloadable assets."""

import unittest

import numpy as np

from cook import convert
from encode import channel
from retarget import RetargetMap, SkeletonProfile, apply, extract_turn, mirror
from scene import Motion, Rig, yaw


def ribbon(n):
    points = np.column_stack((np.zeros(n), 1 + np.linspace(0, 1, n), np.zeros(n)))
    return Rig(
        ["hips"] + [f"bone_{j}" for j in range(1, n - 1)] + ["Head"], [None, *range(n - 1)], points
    )


PROFILE = {"family": "custom", "chains": {"body": [["spine", "Hips"], "head"]}}


class MotionTests(unittest.TestCase):
    def test_curved_capture_round_trips_across_heading_wrap(self):
        rig = Rig(
            ["hip", "left", "right"],
            [None, 0, 0],
            np.array([[0., 1., 0.], [0.1, 1., 0.], [-0.1, 1., 0.]]),
        )
        angles = np.linspace(2, 9, 12)
        world = np.repeat(yaw(angles)[:, None], 3, axis=1)
        path = np.column_stack((np.sin(angles), np.zeros(12), np.cos(angles)))
        motion = Motion(rig, rig.fk(world) + path[:, None], world, 60)
        translation, heading = extract_turn(motion, 0, 1, 2)
        np.testing.assert_allclose(heading, angles - 2, atol=1e-7)
        np.testing.assert_allclose(apply(yaw(2), translation) + path[0], path, atol=1e-7)
        np.testing.assert_allclose(motion.positions, np.tile(rig.bind, (12, 1, 1)), atol=1e-7)

    def test_untagged_or_ambiguous_chains_do_not_silently_map(self):
        rig = ribbon(3)
        rig.names[1] = "Spine"
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            SkeletonProfile.resolve(rig, PROFILE)
        exact = {"chains": {"body": ["hips", "Head"]}}
        self.assertEqual(SkeletonProfile.resolve(rig, exact).chains["body"], [0, 1, 2])
        with self.assertRaisesRegex(ValueError, "descendant"):
            SkeletonProfile.resolve(rig, {"chains": {"body": ["Head", "hips"]}})
        with self.assertRaisesRegex(ValueError, "families"):
            RetargetMap(rig, rig, dict(exact, family="A"), dict(exact, family="B"))

    def test_custom_chain_interpolates_rotation_without_stretching(self):
        src, dst = ribbon(2), ribbon(5)
        world = np.array([[yaw(0), yaw(1)], [yaw(0), yaw(2)]])
        motion = Motion(src, src.fk(world), world, 30)
        r, t, loop, tracks = convert(motion, dst, PROFILE, PROFILE, {})
        self.assertFalse(loop)
        self.assertEqual(tracks, {})
        np.testing.assert_allclose(r[1, 2], yaw(0.75), atol=1e-6)
        np.testing.assert_allclose(t, np.tile(dst.offsets, (3, 1, 1)))

    def test_contact_reaches_after_proportion_change_with_parent_rest_preserved(self):
        src = Rig(
            ["hips", "Head", "hip", "knee", "foot"],
            [None, 0, 0, 2, 3],
            np.array([[0, 1, 0], [0, 2, 0], [0.1, 1, 0], [0.1, 0.6, 0.2], [0.1, 0.2, 0]]),
        )
        dst = Rig(src.names, src.parents, src.bind * 1.5)
        profile = {
            "chains": {"body": ["hips", "Head"], "paw": ["hip", "foot"]},
            "contacts": {"paw": "foot"},
        }
        mapping = RetargetMap(src, dst, profile, profile)
        world = np.tile(np.eye(3), (2, 5, 1, 1))
        pos = src.fk(world)
        pos[:, 4, :] += [0.05, 0.08, 0.07]
        motion = Motion(src, pos, world, 60)
        r, t = mapping.convert(motion)
        mapping.pin(motion, r, t)
        out = dst.fk(r, t)
        np.testing.assert_allclose(out[:, 4], pos[:, 4] * 1.5, atol=1e-6)
        np.testing.assert_allclose(
            np.linalg.norm(out[:, 3] - out[:, 2], axis=1), np.linalg.norm(dst.offsets[3])
        )

    def test_mirror_is_involutive_and_channels_use_exact_runs(self):
        rig = ribbon(3)
        rig.names = ["root", "ankle_l", "ankle_r"]
        world = yaw(np.arange(12) / 8).reshape(4, 3, 3, 3)
        local = np.arange(36).reshape(4, 3, 3)
        a, b = mirror(rig, *mirror(rig, world, local))
        np.testing.assert_allclose(a, world)
        np.testing.assert_allclose(b, local)
        zero = np.zeros((32, 3))
        self.assertEqual(channel(zero, [0] * 3), b"\x00")
        self.assertEqual(channel(zero, [1] * 3)[0], 1)
        zero[10:20, 1] = 1e-8
        self.assertEqual(channel(zero, [0] * 3)[0], 3)
        self.assertEqual(channel(local[:, 0], [0] * 3)[0], 2)


if __name__ == "__main__":
    unittest.main()
