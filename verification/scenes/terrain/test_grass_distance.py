"""Synthetic checks for the spatial metrics, independent of the renderer."""
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from grass_distance import check_lighting, measure
from grass_boundary import difference, mask_contrast


class GrassDistance(unittest.TestCase):
    def test_screen_locked_noise_uses_absolute_pixel_coordinates(self):
        x, y = 1232, 308
        field = np.zeros((48, 48), dtype=np.float32)
        self.assertEqual(mask_contrast(field, x, y), 0.)
        for (row, col), _ in np.ndenumerate(field):
            phase = ((x + col) * .06711 + (y + row) * .00584) % 1
            field[row, col] = 90. if (52.982 * phase) % 1 < .5 else 60.
        self.assertGreater(mask_contrast(field, x, y), 29.)
        self.assertLess(mask_contrast(field, x + 1, y), 29.)

    def test_registered_caster_change_keeps_lighting_and_translation_strict(self):
        with tempfile.TemporaryDirectory() as temp:
            a, b = [Path(temp) / name / "001.png" for name in ("inside", "outside")]
            first = dict(frame=1, eye=[-4.25, 1.67, 8.599073], yaw=-.22, pitch=-.34,
                         sun=[0, 1, 0], cloud_cover=.3, sky_ev=-12., faults=0,
                         shadow_instances=151, shadow_triangles=71984)

            def write(path, **values):
                path.parent.mkdir(exist_ok=True)
                (path.parent / "grass.ndjson").write_text(json.dumps(dict(first, **values)))

            write(a)
            write(b, shadow_instances=147)
            with self.assertRaisesRegex(ValueError, "shadow_instances"):
                check_lighting(a, b)
            check_lighting(a, b, changed_casters=True)
            outside = [-4.25, 1.67, 8.601073]
            write(b, eye=outside, shadow_instances=147)
            check_lighting(a, b, boundary=True)
            with self.assertRaisesRegex(ValueError, "eye"):
                check_lighting(a, b, changed_casters=True)
            for wrong in (dict(shadow_instances=0), dict(pitch=-.4), dict(sky_ev=-11.),
                          dict(eye=[-4.25, 1.67, 8.61])):
                write(b, **dict({"eye": outside}, **wrong))
                with self.assertRaises(ValueError):
                    check_lighting(a, b, boundary=True)
        result = difference(np.array([0., 80.]), np.array([20., 50.]))
        self.assertEqual(result["mean_abs_delta"], 25.)
        self.assertEqual(result["changed_over_20_percent"], 50.)

    def test_display_extremes_require_all_channels_and_stay_inside_the_crop(self):
        pixels = np.full((16, 16, 3), 80., dtype=np.float32)
        pixels[2:4, 3:13] = 5.
        pixels[4:6, 3:13] = 250.
        pixels[6, 3] = [0., 255., 0.]
        result = measure(pixels, (3, 3, 13, 13))
        self.assertEqual(result["near_black_percent"], 10.)
        self.assertEqual(result["near_white_percent"], 20.)
        self.assertLess(result["p10_luma"], 80.)
        self.assertEqual(result["p90_luma"], 250.)

    def test_light_check_rejects_different_history_or_auto_exposure(self):
        with tempfile.TemporaryDirectory() as temp:
            a, b = [Path(temp) / name / "002.png" for name in ("before", "after")]
            first = dict(frame=1, eye=[0, 1, 2], sun=[0, 1, 0], cloud_cover=.3,
                         sky_ev=-12., faults=0)

            def write(path, start):
                path.parent.mkdir(exist_ok=True)
                rows = [start, dict(first, frame=2)]
                (path.parent / "grass.ndjson").write_text("\n".join(map(json.dumps, rows)))

            write(a, first)
            write(b, first)
            check_lighting(a, b)
            write(b, dict(first, cloud_cover=.4))
            with self.assertRaisesRegex(ValueError, "frame 1 differs in cloud_cover"):
                check_lighting(a, b)
            write(a, dict(first, sky_ev=None))
            write(b, dict(first, sky_ev=None))
            with self.assertRaisesRegex(ValueError, "sky-exposure"):
                check_lighting(a, b)
            write(a, first)
            write(b, dict(first, frame=2))
            with self.assertRaisesRegex(ValueError, "out-of-order"):
                check_lighting(a, b)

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
