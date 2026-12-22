"""Synthetic checks for the spatial metrics, independent of the renderer."""
import unittest

import numpy as np

from grass_distance import measure


class GrassDistance(unittest.TestCase):
    def test_vertical_contrast_only_uses_row_pairs_within_the_crop(self):
        pixels = np.full((18, 18, 3), 250., dtype=np.float32)
        pixels[4:12, 4:14] = 80.
        pixels[8:12, 4:14] = 100.
        self.assertEqual(measure(pixels, (4, 4, 14, 12))["vertical_contrast_4px"], 20.)
        self.assertNotIn("vertical_contrast_4px", measure(pixels, (4, 4, 14, 8)))

    def test_uniform_shade_does_not_count_as_dark_specks(self):
        pixels = np.full((18, 18, 3), 20., dtype=np.float32)
        pixels[8, 8] = 5.
        self.assertEqual(measure(pixels, (4, 4, 14, 14))["dark_percent"], 0.)

    def test_region_edge_uses_the_neighboring_pixels_outside_the_crop(self):
        pixels = np.full((16, 16, 3), 120., dtype=np.float32)
        pixels[3, 3] = 50.
        pixels[12, 12] = 60.
        self.assertEqual(measure(pixels, (3, 3, 13, 13))["dark_percent"], 1.)

    def test_relative_green_ignores_uniform_gain(self):
        reference = np.full((16, 16, 3), 100., dtype=np.float32)
        pixels = reference * .5
        pixels[3:8, 3:13, 1] = 90.
        result = measure(pixels, (3, 3, 13, 13), reference)
        self.assertEqual(result["greener_percent"], 50.)

    def test_autumn_and_shadow_changes_count_once_per_pixel_with_a_bare_reference(self):
        reference = np.full((16, 16, 3), 100., dtype=np.float32)
        pixels = reference.copy()
        pixels[3, 3] = [118., 104., 82.]
        pixels[3, 4] = [100., 100., 82.]
        pixels[3, 5] = [83., 117., 83.]
        pixels[2, 3] = 250.
        bounds = (3, 3, 13, 13)
        self.assertNotIn("changed_rgb_percent", measure(pixels, bounds))
        result = measure(pixels, bounds, reference)
        self.assertEqual(result["changed_rgb_percent"], 2.)


if __name__ == "__main__":
    unittest.main()
