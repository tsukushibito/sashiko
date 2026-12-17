"""WindowGame capture protocol and artifact checks without a GPU."""
import sys
from pathlib import Path
import queue
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tracy import controller


class ControllerTests(unittest.TestCase):
    def test_plan_requires_verified_connected_target(self):
        with tempfile.TemporaryDirectory() as root:
            binary = Path(root) / "game.exe"
            binary.write_bytes(b"fixture")
            plan = dict(binary=controller.file_identity(binary), tools={}, mode="connected",
                        command=[str(binary.resolve())])
            controller.validate_plan(plan)
            for change in (dict(mode="disconnected"), dict(command=["another.exe"])):
                with self.assertRaises(ValueError):
                    controller.validate_plan({**plan, **change})

    def test_window_nonce_required_at_both_boundaries(self):
        plan = {"target_environment": {"SASHIKO_CAPTURE_ID": "current"}}
        for ready in (True, False):
            controller.check_window({"capture_id": "current"}, plan, ready=ready)
            for payload in ({}, {"capture_id": "previous"}):
                with self.assertRaisesRegex(ValueError, "READY" if ready else "DONE"):
                    controller.check_window(payload, plan, ready=ready)

    def test_wrong_protocol_pid_or_out_of_order_event_fails(self):
        process = SimpleNamespace(pid=12, poll=lambda: None)
        for event in (("SASHIKO_READY", {"pid": 13}), ("SASHIKO_DONE", {"pid": 12}), ("ERROR", "malformed JSON")):
            events = queue.Queue()
            events.put(event)
            with self.subTest(event=event), self.assertRaisesRegex(ValueError, "Expected owned"):
                controller.wait_event(process, events, "SASHIKO_READY", lambda: None)

    def test_tool_or_input_modification_after_planning_is_detected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "tool.exe"
            path.write_bytes(b"fixture")
            record = controller.file_identity(path)
            controller.verify_file(record)
            path.write_bytes(b"replacement")
            with self.assertRaisesRegex(ValueError, "identity changed"):
                controller.verify_file(record)

    def test_failed_export_retains_stage_error_and_prior_success(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            result = {"stages": {"help": {"status": "passed"}}}
            with patch.object(controller, "run_logged", side_effect=subprocess.TimeoutExpired(["fixture"], 1)):
                with self.assertRaises(subprocess.TimeoutExpired):
                    controller.export_stage(result, ["fixture"], output, "inclusive", 1)
            self.assertEqual(result["stages"]["help"]["status"], "passed")
            self.assertEqual(result["stages"]["inclusive"]["status"], "failed")
            self.assertIn("TimeoutExpired", result["stages"]["inclusive"]["error"])
            self.assertIn("finished_utc", result["stages"]["inclusive"])


if __name__ == "__main__":
    unittest.main()
