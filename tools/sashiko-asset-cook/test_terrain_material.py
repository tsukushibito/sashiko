"""Numerical checks for ground-pair filtering and channel packing."""
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent / "python"))
from terrain_material import Scan, grain_detail, ground_pair, relief, unit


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

    def test_grain_filter_preserves_mean_and_small_details_across_wrap(self):
        y, x = np.indices((256, 256), dtype=np.float32)
        bands = np.cos(2 * np.pi * y / 256)
        fine = (-1.) ** x
        raw = np.stack([.5 + .15 * bands, .4 + .1 * fine, .2 + .1 * bands * fine], axis=2)
        detail = grain_detail(raw)
        np.testing.assert_allclose(detail.mean((0, 1), dtype=np.float64),
                                   raw.mean((0, 1), dtype=np.float64), atol=1e-6)
        self.assertLess(detail[:, :, 0].std(), .025 * raw[:, :, 0].std())
        self.assertGreater(detail[:, :, 1].std(), .99 * raw[:, :, 1].std())
        shifted = np.roll(raw, (33, -11), axis=(0, 1))
        np.testing.assert_allclose(grain_detail(shifted), np.roll(detail, (33, -11), axis=(0, 1)),
                                   atol=1e-6)

    def test_uniform_normals_and_height_selection_survive_filtering(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            y, x = np.indices((128, 128), dtype=np.uint8)
            ramp = y + 90
            paths = []
            for i, layer in enumerate([ramp, 255 - ramp, x * 2, y * 2]):
                path = root / f"{i}.png"
                Image.fromarray(layer).save(path)
                paths.append(path)
            normal = root / "normal.png"
            Image.new("RGB", (128, 128), (204, 128, 230)).save(normal)
            a, b, h0, h1 = paths
            ground_pair(root, Scan(a, normal, a, a, h0), Scan(b, normal, b, b, h1), 128)

            def texels(name):
                return np.fromfile(root / (name + ".rgba"), np.uint8, offset=12).reshape(-1, 4)

            np.testing.assert_array_equal(texels("soil_n")[:, :3].min(0), [204, 128, 230])
            np.testing.assert_array_equal(texels("soil_n")[:, :3].max(0), [204, 128, 230])
            packed = texels("relief")[:128**2].reshape(128, 128, 4)
            t = np.clip(.35 + 2.8 * (relief((y * 2) / 255.) - .55 * relief((x * 2) / 255.)), 0, 1)
            np.testing.assert_array_equal(packed[:, :, 3], np.rint(t * t * (3 - 2 * t) * 255))
            self.assertLess(packed[:, :, 0].std(), .3 * ramp.std())

    def test_plane_and_periodic_edges(self):
        x = np.zeros((128, 128), np.float32)
        self.assertTrue(np.all(relief(x) == 0))
        x[:, 0] = 1
        np.testing.assert_allclose(np.roll(relief(x), 51, 1), relief(np.roll(x, 51, 1)))
        np.testing.assert_array_equal(unit(np.zeros((1, 1, 3))), [[[0, 0, 1]]])


if __name__ == "__main__":
    unittest.main()
