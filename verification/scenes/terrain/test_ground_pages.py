"""Verify matched-frame GPU comparisons without a capture or a GPU."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from ground_pages import breakdown, compare, summarize
from report import PRESETS, ground_times, measure
from sector_report import snapshot, vt_counters
from terrain_passes import frame_passes


def frame(index, opaque=4, vfx=(), interval=6):
    passes = [("scene_opaque", {"ns": opaque * 1000})]
    passes.extend(("vfx", {"ns": us * 1000}) for us in vfx)
    graph = 1000 * (opaque + sum(vfx) + 1)
    draw = dict(outcome="presented", draws=2, passes=passes, gpu={"ns": graph},
                present={"gpu": {"ns": 2000}}, cpu_ns={})
    return dict(frame=index, start=0, end=interval * 1_000_000, spans={}, submissions=[draw],
                counters={"ground_vt.submissions": 1, "ground_vt.gpu_ns": 3000})


class ReportTests(unittest.TestCase):
    def test_only_receiver_projection_is_charged_to_depth(self):
        feedback = [("camera projection", 13), ("virtual texture feedback", 11)]
        shadow = [("mark virtual shadow receivers", 3), ("update virtual shadow atlas", 4),
                  ("pack virtual shadow table", 2)]
        transforms = [("virtual shadow receiver transforms", 3)] * 2
        for receivers, depth, projections in [
            ([("receiver camera", 2), ("shared receiver depth", 7)], 9, 13),
            ([("camera projection", 2), ("virtual shadow receivers", 7)], 9, 15),
            ([("camera projection", 2), *transforms, ("virtual shadow receivers", 7)], 15, 15),
        ]:
            passes = feedback + receivers + shadow + [("scene_depth", 1), ("scene_opaque", 8)]
            groups, raw = frame_passes(iter(passes))
            self.assertEqual(raw["camera projection"], projections)
            self.assertEqual((groups["depth"], groups["other"]), (depth + 1, 24))
            self.assertEqual(sum(groups.values()), sum(raw.values()))
            self.assertEqual(ground_times(passes)["raster"], depth + 1 + 9 + 8)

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
        dedicated = ground_times(separate + [("scene_depth", 5)] + surface)
        self.assertEqual(dedicated, extra)
        for missing in (separate, shared[:2] + shared[3:], shadow, separate + shared,
                        shared[:1] + list(reversed(shadow)), shared + shared):
            with self.assertRaises(ValueError):
                ground_times(missing + surface)

    def test_both_reports_respect_indirect_upload_order_and_repeated_marks(self):
        passes = [("upload indirect templates", 17), ("virtual shadow receivers", 7),
                  ("meadow receiver depth", 2), ("mark virtual shadow receivers", 3),
                  ("mark virtual shadow receivers", 6), ("upload indirect templates", 1),
                  ("update virtual shadow atlas", 4), ("pack virtual shadow table", 2),
                  ("scene_depth", 5), ("scene_depth_recovered", 1), ("meadow surfaces", 6),
                  ("scene_opaque", 10), ("meadow motion", 2), ("temporal motion", 3),
                  ("water motion", 4), ("upload indirect templates", 8)]
        stages = ground_times(passes)
        self.assertEqual(stages["mark virtual shadow receivers"], 9)
        self.assertEqual(stages["raster"], 15 + 16 + 6 + 10)
        times = dict(graph=sum(ns for _, ns in passes), ground_vt=1, terrain_stream=2, present=3)
        times["combined_gpu"] = sum(times.values())
        groups, raw = breakdown(times, {"passes": [(key, {"ns": ns}) for key, ns in passes]})
        for key, report_key, expected in [
            ("depth", "scene_depth", 15), ("shadows", "shadow", 16), ("foliage", "foliage", 6),
            ("scene_opaque", "scene_opaque", 10), ("temporal", "temporal", 5),
            ("water_layer", "water_layer", 4),
        ]:
            self.assertEqual((groups[key], stages[report_key]), (expected, expected))
        self.assertEqual(raw["upload indirect templates"], 26)
        self.assertEqual(groups["other"], 25)
        self.assertEqual(groups.pop("combined_gpu"), sum(groups.values()))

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

    def test_raster_is_a_per_frame_sum_in_both_reports(self):
        job = dict(preset="terrain-rain", game_args=PRESETS["terrain-rain"],
                   mode="frame", memory=False, vsync=False, stall_at=None, frames=242, warmup=1)
        rows = [frame(1)]
        for i in range(2, 243):
            early = i % 2 == 0
            row = frame(i)
            if early:
                row["counters"].update({"foliage.path.early": 2, "foliage.path.split_late": 1})
            else:
                row["counters"]["foliage.path.forward_local"] = 1
            row["spans"] = {key: {"ns": 0} for key in
                            ("terrain_water", "terrain_water_maps", "terrain_drops")}
            labels = [("shared receiver depth", 1000 if early else 7000),
                      ("meadow surfaces", 6000) if early else ("meadow receiver depth", 1000),
                      ("mark virtual shadow receivers", 2000),
                      ("update virtual shadow atlas", 3000), ("pack virtual shadow table", 1000),
                      ("scene_opaque", 4000)]
            if not early:
                labels.append(("meadow motion", 3000))
            draw = row["submissions"][0]
            draw["passes"] = [(name, {"ns": ns}) for name, ns in labels]
            draw["gpu"]["ns"] = sum(ns for _, ns in labels)
            rows.append(row)
        root = self.a.parent
        self.a = root / "frames.ndjson"
        self.run_pair(rows, rows)
        stages = ("graph_build", "compile", "native.prepare", "native.record",
                  "native.submit", "native.retire", "update")
        summary = dict(aligned=241, cpu_ms={key: dict(n=241, p95=0) for key in stages},
                       fps=60, interval_ms={"p95": 0}, gpu_ms={"p95": 0}, over_budget=0)
        (root / "summary.json").write_text(json.dumps(summary), encoding="utf-8")
        rain = measure(root, job)
        ground = summarize([self.a], 1)
        self.assertEqual(ground["frames"], 241)
        self.assertEqual(ground["foliage_paths"], {"early": 242, "split_late": 121, "forward_local": 120})
        self.assertEqual(ground["foliage_paths"], rain["foliage_paths"])
        self.assertEqual(ground["ms"]["foliage"]["mean"], round(.006 * 121 / 241, 7))
        self.assertEqual(ground["ms"]["meadow_motion"]["p95"], .003)
        self.assertEqual(ground["ms"]["shadow_atlas"]["p95"], .003)
        self.assertEqual(ground["ms"]["raster"]["p95"], .018)
        self.assertEqual(ground["ms"]["raster"]["p95"], rain["raster_p95_ms"])

    def test_path_counts_across_views_are_matched_and_summarized(self):
        left, right = frame(2), frame(2)
        paths = {"forward_fill": 1, "forward_other": 2, "visibility": 3}
        for row in (left, right):
            row["counters"].update({"foliage.path." + key: n for key, n in paths.items()})
            draw = row["submissions"][0]
            draw["passes"] *= sum(paths.values())
            draw["gpu"]["ns"] *= sum(paths.values())
        right["counters"]["foliage.path.visibility"] += 1
        with self.assertRaisesRegex(ValueError, "different work at frame 2"):
            self.run_pair([frame(1), left], [frame(1), right])
        self.assertEqual(summarize([self.a], 0, 1)["foliage_paths"], {})
        result = summarize([self.a], 0)
        self.assertEqual(result["foliage_paths"], paths)
        self.assertEqual(result["counters"], {"submissions": 2})

    def test_forest_counters_and_cpu_spans_remain_separate_from_ground_transfers(self):
        rows = [frame(i) for i in (1, 2, 3)]
        for i, row in enumerate(rows):
            row["spans"].update(terrain_woodland={"ns": i * 5000}, submit={"ns": i * 30000})
            row["counters"].update({"woodland.lod1": i, "woodland.triangles": 15 * i})
        self.run_pair(rows, rows)
        summary = summarize([self.a], 1)
        self.assertEqual(summary["woodland"], {"lod1": 3, "triangles": 45})
        self.assertEqual(summary["draws"], 4)
        self.assertEqual(summary["counters"], {"submissions": 2})
        self.assertEqual(summary["ms"]["terrain_woodland_cpu"]["mean"], .0075)
        self.assertEqual(summary["ms"]["submit_cpu"]["p95"], .06)
        other = frame(3)
        other["counters"]["woodland.lod1"] = 1
        with self.assertRaisesRegex(ValueError, "different work at frame 3"):
            self.run_pair(rows, [*rows[:2], other])

    def test_combined_gpu_budget_uses_the_exact_60hz_period(self):
        rows = [frame(1), frame(2), frame(3)]
        for i, row in enumerate(rows):
            # Includes 3 us of ground transfers and 2 us of presentation.
            row["submissions"][0]["gpu"]["ns"] = 16_666_666 - 5000 + (i != 1)
        self.run_pair(rows, rows)
        self.assertEqual(summarize([self.a], 1)["over_60hz"], 1)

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
        for key in ("draws", "passes", "vt", "foliage"):
            changed = frame(2, vfx=(2,), interval=12)
            draw = changed["submissions"][0]
            if key == "draws":
                draw["draws"] += 1
            elif key == "passes":
                draw["passes"].reverse()
            elif key == "foliage":
                changed["counters"]["foliage.path.forward_fill"] = 1
            else:
                changed["counters"]["ground_vt.generated"] = 1
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "frame 2"):
                self.run_pair([frame(1), frame(2, vfx=(2,))], [frame(1), changed], 10)
        with self.assertRaises(ValueError):
            self.run_pair([frame(1)], [frame(1), frame(2)])


if __name__ == "__main__":
    unittest.main()
