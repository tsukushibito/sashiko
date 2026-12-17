"""Safety checks for closing one issue in a shared checkout."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import task_outputs


class CleanupTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.issue = "sashiko-demo.1"
        self.scratch = self.root / "task-runs" / self.issue
        self.build = self.root / "target/isolated" / self.issue
        self.other = self.root / "task-runs/sashiko-demo"
        self.shared = self.root / "target/release"
        for path in (self.scratch, self.build, self.other, self.shared):
            path.mkdir(parents=True)
            (path / "data").write_bytes(b"keep")

    def apply(self, status="closed", notes=""):
        closed = [{"id": self.issue, "status": status}]
        active = [{"id": "sashiko-demo", "notes": notes}]
        with patch("subprocess.check_output", side_effect=[json.dumps(closed), json.dumps(active)]):
            task_outputs.cleanup(self.root, self.issue, True)

    def test_preview_then_close_preserves_parent_and_shared_cache(self):
        task_outputs.cleanup(self.root, self.issue, False)
        self.assertTrue(self.scratch.exists() and self.build.exists())
        self.apply(notes="task-runs/sashiko-demo.10/game")
        self.assertFalse(self.scratch.exists() or self.build.exists())
        for path in (self.other, self.shared):
            self.assertEqual((path / "data").read_bytes(), b"keep")

    def test_refuse_active_or_referenced_outputs(self):
        with self.assertRaises(ValueError):
            self.apply(status="in_progress")
        for path in ("task-runs/sashiko-demo.1/game", r"target\isolated\sashiko-demo.1"):
            with self.assertRaises(ValueError):
                self.apply(notes=path)
        self.assertTrue(self.scratch.exists() and self.build.exists())

    def test_preflight_both_roots_before_removal(self):
        (self.build / ".git").mkdir()
        with self.assertRaises(ValueError):
            self.apply()
        self.assertTrue(self.scratch.exists() and self.build.exists())

    def test_reject_path_instead_of_id(self):
        with self.assertRaises(ValueError):
            task_outputs.cleanup(self.root, "sashiko-demo/../../target/release", True)

    def test_refuse_nested_link(self):
        link = self.build / "link"
        if os.name == "nt":
            import _winapi
            _winapi.CreateJunction(str(self.shared), str(link))
        else:
            link.symlink_to(self.shared, target_is_directory=True)
        with self.assertRaises(ValueError):
            self.apply()
        self.assertTrue(self.scratch.exists() and self.shared.exists())


if __name__ == "__main__":
    unittest.main()
