"""Verify matched-frame GPU comparisons without a capture or a GPU."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from ground_pages import compare, summarize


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

    def test_shadow_requests_and_post_effects_sum_within_each_frame(self):
        rows = [frame(i) for i in range(1, 4)]
        for row, passes in zip(rows, [
            [("post_horizon.comp", 9), ("post_occlude.comp", 1), ("mark virtual shadow receivers", 7)],
            [("post_zpair.comp", 1), ("post_zreduce.comp", 3), ("post_zreduce.comp", 2),
             ("post_trace.comp", 1), ("post_reflect.comp", 1)],
            [("post_horizon.comp", 1), ("post_trace.comp", 2)],
        ], strict=True):
            draw = row["submissions"][0]
            for name, us in passes:
                draw["passes"].append((name, {"ns": us * 1000}))
                draw["gpu"]["ns"] += us * 1000
        self.run_pair(rows, rows)
        timing = summarize([self.a], 0)["ms"]
        self.assertEqual(timing["shadow_requests"]["median"], 0)
        self.assertEqual(timing["shadow_requests"]["p95"], .007)
        self.assertEqual(timing["ao"]["median"], .001)
        self.assertEqual(timing["ssr"]["median"], .002)
        self.assertEqual(timing["ao_ssr"]["median"], .008)
        self.assertEqual(timing["ao_ssr"]["p95"], .010)

    def test_source_transfer_requires_a_timed_submission(self):
        row = frame(1)
        row["counters"]["ground_vt.source_bytes"] = 256
        self.run_pair([row], [row])
        summary = summarize([self.a], 0)
        self.assertEqual(summary["counters"]["source_bytes"], 256)
        self.assertEqual(summary["ms"]["combined_gpu"]["median"], .010)
        row["counters"] = {"ground_vt.source_bytes": 256}
        with self.assertRaisesRegex(ValueError, "incomplete GPU timing"):
            self.run_pair([row], [row])

    def test_tail_includes_stalls_and_excludes_warmup(self):
        rows = [frame(1, opaque=40000)] + [frame(i) for i in range(2, 102)]
        rows[2] = frame(3, opaque=11000)
        rows[17] = frame(18, opaque=20000)
        self.run_pair(rows, rows)
        timing = summarize([self.a], 1)["ms"]["combined_gpu"]
        self.assertEqual(timing["p95"], .010)
        self.assertEqual(timing["p99"], 11.006)
        self.assertEqual(timing["max"], 20.006)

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
