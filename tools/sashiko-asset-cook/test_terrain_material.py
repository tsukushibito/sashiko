"""Numerical checks for ground-pair filtering and channel packing."""
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent / "python"))
from terrain_material import Scan, ground_pair, relief, unit


class GroundPair(unittest.TestCase):
    def test_filter_and_pack(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)

            def image(name, data):
                path = root / (name + ".png")
                Image.fromarray(np.uint8(data)).save(path)
                return path

            def texels(name):
                data = (root / (name + ".rgba")).read_bytes()
                self.assertEqual(struct.unpack("<III", data[:12]), (2, 2, 2))
                return np.frombuffer(data[12:], dtype=np.uint8).reshape(5, 4)

            rgb = image("color", [[[0] * 3, [255] * 3]] * 2)
            normal = image("normal", [[[204, 128, 230], [51, 128, 230]]] * 2)
            flat = image("flat", [[160] * 2] * 2)
            ridge = image("ridge", [[140, 210]] * 2)
            soil = Scan(rgb, normal, flat, flat, flat)
            gravel = Scan(rgb, normal, ridge, ridge, ridge)
            ground_pair(root, soil, gravel, 2)
            self.assertEqual(texels("soil")[-1].tolist(), [188, 188, 188, 255])
            self.assertEqual(texels("gravel_n")[-1].tolist(), [128, 128, 255, 255])
            packed = texels("relief")
            self.assertEqual(packed[-1, :2].tolist(), [160, 175])
            self.assertLess(packed[0, 2], packed[1, 2])
            self.assertEqual(packed[:2, 3].tolist(), [0, 255])
            with self.assertRaisesRegex(ValueError, "unaligned"):
                ground_pair(root, soil, gravel, 4)

    def test_plane_and_periodic_edges(self):
        x = np.zeros((128, 128), np.float32)
        self.assertTrue(np.all(relief(x) == 0))
        x[:, 0] = 1
        np.testing.assert_allclose(np.roll(relief(x), 51, 1), relief(np.roll(x, 51, 1)))
        np.testing.assert_array_equal(unit(np.zeros((1, 1, 3))), [[[0, 0, 1]]])


if __name__ == "__main__":
    unittest.main()
