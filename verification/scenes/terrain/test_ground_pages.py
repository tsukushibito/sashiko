"""Verify matched-frame GPU comparisons without a capture or a GPU."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from ground_pages import compare


def frame(index, opaque=4, vfx=(), interval=6):
    passes = [("scene_opaque", {"ns": opaque * 1000})]
    passes.extend(("vfx", {"ns": us * 1000}) for us in vfx)
    graph = 1000 * (opaque + sum(vfx) + 1)
    draw = dict(outcome="presented", draws=2, passes=passes, gpu={"ns": graph},
                present={"gpu": {"ns": 2000}}, cpu_ns={})
    return dict(frame=index, start=0, end=interval * 1_000_000, spans={}, submissions=[draw],
                counters={"ground_vt.submissions": 1, "ground_vt.gpu_ns": 3000})


class CompareTests(unittest.TestCase):
    def setUp(self):
        root = TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.a, self.b = (Path(root.name) / name for name in ("left", "right"))

    def run_pair(self, left, right, limit=None):
        for path, frames in [(self.a, left), (self.b, right)]:
            path.write_text("{}\n" + "".join(json.dumps(f) + "\n" for f in frames), encoding="utf-8")
        return compare([self.a], [self.b], 0, limit)

    def test_repeated_and_absent_passes_and_pairwise_filter(self):
        left = [frame(1, vfx=(2, 4)), frame(2), frame(3, interval=10), frame(4)]
        right = [frame(1, vfx=(4, 6)), frame(2, opaque=2), frame(3), frame(4, interval=12)]
        result = self.run_pair(left, right, 10)
        self.assertEqual((result["pairs"], result["retained"]), (4, 2))
        self.assertEqual(result["pass_mean_delta_ms"]["vfx"], .002)
        groups = result["ms"]
        self.assertEqual(groups["combined_gpu"]["left_mean"], .013)
        self.assertEqual(groups["combined_gpu"]["mean_delta"], .001)
        self.assertAlmostEqual(sum(v["mean_delta"] for k, v in groups.items() if k != "combined_gpu"),
                               groups["combined_gpu"]["mean_delta"])

    def test_mismatched_work_is_rejected_even_on_slow_frames(self):
        for key in ("draws", "passes", "vt"):
            changed = frame(2, vfx=(2,), interval=12)
            draw = changed["submissions"][0]
            if key == "draws":
                draw["draws"] += 1
            elif key == "passes":
                draw["passes"].reverse()
            else:
                changed["counters"]["ground_vt.generated"] = 1
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "frame 2"):
                self.run_pair([frame(1), frame(2, vfx=(2,))], [frame(1), changed], 10)
        with self.assertRaises(ValueError):
            self.run_pair([frame(1)], [frame(1), frame(2)])


if __name__ == "__main__":
    unittest.main()
