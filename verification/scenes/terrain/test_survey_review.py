import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest

from survey_review import FRAME, PARAMS, collect, require_ravine


class Review(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.keys = ["old=Old", "new=New"]
        self.write_case("old")
        self.write_case("new")

    def write_case(self, key, extent=(32, 18), **pose):
        path = self.root / f"{key}-east-wall-noon"
        path.mkdir(exist_ok=True)
        header = dict.fromkeys(PARAMS, 1) | dict(extent=[32, 18], objects=[key])
        frame = dict.fromkeys(FRAME, 1) | pose
        (path / "survey.ndjson").write_text(json.dumps(header) + "\n" + json.dumps(frame))
        (path / "001.png").write_bytes(struct.pack(">8sI4sII", b"\x89PNG\r\n\x1a\n", 13, b"IHDR", *extent))

    def test_same_pose_allows_geometry_change(self):
        rows, copies = collect(self.root, self.keys)
        self.assertEqual(len(copies), 2)
        self.assertEqual(rows[0]["view"], "east-wall")
        self.assertEqual(rows[0]["images"][1]["label"], "New")

    def test_all_conditions_need_each_group_once(self):
        with self.assertRaises(ValueError):
            collect(self.root, self.keys * 2)
        rows = [dict(view=v, weather=w, images=[1, 2])
                for v in ("valley", "east-wall", "west-spur", "road-cut")
                for w in ("noon", "dusk", "cloud", "rain")]
        require_ravine(rows, 2)
        with self.assertRaises(ValueError):
            require_ravine(rows[:-1], 2)
        rows[0]["images"].pop()
        with self.assertRaises(ValueError):
            require_ravine(rows, 2)

    def test_mismatched_view_or_exposure_is_not_a_comparison(self):
        for test in [{"extent": (30, 18)}, {"n": 2}, {"ev": 3}, {"eye": [2, 1, 4]}, {"sun": 0}, {"rain": 24}]:
            self.write_case("new", **test)
            with self.assertRaises(ValueError):
                collect(self.root, self.keys)
