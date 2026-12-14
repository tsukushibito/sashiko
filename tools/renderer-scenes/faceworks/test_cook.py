"""Small, redistributable fixtures. No NVIDIA assets or GPU required."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
import numpy as np
from cook import composite_eye, curvature, geometry, mips
from evaluate import check_conditions, metrics
from reference import SIZE, reference_rows
from optics import diffusion_table, lid_contact
from performance import summarize
from shots import conditions


class CookTests(unittest.TestCase):
    def test_centimetres_uv_seam_and_fan(self):
        with TemporaryDirectory() as temp:
            path = Path(temp) / "quad.obj"
            path.write_text("v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\n"
                            "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n"
                            "f 1/1/1 2/2/1 3/3/1 4/4/1\n", encoding="ascii")
            v, tri, scale = geometry(path)
        self.assertAlmostEqual(scale, .02)
        np.testing.assert_allclose(v[1], [.02, 0, 0, 0, 0, 1, 1, 0, 0, 1, 1, 1])
        np.testing.assert_array_equal(tri, [[0, 1, 2], [0, 2, 3]])
        self.assertFalse(curvature(v, tri, 4).any())

    def test_mip_color_is_linear_and_alpha_is_independent(self):
        color = np.zeros((2, 2, 4), "uint8")
        color[0] = 255
        mip = list(mips(color, "srgb"))[-1]
        np.testing.assert_array_equal(mip[0, 0], [188, 188, 188, 128])

    def test_iris_composite_preserves_sclera(self):
        white = np.full((64, 64, 4), 255, "uint8")
        eye = composite_eye(white, white // 3)
        np.testing.assert_array_equal(eye[32, 32], [85] * 4)
        np.testing.assert_array_equal(eye[1, 1], [255] * 4)

    def test_shots_identify_the_eye_model(self):
        shots = list(conditions())
        self.assertEqual(len({s["name"] for s in shots}), 48)
        self.assertTrue(all(s["model"] == "ira" for s in shots if "eye" in s["name"]))

    def test_reject_changed_camera_and_stale_reference_order(self):
        shots = list(conditions())[:2]
        with TemporaryDirectory() as temp:
            root = Path(temp)
            for shot in shots:
                capture = dict(shot=dict(shot, heads=1, ambient=1), extent=SIZE, lamp=False)
                path = root / (shot["name"] + ".json")
                path.write_text(json.dumps(capture), encoding="ascii")
            check_conditions(root, shots)
            capture["shot"]["eye"] = [0., 0., 0.]
            path.write_text(json.dumps(capture), encoding="ascii")
            with self.assertRaisesRegex(ValueError, "mismatched eye"):
                check_conditions(root, shots)
            (root / "shots.txt").write_text(reference_rows(shots), encoding="ascii")
            check_conditions(root, shots)
            with self.assertRaisesRegex(ValueError, "reference conditions"):
                check_conditions(root, shots[::-1])

    def test_flat_diffusion_recovers_lambert_and_a_red_terminator(self):
        table = diffusion_table(64)
        expected = (np.linspace(-1, 1, 64).clip(0, 1) * 255).round()
        np.testing.assert_array_equal(table[0, :, 0], expected)
        self.assertGreater(table[31, 32, 0], table[31, 32, 1])
        self.assertGreater(table[31, 32, 1], table[31, 32, 2])
        self.assertTrue((table[32:, 0, :3] == 0).all())
        self.assertTrue((table[32:, -1, :3] == 255).all())

    def test_contact_mask_ignores_faces_behind_the_socket(self):
        vertices = np.array([[-.02, .02, .001], [.02, .02, .001], [0, .001, .001]])
        triangles = np.array([[0, 1, 2]])
        front = lid_contact((vertices, triangles), np.zeros(3), 64)
        self.assertEqual(front[10, 32, 0], 0)
        self.assertGreater(front[50, 32, 0], 245)
        behind = lid_contact((vertices, triangles), [0, 0, .002], 64)
        self.assertTrue((behind == 255).all())

    def test_highlight_distance_uses_the_brightest_connected_area(self):
        first = np.zeros((32, 32, 3), dtype="f")
        first[2:4, 2:4] = 2
        first[16, 16] = 4
        regions = {"cornea": (0, 0, 32, 32)}
        same = metrics(first, first, regions)
        self.assertAlmostEqual(same["frame"]["ssim"], 1, places=4)
        self.assertEqual(same["cornea"]["rgb_mae"], 0)
        shifted = metrics(first, np.roll(first, (3, 4), axis=(0, 1)), regions)
        self.assertAlmostEqual(shifted["cornea"]["shift_px"], 5)
        self.assertIsNone(metrics(first, first * 0, regions)["cornea"]["shift_px"])

    def test_timing_delta_and_missing_counters_are_reported_separately(self):
        def run(mode, ms):
            row = dict(cpu_ns=120000, gpu_ns=int(ms*1e6), passes=5, draws=1,
                       inline_upload_bytes=None, interval_ns=None)
            return dict(repeat=1, case="close-" + mode,
                        measurement=dict(wall_ns=4000000, samples=[row], memory=None))
        report = dict(series=[run("pbr", 1), run("extended", 1.25), run("no-contact", 1.2)],
                      repeats=1, frames=1)
        cases = summarize(report)["cases"]
        self.assertAlmostEqual(cases["close-extended"]["delta_gpu_ms"]["p50"], .25)
        self.assertAlmostEqual(cases["close-no-contact"]["delta_gpu_ms"]["p50"], -.05)
        self.assertIsNone(cases["close-extended"]["memory"])
        with self.assertRaises(ValueError):
            summarize(dict(report, repeats=2))


if __name__ == "__main__":
    unittest.main()
