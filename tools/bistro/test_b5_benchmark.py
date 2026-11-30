"""Raw timing contracts for the Bistro benchmark."""
import unittest

import b5_benchmark as benchmark
from test_measure_runtime import report, input_plan


def measured(timing=False, api="vulkan"):
    value = report(gpu=timing, api=api)
    value["measurement"]["frame_samples"] = [
        {"frame": index, "phase_ns": [100] * 5,
         "poll_calls_elapsed_ns": 25, "yield_elapsed_ns": 50,
         "active_host_elapsed_ns": 425, "iteration_wall_ns": 1000,
         "gpu_ns": 100_000 if timing else None} for index in range(10)]
    value["measurement"]["steady_state_window"] = {"frames": 10, "host_pending_at_start": 2, "host_pending_at_end": 2,
        "cpu": value["measurement"]["cpu"], "wall_ns": 999_999_000}
    value["measurement"]["drain_tail_wall_ns"] = 1000
    return value


class TimingTests(unittest.TestCase):
    def test_active_host_wait_charged_cpu_and_latency_have_distinct_metrics(self):
        metric = benchmark.renderer_metrics(measured(), {"variant": "vulkan", "timing": False}, input_plan())
        self.assertEqual(metric["distributions"]["active_host_ms"]["p95"], .000425)
        self.assertEqual(metric["distributions"]["poll_and_retire_ms"]["p95"], .0001)
        self.assertEqual(metric["distributions"]["yield_ms"]["p95"], .00005)
        self.assertEqual(metric["scalars"]["main_thread_charged_cpu_ms_per_frame"], 40)
        self.assertEqual(metric["scalars"]["wall_ms_per_frame"], 100)
        self.assertEqual(metric["scalars"]["offscreen_throughput_fps"], 10)
        self.assertEqual(metric["scalars"]["stationary_process_charged_cpu_ms_per_frame"], 60)
        self.assertNotIn("process_charged_cpu_ms_per_frame", metric["distributions"])
        self.assertNotIn("gpu_ms", metric["distributions"])
        self.assertNotIn("fps", metric["build_to_observed_completion_latency"])
        timed = benchmark.renderer_metrics(measured(True), {"variant": "vulkan", "timing": True}, input_plan())
        self.assertEqual(timed["distributions"]["gpu_ms"]["p99"], .1)

    def test_rejects_missing_frames_wrong_sum_overlap_and_unrequested_gpu(self):
        mutations = [
            lambda r: r["measurement"]["frame_samples"].pop(),
            lambda r: r["measurement"]["frame_samples"][0].update(frame=1),
            lambda r: r["measurement"]["frame_samples"][0].update(phase_ns=[100] * 4),
            lambda r: r["measurement"]["frame_samples"][0].update(active_host_elapsed_ns=525),
            lambda r: r["measurement"]["frame_samples"][0].update(yield_elapsed_ns=100),
            lambda r: r["measurement"]["frame_samples"][0].update(gpu_ns=1),
            lambda r: r["measurement"]["frame_samples"][0].pop("gpu_ns"),
            lambda r: r["measurement"]["phase_totals_ns"].update(build=1001),
        ]
        for mutate in mutations:
            value = measured()
            mutate(value)
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                benchmark.renderer_metrics(value, {"variant": "vulkan", "timing": False}, input_plan())
        for gpu in (None, 0, -1, True, float("nan")):
            value = measured(True)
            value["measurement"]["frame_samples"][0]["gpu_ns"] = gpu
            with self.subTest(gpu=gpu), self.assertRaises(ValueError):
                benchmark.renderer_metrics(value, {"variant": "vulkan", "timing": True}, input_plan())
