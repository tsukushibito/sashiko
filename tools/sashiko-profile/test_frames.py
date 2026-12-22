"""Offline regression coverage for the frame capture and query contract."""

import io
import json
from unittest.mock import patch
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import frame_capture as capture
import frame_data as data
import frames


def anchor(n, ticks=None):
    return dict(qpc=2**58 + n, gpu=n if ticks is None else ticks, deviation_ns=None, call_ns=5000)


def clock(*pairs):
    return dict(origin_qpc=2**58, frequency=10**9, origin_bound_ns=100, anchors=list(pairs))


def gpu(start):
    return dict(ns=1_000_000, bits=64, ticks=[start, start + 1_000_000], period=1.0)


def record(i):
    start = (i - 1) * 20_000_000
    part = dict(ns=100_000, start=start, end=start + 100_000, calls=1)
    return dict(
        frame=i,
        start=start,
        end=start + 20_000_000,
        spans=dict(draw=part, submit=part),
        counters=dict(retries=i),
        submissions=[
            dict(
                graph=i,
                submission=i,
                draws=120,
                outcome="presented",
                cpu_ns={},
                gpu=gpu(start + 500_000),
                present=dict(cpu_ns={}, gpu=gpu(start + 2_000_000)),
                passes=[["depth", gpu(start + 500_000)], ["depth", gpu(start + 700_000)]],
            )
        ],
    )


class FrameTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name)
        self.meta = dict(
            schema=1,
            mode="frame",
            frames=3,
            warmup=1,
            api="vulkan",
            preset="forest-flight",
            vsync=True,
            cpu="system",
            cpu_time=dict(frames=2, thread_ns=30_000_000, process_ns=45_000_000),
        )

    def write(self, rows):
        header = dict(version=1, clock=clock(anchor(0), anchor(60_000_000)))
        (self.path / "frames.ndjson").write_text(
            "\n".join(map(json.dumps, [header, *rows])), encoding="utf8"
        )
        data.index(self.path, self.meta)

    def test_run_validates_mode_and_rate_before_launch(self):
        base = ["frames", "run", "--preset", "scene", "--exe", "test"]
        with patch.object(capture, "launch", lambda a: (a.present_mode, a.max_fps)):
            for args, expected in (
                ([], ("fifo", None)),
                (["--no-vsync"], ("immediate", None)),
                (["--api", "vulkan", "--present-mode", "mailbox", "--max-fps", "75"], ("mailbox", 75)),
            ):
                with patch("sys.argv", base + args):
                    self.assertEqual(frames.main(), expected)
            for args in (["--max-fps", "0"], ["--max-fps", "65536"], ["--present-mode", "mailbox"],
                         ["--no-vsync", "--present-mode", "fifo"]):
                with patch("sys.argv", base + args), patch("sys.stderr", io.StringIO()):
                    with self.assertRaises(SystemExit) as error:
                        frames.main()
                    self.assertEqual(error.exception.code, 2)

    def test_pacing_wait_is_accounted_once(self):
        row = record(1)
        row["spans"]["frame_pacing"] = dict(ns=12_000_000, start=100_000, end=12_100_000, calls=2)
        data.annotate(row, clock(anchor(0), anchor(60_000_000)))
        self.assertEqual(row["unclassified_ns"], 7_900_000)

    def test_presentation_mode_and_rate_are_independent_comparison_conditions(self):
        self.meta.update(present_mode="fifo")
        self.write([record(i) for i in (1, 2, 3)])
        after = self.path / "mailbox"
        after.mkdir()
        (after / "frames.ndjson").write_bytes((self.path / "frames.ndjson").read_bytes())
        data.index(after, dict(self.meta, present_mode="mailbox", max_fps=75))
        self.assertEqual(data.summary(after)["max_fps"], 75)
        self.assertEqual(data.compare(self.path, after)["conditions_changed"], {
            "present_mode": ["fifo", "mailbox"], "max_fps": [None, 75]
        })

    def test_recipes_bind_additional_inputs_only_when_used(self):
        source = self.path.resolve()
        profiles = capture.ROOT / "examples/echoes-of-the-valley/profile"
        tour = capture.recipe(profiles / "valley-tour.toml")
        flight = capture.recipe(profiles / "forest-flight.toml")
        with self.assertRaisesRegex(ValueError, "package.json"):
            capture.capture_inputs(source, tour)
        (source / "package.json").write_text('{"files":[]}', encoding="utf8")
        game = capture.capture_inputs(source, tour)
        archive = source / "forest-trial.sfr"
        for empty in (False, True):
            if empty:
                archive.touch()
            with self.assertRaisesRegex(ValueError, "forest-trial"):
                capture.capture_inputs(source, flight)
        archive.write_bytes(b"first")
        before = capture.capture_inputs(source, flight)
        self.assertEqual(before["input_sha256"], {archive.name: capture.digest(archive)})
        self.meta.update(before)
        self.write([record(i) for i in (1, 2, 3)])
        archive.write_bytes(b"second")
        self.assertEqual(game, capture.capture_inputs(source, tour))
        later = self.path / "later"
        later.mkdir()
        self.meta.update(capture.capture_inputs(source, flight))
        (later / "frames.ndjson").write_bytes((self.path / "frames.ndjson").read_bytes())
        data.index(later, self.meta)
        diff = data.compare(self.path, later)["conditions_changed"]
        self.assertEqual(diff, {"input_sha256": [before["input_sha256"], {archive.name: capture.digest(archive)}]})

    def test_external_project_needs_neither_git_nor_a_shipping_recipe(self):
        root = self.path.resolve()
        before = capture.capture_inputs(root, {})
        (root / "texture").write_bytes(b"one")
        self.assertNotEqual(before["assets"], capture.capture_inputs(root, {})["assets"])
        self.assertEqual(capture.revision(root), (None, None))
        with self.assertRaises(ValueError):
            capture.capture_inputs(root, {"inputs": ["../other"]})
        for value in ['exe = "app"', 'args = ["--frames=2"]', 'args = ["--render-threads", "8"]',
                      'inputs = "file"', 'args = [42]']:
            path = root / "recipe.toml"
            path.write_text(value, encoding="utf8")
            with self.assertRaises(ValueError):
                capture.recipe(path)

    def test_processor_samples_include_zero_and_exclude_warmup_and_retries(self):
        rows = [record(i) for i in (1, 2, 3)]
        for r, n in zip(rows, [5, 0, 65]):
            r["counters"].update({"cpu.update": n, "cpu.presented": 0, "window.focused": int(n == 0)})
        self.write(rows)
        summary = data.summary(self.path)
        self.assertEqual(summary["processor_samples"], {"update": {"0": 1, "65": 1}, "presented": {"0": 2}})
        self.assertEqual(summary["window_focus"], {"focused": 1, "unfocused": 1})

    def test_game_thread_policy_is_independent_of_process_control(self):
        for mode in ("system", "high-qos", "cpu-sets"):
            self.assertEqual(capture.cpu_policies(mode), ("system", mode))
        self.assertEqual(capture.cpu_policies("performance-cores"), ("performance-cores", "system"))

    def test_render_preparation_uses_whole_frame_sums_without_gpu_or_nested_spans(self):
        rows = [record(i) for i in (1, 2, 3)]
        for row, scene, graph in zip(rows, [15, 1, 4], [1, 5, 2]):
            row["submissions"][0]["gpu"] = {"missing": "NotReady"}
            for key, value in dict(scene=scene, graph_build=graph, compile=1, classify=1).items():
                row["spans"][key] = dict(row["spans"]["draw"], ns=value * 1_000_000)
        self.meta["render_threads"] = dict(requested="auto", applied=2)
        self.write(rows)
        summary = data.summary(self.path)
        self.assertEqual(summary["render_preparation_ms"], data.stats([7_000_000] * 2))
        self.assertIsNone(summary["gpu_ms"])
        self.assertEqual(summary["render_threads"], self.meta["render_threads"])
        after = self.path / "serial"
        after.mkdir()
        (after / "frames.ndjson").write_bytes((self.path / "frames.ndjson").read_bytes())
        serial = dict(requested="1", applied=1)
        data.index(after, dict(self.meta, render_threads=serial))
        diff = data.compare(self.path, after)
        self.assertEqual(diff["render_preparation_ms"]["p50"], [7, 7])
        self.assertEqual(diff["conditions_changed"], {"render_threads": [self.meta["render_threads"], serial]})

    def test_requested_render_threads_require_a_matching_report(self):
        self.assertIsNone(capture.render_threads_status({}, None))
        capped = dict(requested="8", applied=4)
        self.assertEqual(capture.render_threads_status({"render_threads": capped}, "8"), capped)
        for bad in (None, {}, capped, dict(requested="1", applied=0), dict(requested="1", applied=2),
                    dict(requested="1", applied=True)):
            with self.assertRaises(ValueError):
                capture.render_threads_status({"render_threads": bad}, "1")

    def test_thread_fallback_appears_in_comparisons_and_cannot_hide_missing_data(self):
        status = dict(requested="cpu-sets", applied="system", fallback="existing-policy", cores=None)
        self.meta.update(
            cpu="cpu-sets",
            frame_thread=capture.frame_thread_status({"frame_thread": status}, "cpu-sets"),
        )
        self.write([record(i) for i in (1, 2, 3)])
        self.assertEqual(data.summary(self.path)["frame_thread"], status)
        after = self.path / "applied"
        after.mkdir()
        active = dict(status, applied="cpu-sets", fallback=None, cores={"logical_mask": 7})
        (after / "manifest.json").write_text(json.dumps(dict(self.meta, frame_thread=active)))
        (after / "summary.json").write_bytes((self.path / "summary.json").read_bytes())
        self.assertEqual(
            data.compare(self.path, after)["conditions_changed"], {"frame_thread": [status, active]}
        )
        for bad in (None, {}, dict(status, requested="system"), dict(status, fallback=None),
                    dict(active, cores=None), dict(active, applied="high-qos")):
            with self.assertRaises(ValueError):
                capture.frame_thread_status({"frame_thread": bad}, "cpu-sets")

    def test_counter_wrap_and_missing_calibration(self):
        graph = dict(gpu(12), bits=16)
        calibrated = clock(anchor(0, 65520), anchor(100, 84))
        self.assertEqual(data.alignment(calibrated, graph, 50)["start"], 28)
        for bad in (
            clock(),
            clock(anchor(0)),
            clock(anchor(0), anchor(37000)),
            clock(anchor(0), anchor(10)),
            clock(anchor(0), anchor(1000000, 80000)),
        ):
            self.assertIsNone(data.alignment(bad, graph, 20))
        self.assertIsNone(data.alignment(calibrated, {"missing": "NotReady"}, 50))

    def test_reject_uncertain_clock_or_drift(self):
        for end in (anchor(10000000, 11000000), dict(anchor(10000000), deviation_ns=300000)):
            self.assertIsNone(data.alignment(clock(anchor(0), end), gpu(1000), 2000))

    def test_retry_counts_no_nested_double_count_and_repeated_passes(self):
        a, b, c = map(record, [1, 2, 3])
        b["submissions"].insert(0, dict(b["submissions"][0], outcome="discarded", present=None))
        self.write([a, b, c])
        info = data.summary(self.path)
        self.assertEqual(info["aligned"], 2)
        self.assertEqual(info["present_aligned"], 2)
        self.assertEqual(data.details(self.path, 2, 0)[0]["gpu_start_from_frame_ms"], 0.5)
        self.assertEqual(info["retries"], 5)
        self.assertEqual(info["passes_ms"]["depth"], 2)
        self.assertEqual(info["cpu_time_ms_per_frame"]["thread"], 15)
        self.assertEqual([row["frame"] for row in data.slow(self.path)], [2, 3])
        self.assertEqual(data.details(self.path, 2, 0)[0]["unclassified_ms"], 19.9)
        self.assertEqual(len(data.details(self.path, 1, 1)), 2)
        self.assertEqual(data.compare(self.path, self.path)["conditions_changed"], {})

    def test_baseline_and_comparison(self):
        self.write(map(record, [1, 2, 3]))
        baseline = self.path / "baseline"
        baseline.mkdir()
        (baseline / "intervals.json").write_text("[100,10,30]", encoding="utf8")
        data.index(baseline, dict(self.meta, mode="baseline", cpu="performance-cores"))
        self.assertEqual(data.slow(baseline)[0]["frame"], 3)
        info = data.compare(baseline, self.path)
        self.assertEqual(set(info["conditions_changed"]), {"mode", "cpu"})
        self.assertEqual(info["interval_ms"]["mean"], [20, 20])
        self.assertEqual(info["interval_ms"]["p99"], [30, 20])
        self.assertIsNone(data.summary(baseline)["gpu_ms"])

    def test_import_common_report_and_preserve_unknown_configuration(self):
        self.write([record(1), record(2), record(3)])
        folder = self.path / "third-party"
        info = data.import_report(self.path / "frames.ndjson", folder, "test", "d3d12", 1, None)
        self.assertIsNone(info["vsync"])
        self.assertIsNone(info["cpu_time_ms_per_frame"])
        self.assertEqual(info["preset"], "test")
        with self.assertRaises(FileExistsError):
            data.import_report(self.path / "frames.ndjson", folder, "test", "d3d12", 1, None)

    def test_discontinuity(self):
        with self.assertRaisesRegex(ValueError, "Discontinuous"):
            self.write([record(1), record(3)])

    def test_incomplete(self):
        with self.assertRaisesRegex(ValueError, "Expected 3 frames"):
            self.write([record(1)])

    def test_double_presentation(self):
        row = record(1)
        row["submissions"] *= 2
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            self.write([row])
