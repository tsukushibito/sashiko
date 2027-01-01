"""Small offline contract tests, independent of the downloadable assets."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

import numpy as np
from scipy.spatial.transform import Rotation

from cook import (
    annotate, clip_spec, convert, cook, curve, footbase_contacts, load_recipe,
    native_pose, target_spec,
)
from inputs import glb_take
from encode import animation, channel, compact
from formats import bvh
from retarget import RetargetMap, SkeletonProfile, apply, extract_turn, mirror
from scene import ImportedRig, Motion, Rig, normalize, relative, yaw
from stride import fit_stride, mirror_blend, settle_feet, stride_phases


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
    def test_footbase_keeps_asymmetric_toe_landings_through_the_loop_seam(self):
        profile = SimpleNamespace(contacts={"l": 0, "r": 2}, chains={"lt": [1], "rt": [3]})
        markers = [{"frame": 3}, {"frame": 11}]
        feet = [("l", "lt"), ("r", "rt")]
        world = np.tile(np.eye(3), (16, 4, 1, 1))
        bind = np.zeros((4, 3))
        bind[:, 1] = [0.08, 0.03, 0.08, 0.03]
        positions = np.tile(bind, (16, 1, 1))
        positions[:, :, 1] += np.linspace(0, 0.05, 16)[:, None]
        positions[3:11, 1, 1] += [0.03, 0.02, 0, 0, 0, -0.01, -0.02, -0.03]
        positions[np.arange(11, 19) % 16, 3, 1] += [0.04, 0.03, 0.02, 0.01, 0, -0.005, -0.01, -0.02]
        contacts = footbase_contacts(positions, world, bind, profile, feet, markers)
        self.assertEqual(
            [(c["joint"], c["start"] * 16, c["duration"] * 16) for c in contacts],
            [(0, 3, 5), (1, 5, 6), (2, 11, 6), (3, 15, 4)],
        )
        positions[:, 1, 1] += 0.1
        with self.assertRaisesRegex(ValueError, "heel-to-toe"):
            footbase_contacts(positions, world, bind, profile, feet, markers)

    def test_mirroring_swaps_support_and_rolls_the_same_time_windows(self):
        recipe = load_recipe(Path(__file__).with_name("recipes.json"))
        names = target_spec(recipe, "valley")["clips"]
        for name in recipe["paired_clips"]:
            left, right = (recipe["clips"][f"{name}_{side}"] for side in "lr")
            self.assertIn(name + "_l", names)
            self.assertIn(name + "_r", names)
            self.assertNotEqual(left["mirror"], right["mirror"])
            self.assertEqual(left["stance"]["leg_l"], right["stance"]["leg_r"])
            self.assertEqual(left["stance"]["leg_r"], right["stance"]["leg_l"])
            for spec in (left, right):
                annotate({}, spec, spec["frames"], {"leg_l": 5, "leg_r": 7})

    def test_paired_take_requires_unambiguous_support_and_final_frame_ranges(self):
        pair = dict(support="r", frames=10, plants=[[4, 10], [0, 5]])
        with TemporaryDirectory() as folder:
            path = Path(folder) / "recipe.json"
            for change in (
                {"support": "both"},
                {"frames": 10.5},
                {"plants": [[4, 11], [0, 5]]},
                {"plants": [[4, 10], [1.5, 5]]},
                {"plants": [[4, 10]]},
                {"mirror": True},
                {"loop": True},
            ):
                with self.subTest(change=change), self.assertRaisesRegex(ValueError, "paired take"):
                    path.write_text(json.dumps({"paired_clips": {"cut": pair | change}}))
                    load_recipe(path)
            for names, error in [(["other"], "unknown paired"), (["cut", "cut"], "duplicate")]:
                recipe = dict(
                    clips={}, paired_clips={"cut": pair}, targets={"actor": dict(clips=[], pairs=names)}
                )
                path.write_text(json.dumps(recipe))
                with self.assertRaisesRegex(ValueError, error):
                    load_recipe(path)

    def test_valley_uses_ual1_basics_and_ual2_actions_on_the_same_mannequin(self):
        recipe = load_recipe(Path(__file__).with_name("recipes.json"))
        valley = target_spec(recipe, "valley")
        primary = recipe["targets"]["primary"]
        self.assertEqual(valley["model"], "source/quaternius/UAL2_Standard.glb")
        basic = {
            "idle": "Idle_Loop", "stroll": "Walk_Loop", "run": "Jog_Fwd_Loop",
            "sprint": "Sprint_Loop", "rise": "Jump_Start", "descend": "Jump_Start",
            "impact": "Jump_Land",
        }
        actions = {"evade": "Slide_Start", "resonate": "Chest_Open"}
        self.assertTrue((basic.keys() | actions.keys()).issubset(valley["clips"]))
        self.assertEqual(valley["shared_rig"], ["quaternius/UAL1_Standard.glb", "quaternius/UAL2_Standard.glb"])
        for slot in valley["clips"]:
            take = clip_spec(recipe, valley, slot)
            if slot in basic:
                self.assertEqual(take["file"], valley["shared_rig"][0])
                self.assertEqual(take["action"], basic[slot])
            elif slot in actions:
                self.assertEqual(take["file"], valley["shared_rig"][1])
                self.assertEqual(take["action"], actions[slot])
            else:
                self.assertEqual(take["profile"], "100style")
        self.assertIn("footbase", clip_spec(recipe, valley, "stroll"))
        self.assertEqual(clip_spec(recipe, valley, "evade")["then"], "Slide_Exit")
        self.assertEqual(clip_spec(recipe, primary, "idle")["file"], "Neutral_ID.bvh")
        self.assertNotIn("evade", primary["clips"])
        self.assertIn("evade", valley["clips"])
        self.assertIn("touch_l", valley["sockets"])

    def test_native_pose_preserves_hip_motion_and_unmapped_joint_rotations(self):
        target = ribbon(3)
        source = Rig(
            ["root", *target.names], [None, 0, 1, 2],
            np.vstack([[0., 0., 0.], target.bind]),
        )
        world = np.tile(np.eye(3), (3, 4, 1, 1))
        world[1, -1] = yaw(0.6)
        points = source.fk(world)
        points[1, 1:, 0] += 0.07
        take = Motion(source, points, world, 60)
        rotations, offsets = native_pose(take, target, 1)
        np.testing.assert_allclose(rotations[1, -1], yaw(0.6))
        np.testing.assert_allclose(target.fk(rotations, offsets), points[:, 1:])
        points[1, 2, 1] += 0.02
        with self.assertRaisesRegex(ValueError, "bind skeleton"):
            native_pose(take, target, 1)

    def test_shared_armature_checks_the_bind_even_when_the_pose_matches(self):
        target = ribbon(3)
        world = np.tile(np.eye(3), (2, 3, 1, 1))
        points = target.fk(world)
        for rig in (
            Rig(target.names, [None, 0, 0], target.bind),
            Rig(target.names, target.parents, target.bind * 1.1),
        ):
            with self.assertRaisesRegex(ValueError, "bind skeleton"):
                native_pose(Motion(rig, points, world, 60), target, 0)

    def test_same_rig_layer_uses_local_neck_and_splices_only_matching_boundaries(self):
        rig = Rig(
            ["hip", "neck", "head", "hand"], [None, 0, 1, 0],
            np.array([[0., 1., 0.], [0., 2., 0.], [0., 2.2, 0.1], [1., 1., 0.]]),
        )

        def take(action):
            world = np.tile(np.eye(3), (3, 4, 1, 1))
            if action == "breathing":
                world[1] = yaw(0.4)
            if action == "prop":
                world[1, 1:3] = yaw(0.2)
                world[1, 3] = yaw(-0.8)
            if action == "broken":
                world[0, -1] = yaw(0.9)
            return Motion(rig, rig.fk(world), world, 60)

        data = SimpleNamespace(rig=rig, animation=take)
        item = dict(action="breathing", subtree=["neck", "prop"], then="breathing")
        joined = glb_take(data, item)
        self.assertEqual(len(joined.positions), 5)
        np.testing.assert_allclose(joined.rotations[1, 2], yaw(0.6), atol=1e-12)
        np.testing.assert_allclose(joined.rotations[1, 3], yaw(0.4))
        np.testing.assert_allclose(joined.positions, rig.fk(joined.rotations))
        with self.assertRaisesRegex(ValueError, "shared boundary"):
            glb_take(data, dict(item, then="broken"))

    def test_mirrored_stride_preserves_alternation(self):
        rig = Rig(
            ["hip", "ankle_l", "ankle_r"], [None, 0, 0],
            np.array([[0., 1., 0.], [0.1, 0., 0.], [-0.1, 0., 0.]]),
        )
        world = np.tile(np.eye(3), (6, 3, 1, 1))
        world[0, 1] = yaw(0.6)
        offsets = np.tile(rig.offsets, (6, 1, 1))
        offsets[0, 0, 0] = 0.1
        paired, roots = mirror_blend(rig, world, offsets, 0.5, True)
        np.testing.assert_allclose(paired[0, 1], yaw(0.3))
        np.testing.assert_allclose(paired[3, 2], yaw(-0.3))
        self.assertAlmostEqual(roots[3, 0, 0], -0.05)
        with self.assertRaisesRegex(ValueError, "two equal steps"):
            mirror_blend(rig, world[:-1], offsets[:-1], 0.5, True)

    def test_shortened_stride_keeps_ankle_clearance_and_bends_both_knees_forward(self):
        rig = Rig(
            ["hip", "thigh_l", "knee_l", "foot_l", "thigh_r", "knee_r", "foot_r"],
            [None, 0, 1, 2, 0, 4, 5],
            np.array([
                [0., 1., 0.],
                [0.1, 1., 0.], [0.1, 0.6, -0.25], [0.1, 0.2, -0.6],
                [-0.1, 1., 0.], [-0.1, 0.6, -0.25], [-0.1, 0.2, -0.6],
            ]),
        )
        profile = SimpleNamespace(chains={"body": [0], "leg_l": [1, 2, 3], "leg_r": [4, 5, 6]})
        world = np.tile(np.eye(3), (2, 7, 1, 1))
        offsets = np.tile(rig.offsets, (2, 1, 1))
        offsets[1, 0, 1] += 0.2
        fit_stride(rig, world, offsets, profile, reach=0.5, height=0.85, bounce=0.4)
        p = rig.fk(world, offsets)
        np.testing.assert_allclose(p[:, 0, 1], [0.85, 0.93])
        for ankle in (3, 6):
            np.testing.assert_allclose(p[:, ankle, 1:], [[0.2, -0.3], [0.4, -0.3]])
            self.assertTrue(np.all(p[:, ankle - 1, 2] > p[:, 0, 2]))

    def test_stride_retiming_advances_through_the_seam_and_preserves_opposite_steps(self):
        phase = stride_phases(48, center=0.125, slowdown=0.6)
        np.testing.assert_allclose((phase[24:] - phase[:24]) % 1, 0.5)
        delta = (np.roll(phase, -1) - phase) % 1
        self.assertAlmostEqual(delta.sum(), 1.)
        self.assertTrue(np.all(delta > 0))
        self.assertLess(delta[6], delta[18])
        with self.assertRaises(ValueError):
            stride_phases(48, center=0.1, slowdown=1.1)

    def test_heel_roll_keeps_toes_raised_before_loading_both_joints_together(self):
        profile = SimpleNamespace(chains={
            "leg_l": [0], "toe_l": [1], "leg_r": [2], "toe_r": [3],
        })
        pose = Rotation.from_euler("x", [-20, -30, -20, -30], degrees=True).as_matrix()
        world = np.tile(pose, (40, 1, 1, 1))
        settle_feet(world, profile, [-0.1, 0.1, 0.3, 0.45], heel=0.5)
        for first, ankle in ((0, 0), (20, 2)):
            self.assertGreater(world[first, ankle, 1, 2], 0.)
            for j in (ankle, ankle + 1):
                np.testing.assert_allclose(world[first + 5, j], np.eye(3), atol=1e-10)
                np.testing.assert_allclose(world[first + 19, j], pose[j])
        with self.assertRaises(ValueError):
            settle_feet(world, profile, [-0.1, 0.25, 0.2, 0.4])

    def test_roll_curve_uses_tick_boundaries_and_holds_recovery(self):
        distance = curve([[0, 0], [4, 1], [7, 2], [10, 2]], 10)
        self.assertEqual(len(distance), 11)
        self.assertTrue(np.all(np.diff(distance) >= 0))
        np.testing.assert_allclose(distance[7:], 2)
        for bad in ([[0, 1], [9, 2]], [[0, 0], [0, 2], [10, 3]], [[0, 0], [10, np.nan]]):
            with self.assertRaises(ValueError):
                curve(bad, 10)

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
            # Mirror the catalog layout without running the importer or reading LFS.
            fixtures = Path(__file__).resolve().parents[4] / "verification/fixtures/characters"
            model = fixtures / "primary.glb"
            key = json.loads((fixtures / "primary.json").read_bytes())["rig"]
            rig = (fixtures / (key + ".srig")).read_bytes()
            asset = json.loads((fixtures / "primary.glb.meta.json").read_bytes())["asset_id"]
            (base / "objects").mkdir()
            (base / "objects" / key).write_bytes(rig)
            ref = {"hash": key, "size": len(rig)}
            catalog = compact({"version": 3, "assets": {asset: {"rig": ref}}})
            (base / "catalogs").mkdir()
            generation = hashlib.sha256(catalog).hexdigest()
            (base / "catalogs" / generation).write_bytes(catalog)
            (base / "current").write_text(generation, "ascii")
            item = {"model": str(model), "profile": "destination", "clips": ["a", "b"]}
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
                catalog=base,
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
            self.assertEqual(a["version"], 2)
            self.assertEqual(a["rig"], key)
            self.assertEqual((output / (key + ".srig")).read_bytes(), rig)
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

    def test_rotated_scaled_import_with_helper_reproduces_world_motion(self):
        motion = bvh(TAKE).section(1, 3)
        plain = ribbon(2)
        deltas, offsets, *_ = convert(motion, plain, PROFILE, PROFILE, {})
        expected = plain.fk(deltas, offsets)
        # A rotated, scaled exporter root, different bone axes and an
        # untracked child. Bone lengths and positions match the plain rig.
        rotations = Rotation.from_euler("z", [90, -90, 40, 20], degrees=True)
        rest = []
        for i, (name, t, p) in enumerate([
            ("armature", [0, 0, 0], None), ("hips", [0.5, 0, 0], 0),
            ("Head", [0, 0.5, 0], 1), ("helper", [0.1, 0, 0], 2),
        ]):
            rest.append(dict(name=name, parent=p, local=dict(
                translation=t, rotation=rotations[i].as_quat(), scale=[2 if i == 0 else 1] * 3,
            )))
        rig = ImportedRig.from_rest({"joints": rest})
        world, shifts, *_ = convert(motion, rig, PROFILE, PROFILE, {})
        t = np.tile(rig.rest_translation, (len(world), 1, 1))
        r = np.tile(rotations.as_matrix(), (len(world), 1, 1, 1))
        with TemporaryDirectory() as tmp:
            digest = animation(Path(tmp), "00" * 32, rig, world, shifts, False, {})
            data = (Path(tmp) / (digest + ".sclip")).read_bytes()
        # Root and helper inherit all rest channels, including the root scale.
        # The hip translates and the head rotates in their own local frames.
        start = 48 + int.from_bytes(data[44:48], "little")
        self.assertEqual(data[start:start + 4], bytes([0, 0, 0, 2]))
        n = len(world)
        t[:, 1] = np.frombuffer(data, "<f4", n * 3, start + 4).reshape(n, 3)
        start += 4 + n * 12
        self.assertEqual(data[start:start + 4], bytes([0, 0, 0, 2]))
        q = np.frombuffer(data, "<f4", n * 4, start + 4).reshape(n, 4)
        r[:, 2] = Rotation.from_quat(q).as_matrix()
        self.assertEqual(data[start + 4 + n * 16:], bytes(4))
        # Independent FK on actual local TRS, including inherited scales.
        linear = r * rig.rest_scale[:, None, :]
        for i, p in enumerate(rig.parents):
            if p is not None:
                t[:, i] = t[:, p] + apply(linear[:, p], t[:, i])
                linear[:, i] = linear[:, p] @ linear[:, i]
        np.testing.assert_allclose(t[:, 1:3], expected, atol=1e-7)
        axes = rotations.as_matrix()
        for i in range(1, 4):
            axes[i] = axes[i - 1] @ axes[i]
        actual = (linear / 2) @ axes.transpose(0, 2, 1)
        np.testing.assert_allclose(actual[:, 1:3], deltas, atol=1e-7)
        np.testing.assert_allclose(actual[:, 3], deltas[:, 1], atol=1e-7)

    def test_custom_chain_interpolates_rotation_without_stretching(self):
        src, dst = ribbon(2), ribbon(5)
        world = np.array([[yaw(0), yaw(1)], [yaw(0), yaw(2)]])
        motion = Motion(src, src.fk(world), world, 30)
        r, t, loop, tracks = convert(motion, dst, PROFILE, PROFILE, {})
        self.assertFalse(loop)
        self.assertEqual(tracks, {})
        np.testing.assert_allclose(r[1, 2], yaw(0.75), atol=1e-6)
        np.testing.assert_allclose(t, np.tile(dst.offsets, (3, 1, 1)))

    def test_torso_follows_recorded_lean_without_rotating_the_hips_or_head(self):
        src = ribbon(7)
        dst = Rig(
            ["hips", "lower", "upper", "neck", "Head", "thigh", "pack"],
            [None, 0, 1, 2, 3, 0, 2],
            np.array(
                [
                    [0, 0.9, 0],
                    [0, 1.0, 0.01],
                    [0, 1.15, -0.03],
                    [0, 1.36, -0.05],
                    [0, 1.45, -0.03],
                    [0.1, 0.86, 0],
                    [0, 1.19, -0.15],
                ]
            ),
        )
        # Forward and backward lean at different headings, with a twisted spine.
        facing = yaw(np.array([0.0, 1.4, -2.5]))
        world = np.repeat(facing[:, None], len(src.names), axis=1)
        bend = Rotation.from_euler("xz", [[0, 0], [12, 6], [-6, -4]], degrees=True).as_matrix()
        world[:, 1:] = (facing @ bend)[:, None] @ yaw(np.linspace(0, 0.3, 6))
        points = src.fk(world) + np.array([2, 0, -3])
        motion = Motion(src, points, world, 60)
        before, base, _, _ = convert(motion, dst, PROFILE, PROFILE, {})
        after, local, _, _ = convert(motion, dst, PROFILE, PROFILE, {}, match_torso=True)
        want = normalize(points[:, -2] - points[:, 0])
        original = dst.fk(before, base)
        actual = dst.fk(after, local)
        self.assertLess(original[0, 3, 2] - original[0, 0, 2], -0.04)
        np.testing.assert_allclose(normalize(actual[:, 3] - actual[:, 0]), want, atol=1e-7)
        np.testing.assert_array_equal(base, local)
        np.testing.assert_array_equal(after[:, [0, 3, 4]], before[:, [0, 3, 4]])
        np.testing.assert_array_equal(actual[:, 5], original[:, 5])
        np.testing.assert_allclose(
            relative(after, dst.parents)[:, 2], relative(before, dst.parents)[:, 2], atol=1e-7
        )
        np.testing.assert_array_equal(after[:, 6], after[:, 2])

    def test_torso_rejects_missing_or_unreachable_landmarks(self):
        src = ribbon(4)
        world = np.tile(np.eye(3), (2, 4, 1, 1))
        motion = Motion(src, src.fk(world), world, 60)
        with self.assertRaisesRegex(ValueError, "movable target spine"):
            RetargetMap(src, ribbon(3), PROFILE, PROFILE).convert(motion, match_torso=True)
        # The fixed offset from the hips already exceeds the remaining reach.
        bent = Rig(
            src.names, src.parents, np.array([[0, 1, 0], [0, 1, 1], [0, 1.2, 1], [0, 1.3, 1]])
        )
        with self.assertRaisesRegex(ValueError, "cannot reach"):
            RetargetMap(src, bent, PROFILE, PROFILE).convert(motion, match_torso=True)
        motion.positions[0, 2] = motion.positions[0, 0]
        with self.assertRaisesRegex(ValueError, "coincident"):
            RetargetMap(src, src, PROFILE, PROFILE).convert(motion, match_torso=True)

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
        # The final ground offset is in metres on the target rig, including
        # after a change of scale. It must translate every joint equally.
        spec = {"ground": True}
        r, t, _, _ = convert(motion, dst, profile, profile, spec)
        base = dst.fk(r, t)
        r, t, _, _ = convert(motion, dst, profile, profile, dict(spec, ground_offset=-0.016))
        np.testing.assert_allclose(dst.fk(r, t), base - [0, 0.016, 0], atol=1e-6)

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
