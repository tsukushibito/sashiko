"""Verify matched-frame GPU comparisons without a capture or a GPU."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from ground_pages import compare, summarize
from report import ground_times
from sector_report import snapshot, vt_counters


def frame(index, opaque=4, vfx=(), interval=6):
    passes = [("scene_opaque", {"ns": opaque * 1000})]
    passes.extend(("vfx", {"ns": us * 1000}) for us in vfx)
    graph = 1000 * (opaque + sum(vfx) + 1)
    draw = dict(outcome="presented", draws=2, passes=passes, gpu={"ns": graph},
                present={"gpu": {"ns": 2000}}, cpu_ns={})
    return dict(frame=index, start=0, end=interval * 1_000_000, spans={}, submissions=[draw],
                counters={"ground_vt.submissions": 1, "ground_vt.gpu_ns": 3000})


class ReportTests(unittest.TestCase):
    def test_shared_receivers_are_charged_once_with_optional_cover(self):
        shadow = [("mark virtual shadow receivers", 3), ("update virtual shadow atlas", 4),
                  ("pack virtual shadow table", 2)]
        surface = [("scene_opaque", 10)]
        shared = [("shared receiver depth", 7), *shadow]
        self.assertEqual(ground_times(shared + surface)["scene_depth"], 7)
        extra = ground_times(shared + [("scene_depth", 5)] + surface)
        self.assertEqual((extra["scene_depth"], extra["shadow"]), (12, 9))
        for passes in (shared[:1] + [("meadow surfaces", 6)] + shadow,
                       shared + [("meadow surfaces", 6)]):
            stages = ground_times(passes + surface)
            self.assertEqual((stages["scene_depth"], stages["foliage"], stages["shadow"]), (7, 6, 9))
        separate = [("virtual shadow receivers", 7), *shadow]
        old = ground_times(separate + [("scene_depth", 5)] + surface)
        self.assertEqual((old["scene_depth"], old["shadow"]), (5, 16))
        for missing in (separate, shared[:2] + shared[3:], shadow, separate + shared):
            with self.assertRaises(ValueError):
                ground_times(missing + surface)

    def test_physical_evictions_are_separate_from_input_replacement(self):
        values = vt_counters("stream: StreamStats { evicted: 20, failed: 0 }, "
                             "inputs: GroundSourceStats { evicted: 1, failed: 2 }, submissions: 24 ")
        self.assertEqual(values, {"evicted": 20, "failed": 0, "submissions": 24,
                                  "inputs": {"evicted": 1, "failed": 2}})

    def test_reset_is_not_a_resource_change(self):
        line = "calls: 0, " * 7 + "native: [0,0,0,0,0,0,0,1,72], overflowed: false"
        self.assertEqual(snapshot(line), {"rust": 0, "vma": 0, "native": 1})
        with self.assertRaises(ValueError):
            snapshot(line.replace('false', 'true'))
        with self.assertRaises(ValueError):
            snapshot('calls: 1')


class CompareTests(unittest.TestCase):
    def setUp(self):
        root = TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.a, self.b = (Path(root.name) / name for name in ("left", "right"))

    def run_pair(self, left, right, limit=None):
        for path, frames in [(self.a, left), (self.b, right)]:
            path.write_text("{}\n" + "".join(json.dumps(f) + "\n" for f in frames), encoding="utf-8")
        return compare([self.a], [self.b], 0, limit)

    def test_mesh_transfers_require_a_timestamp_and_count_once(self):
        right = frame(1)
        right["counters"].update({"terrain_stream.submissions": 1,
                                  "terrain_stream.transfer_bytes": 1048576})
        with self.assertRaisesRegex(ValueError, "sector GPU timing"):
            self.run_pair([frame(1)], [right])
        left = frame(1)
        left["counters"].update(right["counters"])
        left["counters"]["terrain_stream.gpu_ns"] = 1000
        right["counters"]["terrain_stream.gpu_ns"] = 751000
        groups = self.run_pair([left], [right])["ms"]
        self.assertEqual(groups["combined_gpu"]["mean_delta"], .75)
        self.assertEqual(groups["terrain_stream"]["mean_delta"], .75)
        self.assertEqual(groups["ground_vt"]["mean_delta"], 0.)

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

    def test_jump_window_counts_requests_and_delayed_publication_across_runs(self):
        for path, delay, requests in [(self.a, 1, 3), (self.b, 2, 7)]:
            rows = [frame(i) for i in range(1, 6)]
            rows[1]["counters"].update({"ground_vt.requests": requests, "ground_vt.hits": 2,
                                        "ground_vt.blocked_requests": 1, "ground_vt.generated": 4})
            for i in [0, 1 + delay, 4]:
                rows[i]["counters"]["ground_vt.published"] = 4
            path.write_text("{}\n" + "".join(json.dumps(f) + "\n" for f in rows), encoding="utf-8")
        data = summarize([self.a, self.b], 1, 4)
        self.assertEqual(data["frames"], 6)
        self.assertEqual(data["hit_rate"], .4)
        self.assertEqual(data["counters"]["published"], 8)
        self.assertEqual(data["events"]["published"], {"first": 3, "last": 4})
        self.assertEqual(data["events"]["blocked_requests"]["last"], 2)
        self.assertIsNone(summarize([self.a], 2, 3)["hit_rate"])
        with self.assertRaisesRegex(ValueError, "end frame"):
            summarize([self.a], 0, 6)
        with self.assertRaisesRegex(ValueError, "follow warmup"):
            summarize([self.a], 1, 1)

    def test_bounded_pair_compares_only_the_selected_frames(self):
        left = [frame(i) for i in range(1, 5)]
        right = [frame(i, opaque=8) for i in range(1, 5)]
        self.run_pair(left, right)
        report = compare([self.a], [self.b], 1, None, 3)
        self.assertEqual(report["pairs"], 2)
        self.assertEqual(report["ms"]["combined_gpu"]["mean_delta"], .004)
        with self.assertRaisesRegex(ValueError, "end frame"):
            compare([self.a], [self.b], 1, None, 5)

    def test_invalid_demand_does_not_count_as_hits(self):
        for key in ("hits", "blocked_requests"):
            row = frame(1)
            row["counters"].update({"ground_vt.requests": 1, "ground_vt." + key: 2})
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "inconsistent VT demand"):
                self.run_pair([row], [row])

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
