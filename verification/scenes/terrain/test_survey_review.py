import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest

from survey_review import FRAME, PARAMS, collect, groups, require_ravine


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

    def test_map_resolves_distinct_64_bit_parents(self):
        grid = dict(tiles=[4, 4], origin=[-256, -256], tile_cells=128, spacing_mm=500)
        first = 11481054978660630952
        source = dict(recipe=dict(grid=grid), layers=[],
                      bedrock=dict(rocks=dict(pins=[dict(id=first)])))
        (self.root / "groups.json").write_text(json.dumps(source))
        path = self.root / "groups.csv"
        header = f"id,parent,kind\n{first},0,Wall\n"
        path.write_text(header + f"{first+1},{first},Block\n")
        page = groups(self.root)
        self.assertIn(f'"id": "{first+1}", "parent": "{first}"', page)
        self.assertIn(f'"pins": ["{first}"]', page)
        for bad_row in (f"{first},0,Wall", f"{first+1},{first+2},Block"):
            path.write_text(header + bad_row)
            with self.assertRaisesRegex(ValueError, "unresolved rock group"):
                groups(self.root)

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
