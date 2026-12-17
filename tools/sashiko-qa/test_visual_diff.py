import json
from pathlib import Path
import tempfile
import unittest
from PIL import Image
from visual_diff import compare


class VisualDiffTest(unittest.TestCase):
    def test_tolerance_and_failure_images(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            before, after = root / "before.png", root / "after.png"
            image = Image.new("RGBA", (4, 4), "black")
            image.save(before)
            image.putpixel((2, 1), (0, 0, 0, 252))
            image.save(after)
            self.assertTrue(compare(before, after, root / "allowed", channel=3))
            self.assertTrue(compare(before, after, root / "fraction", fraction=1 / 16))
            self.assertFalse(compare(before, after, root / "failed", channel=2))
            row = json.loads((root / "failed/comparison.json").read_bytes())["frames"][0]
            self.assertEqual(row["changed"], 1)
            with Image.open(root / "failed" / row["diff"]) as diff:
                self.assertEqual(diff.getpixel((2, 1)), 24)
            self.assertEqual((root / "failed" / row["candidate"]).read_bytes(), after.read_bytes())
            image.crop((0, 0, 1, 1)).save(after)
            self.assertFalse(compare(before, after, root / "size"))
            with self.assertRaises(FileExistsError):
                compare(before, after, root / "size")
