"""Synthetic checks for moving views and recovery after a camera cut."""
from pathlib import Path
import unittest
from unittest.mock import patch

import numpy as np

from check_ground_pages import compare, recovery, settling


class MotionTests(unittest.TestCase):
    def test_motion_samples_the_declared_interval_and_ignores_hold(self):
        old, new = Path("old"), Path("new")
        gray = (np.indices((320, 32)).sum(axis=0) % 2).astype(np.float32) * 100
        seen = []

        def image(path):
            seen.append(path)
            value = gray.copy()
            if path == new / "007.png":
                value[32:] *= 0.5
            return value.astype(np.uint8), value

        with patch("check_ground_pages.read", side_effect=image):
            data = compare(old, new, motion_through=7)
            self.assertEqual(seen, [old / "001.png", new / "001.png",
                                    old / "007.png", new / "007.png"])
            self.assertEqual(data["frames"], 2)
            self.assertEqual(data["bottom_samples"], 2)
            self.assertEqual(data["lowest_bottom_ratio"], 0.5)
            self.assertEqual(data["lowest_bottom_frame"], 7)
            self.assertNotIn("temporal_mae", data)
            with self.assertRaisesRegex(ValueError, "positive"):
                compare(old, new, motion_through=0)

    def test_smooth_foreground_retains_full_frame_comparison_without_dividing(self):
        gray = np.full((320, 32), 60, dtype=np.float32)
        gray[:32:2] = 200
        with patch("check_ground_pages.read", return_value=(gray.astype(np.uint8), gray)):
            data = compare(Path("old"), Path("new"), motion_through=1)
        self.assertEqual(data["ssim"], 1.)
        self.assertEqual(data["bottom_samples"], 0)
        self.assertIsNone(data["lowest_bottom_ratio"])
        self.assertIsNone(data["lowest_bottom_frame"])


class RecoveryTests(unittest.TestCase):
    def test_last_excursion_counts_before_rounding(self):
        data = settling([1., 0., 0.500001, 0.5, 0.1])
        self.assertEqual(data["stable_from"], 3)
        self.assertEqual(data["rgb_mae"][2], 0.5)
        self.assertIsNone(settling([1., 0., 1.])["stable_from"])

    def test_landing_is_zero_and_the_reference_is_excluded(self):
        reference = np.full((660, 32, 3), 50, dtype=np.uint8)
        start = reference.copy()
        start[648:] = 60
        with patch("check_ground_pages.read") as read:
            read.side_effect = lambda p: (start if p.name == "121.png" else reference, None)
            data = recovery(Path("poses"), 121, reference)
            self.assertEqual(read.call_args_list[0].args[0].name, "121.png")
            self.assertEqual(read.call_args_list[-1].args[0].name, "hold-119.png")
        self.assertEqual(len(data["near"]["rgb_mae"]), 120)
        self.assertEqual(data["near"]["stable_from"], 1)
        self.assertEqual(data["full"]["stable_from"], 0)
        with self.assertRaisesRegex(ValueError, "positive"):
            recovery(Path("poses"), 0, reference)


if __name__ == "__main__":
    unittest.main()
