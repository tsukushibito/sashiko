"""SDK-free coverage for the standalone watercolor cook."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "xtask/shaders/cook_watercolor.py"


class WatercolorReview(unittest.TestCase):
    def test_source_recipe_and_stage_inventory_are_reviewed(self):
        subprocess.run(
            [sys.executable, "-B", SCRIPT, "--sources-only"],
            cwd=ROOT, check=True, stdout=subprocess.PIPE,
        )

    def test_cook_cannot_promote_its_own_outputs(self):
        result = subprocess.run(
            [sys.executable, "-B", SCRIPT, "--candidate", SCRIPT.parent],
            cwd=ROOT, capture_output=True, text=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("--candidate task-runs/", result.stderr)

    def test_webgpu_verify_rejects_modified_wgsl_without_compiling(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory) / "webgpu/shadow.vert.wgsl"
            stage.parent.mkdir()
            stage.write_bytes(b"unreviewed")
            result = subprocess.run(
                [sys.executable, "-B", SCRIPT, "--backend", "webgpu", "--verify",
                 "--output", directory, "--sdk", directory],
                cwd=ROOT, capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("missing or unreviewed watercolor file", result.stderr)
            self.assertIn(stage.name, result.stderr)
            self.assertEqual(stage.read_bytes(), b"unreviewed")
            self.assertFalse((Path(directory) / "vulkan").exists())
