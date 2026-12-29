"""Checks for the stream route, including intentionally different draw lists."""
from pathlib import Path
import unittest
from unittest.mock import patch

import numpy as np

import compare_stream as stream


class StreamComparison(unittest.TestCase):
    def test_temporal_error_preserves_sign_and_uses_wide_integers(self):
        dark = np.zeros((1, 2, 3), dtype=np.uint8)
        bright = np.full_like(dark, 255)
        result = stream.differences([(1, dark, bright), (2, bright, dark)], True)
        self.assertEqual(result["size"], [2, 1])
        self.assertEqual(result["mae"], 255)
        self.assertEqual(result["temporal_mae"], 510)
        self.assertEqual(result["psnr_db"], 0)
        self.assertEqual(result["fraction_over_8"], 1)

    def test_one_bad_channel_counts_the_pixel_once_and_cuts_have_no_velocity(self):
        a = np.zeros((1, 2, 3), dtype=np.uint8)
        b = np.array([[[8, 8, 8], [0, 9, 13]]], dtype=np.uint8)
        result = stream.differences([(60, a, a), (120, a, b)], False)
        self.assertEqual(result["worst_frame"], 120)
        self.assertEqual(result["worst_fraction_over_8"], 0.5)
        self.assertEqual(result["fraction_over_8"], 0.25)
        self.assertIsNone(result["temporal_mae"])
        self.assertIsNone(stream.differences([(60, a, a)], False)["psnr_db"])
        with self.assertRaises(ValueError):
            stream.differences([(60, a, b[:, :1])], False)

    def test_reject_different_pose_or_wetness_even_between_gallery_shots(self):
        row = dict(eye=[0, 0, 0], pitch=0, yaw=0, sun=[0, 1, 0], sky_ev=None,
                   cloud_cover=1, water_view="Shaded", water=[[0, 0]])
        for key, value in [("pitch", 1), ("water", [[0.5, 0.6]])]:
            with patch.object(stream, "track", side_effect=[[row], [{**row, key: value}]]):
                with self.assertRaisesRegex(ValueError, f"different {key}"):
                    stream.paired_frames(Path("old"), Path("new"), True)

    def test_require_both_absolute_and_incremental_limits_and_all_frames(self):
        def sample(time, count=600):
            return {"frames": count, "ms": {"combined_gpu": {"p95": time}}}

        for old, new, passed in [(13.5, 13.7, True), (13.2, 13.4, True), (13.2, 13.400001, False),
                                 (13.0, 13.21, False), (13.6, 13.71, False)]:
            with patch.object(stream, "summarize", side_effect=[sample(old), sample(new)]):
                result = stream.profiles("old", "new", 1200)
                self.assertEqual(result["within_background_budget"], passed)
        with patch.object(stream, "summarize", side_effect=[sample(13), sample(13, 599)]):
            with self.assertRaises(ValueError):
                stream.profiles("old", "new", 1200)
