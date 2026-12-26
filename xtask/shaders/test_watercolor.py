"""SDK-free coverage for the standalone native watercolor cook."""

from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/sashiko-asset-cook/shaders/watercolor.py"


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
