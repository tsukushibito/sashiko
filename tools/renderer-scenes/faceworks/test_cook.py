"""Small, redistributable fixtures. No NVIDIA assets or GPU required."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
import numpy as np
from cook import composite_eye, curvature, geometry, mips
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


if __name__ == "__main__":
    unittest.main()
