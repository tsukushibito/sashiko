"""Small offline contract tests, independent of the downloadable assets."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

import numpy as np

from cook import annotate, convert, cook
from encode import channel
from formats import bvh
from retarget import RetargetMap, SkeletonProfile, apply, extract_turn, mirror
from scene import Motion, Rig, yaw


def ribbon(n):
    points = np.column_stack((np.zeros(n), 1 + np.linspace(0, 1, n), np.zeros(n)))
    return Rig(
        ["hips"] + [f"bone_{j}" for j in range(1, n - 1)] + ["Head"], [None, *range(n - 1)], points
    )


PROFILE = {"family": "custom", "chains": {"body": [["spine", "Hips"], "head"]}}
TAKE = """HIERARCHY
ROOT hips
{
 OFFSET 0 0 0
 CHANNELS 6 Xposition Yposition Zposition Xrotation Yrotation Zrotation
 JOINT Head
 {
  OFFSET 0 80 0
  CHANNELS 3 Xrotation Yrotation Zrotation
 }
}
MOTION
Frames: 4
Frame Time: 0.016667
0 80 0 0 0 0 0 0 0
0 95 0 0 0 0 0 0 0
0 96 0 0 0 0 0 20 0
0 98 0 0 0 0 0 0 0
"""


class MotionTests(unittest.TestCase):
    def test_trimming_preserves_source_bind_height_and_world_transforms(self):
        full = bvh(TAKE).section(0, 2)
        part = bvh(TAKE, section=(0, 1))
        np.testing.assert_array_equal(full.rig.bind, part.rig.bind)
        np.testing.assert_array_equal(full.positions, part.positions)
        with self.assertRaisesRegex(ValueError, "outside source"):
            bvh(TAKE, section=(0, 4))
        with self.assertRaisesRegex(ValueError, "incomplete BVH"):
            bvh(TAKE.replace("CHANNELS 3 Xrotation Yrotation Zrotation", ""))

    def test_events_allow_ties_but_sync_ids_and_frames_are_unique(self):
        first = {"frame": 0, "id": 7}
        last = {"frame": 3, "id": 9}
        tracks = {}
        recipe = {"events": [first, first], "sync_markers": [first, last]}
        annotate(tracks, recipe, 4)
        self.assertEqual(tracks, recipe)
        for invalid in (
            {"sync_markers": [first, dict(last, id=7)]},
            {"sync_markers": [first, dict(last, frame=0)]},
            {"events": [dict(last, frame=4)]},
            {"events": [dict(first, id=-1)]},
            {"root_yaw": [0, 1, 2, 3]},
            {"root_translation": [[0, 0]] * 5},
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                annotate({}, invalid, 4)

    def test_contact_intervals_use_destination_joints_and_allow_loop_seams(self):
        tracks = {}
        item = {"loop": True, "stance": {"hind": [0.9, 0.4]}}
        annotate(tracks, item, 60, {"hind": 4})
        self.assertEqual(tracks["contacts"], [{"joint": 4, "start": 0.9, "duration": 0.4}])
        with self.assertRaises(ValueError):
            annotate({}, item, 60, {"front": 4})
        with self.assertRaises(ValueError):
            annotate({}, dict(item, loop=False), 60, {"hind": 4})
        for bad in ([0, 0], [-0.1, 1], [0.3, 1.1], [0], [0.1, True]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                annotate({}, {"stance": {"hind": bad}}, 60, {"hind": 4})

    def test_selected_bake_reuses_compatible_files_and_repairs_a_damaged_clip(self):
        with TemporaryDirectory() as temporary:
            base = Path(temporary)
            output = base / "out"
            recipe = base / "test.json"
            path = base / "take.bvh"
            path.write_text(TAKE, "utf8")
            spec = {"file": path.name, "profile": "source"}
            item = {"model": "primary", "profile": "destination", "clips": ["a", "b"]}
            data = {
                "profiles": {
                    "source": PROFILE,
                    "destination": {"family": "custom", "chains": {"body": ["pelvis", "Head"]}},
                },
                "clips": {"a": spec, "b": dict(spec, frames=7)},
                "targets": {"first": item, "second": item},
            }
            recipe.write_text(json.dumps(data), "utf8")
            args = SimpleNamespace(
                inputs=base,
                output=output,
                recipe=recipe,
                fetch=False,
                targets=None,
                clips=["a"],
                bpy=None,
            )
            cook(args)

            def manifest():
                return json.loads((output / "first.json").read_bytes())

            a = manifest()
            self.assertEqual(a, json.loads((output / "second.json").read_bytes()))
            self.assertEqual(set(a["clips"]), {"a"})
            self.assertEqual(len(list(output.glob("*.sclip"))), 1)
            clip = output / (a["clips"]["a"] + ".sclip")
            original = clip.read_bytes()
            clip.write_bytes(original[:-1])
            cook(args)
            self.assertEqual(clip.read_bytes(), original)
            args.targets, args.clips = ["first"], ["b"]
            cook(args)
            self.assertEqual(set(manifest()["clips"]), {"b"})
            self.assertEqual(len(list(output.glob("*.sclip"))), 2)
            path.write_text(TAKE.replace("20 0", "45 0"), "utf8")
            cook(args)
            self.assertEqual(len(list(output.glob("*.sclip"))), 3)

    def test_curved_capture_round_trips_across_heading_wrap(self):
        rig = Rig(
            ["hip", "left", "right"],
            [None, 0, 0],
            np.array([[0.0, 1.0, 0.0], [0.1, 1.0, 0.0], [-0.1, 1.0, 0.0]]),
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
        aliases = {"bag": ["chest", "spine"]}
        self.assertEqual(SkeletonProfile.resolve(rig, exact, aliases).chains["bag"], [1])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            SkeletonProfile.resolve(rig, exact, {"body": "Spine"})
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

    def test_unmapped_posture_follows_parent_without_replacing_recorded_joints(self):
        src = ribbon(2)
        dst = Rig(
            ["hips", "Head", "extra", "tip"],
            [None, 0, 1, 2],
            np.array([[0, 1, 0], [0, 2, 0], [0, 2, 1], [0, 2, 2]], float),
        )
        mapping = RetargetMap(src, dst, PROFILE, PROFILE)
        rot = np.array([[yaw(0), yaw(0)], [yaw(1), yaw(2)]])
        world, _ = mapping.convert(Motion(src, src.fk(rot), rot, 60))
        mapping.pose_unmapped(world, {"extra": [0, 90, 0]})
        np.testing.assert_allclose(world[:, 1], rot[:, 1])
        np.testing.assert_allclose(world[:, 3], rot[:, 1] @ yaw(np.pi / 2), atol=1e-7)
        with self.assertRaisesRegex(ValueError, "unmapped"):
            mapping.pose_unmapped(world, {"Head": [0, 45, 0]})

    def test_mirror_is_involutive_and_channels_use_exact_runs(self):
        rig = ribbon(3)
        rig.names = ["root", "ankle_l", "ankle_r"]
        world = yaw(np.arange(12) / 8).reshape(4, 3, 3, 3)
        local = np.arange(36).reshape(4, 3, 3)
        a, b = mirror(rig, *mirror(rig, world, local))
        np.testing.assert_allclose(a, world)
        np.testing.assert_allclose(b, local)
        asymmetric = Rig(rig.names, [None, 0, 0], np.array([[0, 0, 0], [1, 0, 0], [-1.2, 0, 0]]))
        rest = np.broadcast_to(asymmetric.offsets, local.shape)
        _, flipped = mirror(asymmetric, world, rest)
        np.testing.assert_allclose(flipped, rest)
        zero = np.zeros((32, 3))
        self.assertEqual(channel(zero, [0] * 3), b"\x00")
        self.assertEqual(channel(zero, [1] * 3)[0], 1)
        zero[10:20, 1] = 1e-8
        self.assertEqual(channel(zero, [0] * 3)[0], 3)
        self.assertEqual(channel(local[:, 0], [0] * 3)[0], 2)


if __name__ == "__main__":
    unittest.main()
