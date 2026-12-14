"""CPU contracts using the real project adapter. No window, GPU, art cache or save slot."""
from dataclasses import replace
from pathlib import Path
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "tools/inspect"))
from valley import Valley
from echoes.review import PROJECT
from world_review.annotations import Frame
from world_review.cook import atomic_write, compile_world, exclusive, publish, verify
from world_review.publication import finalize, prepare
from world_review.review import Review, encode, sources


HILL = {"op": "sculpt", "stroke": {"center": [50, 190], "radius": 6, "strength": 2, "brush": "lower"}}
ROCK = {"op": "add", "item": {"kind": "boulder", "id": "marker", "x": 46, "z": 190, "turn": 0, "scale": 2}}
MOVE = {"op": "move", "id": "marker", "x": 56, "z": 190}
TREE = {"op": "add", "item": {"kind": "tree", "id": "tree", "x": 68, "z": 190, "turn": 2, "scale": 2}}
PIN = [{"type": "pin", "points": [[10, 9]]}]


def frame(folder, revision):
    # Only the capture boundary is a fixture. 0 sky, 1 ground, 2 scenery,
    # 3 the first manually placed item, with selectable terrain behind it.
    folder.mkdir()
    Image.new("RGB", (96, 64)).save(folder / "color.png")
    info = {"format": 1, "revision": revision, "viewport": [0, 0, 96, 64], "after": False,
            "viewpoint": {**PROJECT.viewpoint, "extent": [96, 64]}, "backend": "vulkan",
            "grid": {"world": PROJECT.game.name, "step_m": 2},
            "clip_from_world": np.eye(4).tolist(), "placements": [ROCK["item"]]}
    (folder / "frame.json").write_bytes(encode(info))
    hits = np.empty((64, 96), dtype=[("id", "<u2"), ("z", "<f4")])
    hits["id"], hits["z"] = 1, 0.5
    hits["id"][:4], hits["z"][:4] = 0, 1
    hits["id"][8:20, 8:20] = 3
    hits["id"][22:40, 22:40] = 2
    hits.tofile(folder / "selection.bin")


def accepted(*keys):
    return {k: {"decision": "accepted"} for k in keys}


class Workflow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tool = PROJECT.adapter

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.game = self.root / PROJECT.game.name
        self.game.mkdir()
        self.project = replace(PROJECT, game=self.game)
        self.assets = self.root / "game"
        self.active = self.assets / "world"
        original = self.root / "empty"
        original.mkdir()
        shutil.copyfile(PROJECT.source / "world.json", original / "world.json")
        data = self.root / "prepared"
        compile_world(self.tool, original, data, [ROCK])
        (data / "source").rename(self.project.source)
        self.version = publish(data / "world", self.active)
        self.original = sources(self.project.source)
        self.r = Review.create(self.project, self.root / "inbox", self.assets, "木の奥の丘")
        frame(self.root / "shot", self.version)
        self.r.capture(1, [self.root / "shot"])

    def note(self, message="斜面を低く", mode="terrain"):
        return self.r.annotate(self.r.data["revision"], "F001", message, PIN, mode)

    def propose(self, key, op):
        self.r.propose(self.r.data["revision"], key, [op], "検証案")

    def preview(self):
        key = self.note()
        self.propose(key, HILL)
        self.r.decide(self.r.data["revision"], accepted(key))
        self.r.preview(self.r.data["revision"])
        return self.r.data["revision"], self.r.data["preview"]["token"]

    def test_marks_and_correction_are_persistent_and_versioned(self):
        shot = self.r.frame("F001")
        self.assertEqual(shot.select(PIN)[0]["placement"]["id"], "marker")
        self.assertEqual(shot.select(PIN, "terrain")[0]["kind"], "terrain")
        self.assertEqual(shot.select(PIN, "image")[0]["kind"], "image")
        other = [{"type": "pin", "points": [[25, 25]]}]
        self.assertEqual(shot.select(other)[0]["kind"], "image")
        self.assertRaises(ValueError, shot.select, other, "manual", "generated")
        self.assertRaises(ValueError, shot.select, [{"type": "pin", "points": [[1, 1]]}], "terrain")
        marks = [{"type": "path", "points": [[41, 41], [77, 52]]},
                 {"type": "brush", "points": [[66, 40]], "radius": 5},
                 {"type": "erase", "points": [[65, 39]], "radius": 2}]
        key = self.r.annotate(2, "F001", "この尾根を低く", marks)
        handoff = Review(self.project, self.r.path)
        item = handoff.show()["instructions"][key]
        self.assertEqual(item["text"], "この尾根を低く")
        self.assertEqual(item["target"]["kind"], "terrain")
        self.assertTrue((self.r.folder / item["image"]).is_file())
        self.assertIn(str(self.r.path), handoff.prompt())
        self.r.annotate(3, "F001", "岩を移す", PIN, replace=key)
        with self.assertRaisesRegex(ValueError, "stale"):
            handoff.propose(3, key, [HILL], "遅れた提案")
        (shot.folder / "selection.bin").write_bytes(b"")
        self.assertRaises(ValueError, self.r.frame, "F001")
        self.assertRaises(ValueError, Frame, shot.folder, "another")

    def test_independent_judgments_recompose_from_the_base(self):
        hill, rock, tree = self.note(), self.note("岩を移す", "auto"), self.note("木を置く")
        for key, op in zip((hill, rock, tree), (HILL, MOVE, TREE)):
            self.propose(key, op)
        published = self.r.data["revision"]
        self.r.decide(published, accepted(hill))
        other = Review(self.project, self.r.path)
        other.decide(published+1, {rock: {"decision": "rejected"},
                                   tree: {"decision": "rework", "feedback": "木の間隔を広げたい"}})
        self.assertRaises(ValueError, self.r.decide, published+1, accepted(rock))
        self.assertRaises(ValueError, other.decide, published+2, accepted(tree))
        other.preview(published+2)
        approved = other.data["preview"]
        self.assertEqual(approved["instructions"], [hill])
        self.assertEqual(approved["placements"], [ROCK["item"]])
        self.assertEqual(verify(self.active), self.version)
        self.assertEqual(sources(self.project.source), self.original)
        other.decide(published+3, accepted(rock))
        self.assertRaises(ValueError, finalize, other, published+3, approved["token"])
        other.preview(published+4)
        preview = other.data["preview"]
        self.assertEqual(preview["placements"][0]["x"], 56)
        finalize(other, published+5, preview["token"])
        self.assertEqual(verify(self.active), preview["revision"])
        self.assertFalse((self.project.source / "2-4/placements.json").exists())
        self.assertTrue((self.project.source / "3-4/placements.json").exists())
        self.assertEqual(verify(self.r.folder / "base/world"), self.version)

    def test_dependencies_conflicts_and_worktree_checks(self):
        a, b = self.note(), self.note("岩も動かす")
        self.propose(a, HILL)
        self.r.propose(5, b, [MOVE], "丘の上に岩", [a], "丘が必要")
        self.assertRaisesRegex(ValueError, "requires", self.r.decide, 6, accepted(b))
        self.r.decide(6, accepted(a, b))
        key = self.note()
        self.assertRaisesRegex(ValueError, "both edit", self.propose, key, MOVE)
        self.assertRaisesRegex(ValueError, "unknown manual", self.propose, key,
                               {"op": "remove", "id": "generated"})
        self.assertRaisesRegex(ValueError, "conflict", self.propose, key,
                               {"op": "move", "id": "marker2", "x": 2, "z": 4})
        other = Review(replace(self.project, root=self.root), self.r.path)
        self.assertRaisesRegex(ValueError, "worktree", other.preview, 8)
        self.assertEqual(self.r.load()["revision"], 8)

    def test_source_and_token_are_checked_before_exchange(self):
        version, token = self.preview()
        self.assertRaises(ValueError, finalize, self.r, version, "wrong")
        path = self.project.source / "world.json"
        path.write_bytes(path.read_bytes()+b" ")
        self.assertRaisesRegex(ValueError, "world.json", finalize, self.r, version, token)
        self.assertFalse(self.project.transaction.exists())
        self.assertEqual(verify(self.active), self.version)

    def test_interrupted_exchange_and_failed_cook_are_recoverable(self):
        version, confirmed = self.preview()
        preview = self.r.data["preview"]
        owner = {"review": str(self.r.path), "token": confirmed, "revision": version}
        prepare(self.r, self.r.data, owner)
        self.project.source.rename(self.project.transaction / "original")
        # Simulate process loss between renames, then loss of the preview
        # binary. A failed recook must not change the game's active pointer.
        (self.r.version(preview["revision"]) / "world/current").unlink()
        with patch("world_review.publication.compile_world", side_effect=OSError("disk full")):
            self.assertRaisesRegex(ValueError, "activation pending", finalize, self.r, version, confirmed)
        self.assertEqual(verify(self.active), self.version)
        self.assertEqual(sources(self.project.source), owner["new"])
        self.assertRaisesRegex(ValueError, "interrupted", self.r.preview, version)
        fresh = Review(self.project, self.r.path)
        finalize(fresh, version, confirmed)
        finalize(fresh, version, confirmed)
        self.assertEqual(verify(self.active), preview["revision"])
        self.assertEqual(sources(self.r.folder / "publication/original"), self.original)
        self.assertFalse(self.project.transaction.exists())

    def test_damaged_active_chunk_is_not_ignored(self):
        file = next((self.active / self.version).glob("*.bin"))
        file.write_bytes(file.read_bytes()[:-1])
        self.assertRaisesRegex(ValueError, "chunk", self.r.preview, 2)

    def test_shared_asset_destination_is_locked_before_exchanging_source(self):
        version, confirmed = self.preview()
        with exclusive(self.active / ".publish.lock"):
            self.assertRaises(OSError, finalize, self.r, version, confirmed)
        self.assertEqual(sources(self.project.source), self.original)
        self.assertEqual(verify(self.active), self.version)
        self.assertFalse(self.project.transaction.exists())
        finalize(self.r, version, confirmed)

    def test_interrupt_after_activation_records_success_on_retry(self):
        version, confirmed = self.preview()
        preview = self.r.data["preview"]

        def fail_report(path, contents):
            if path == self.r.path:
                raise OSError("disk full")
            atomic_write(path, contents)

        with patch("world_review.publication.atomic_write", side_effect=fail_report):
            self.assertRaisesRegex(ValueError, "source and game updated",
                                   finalize, self.r, version, confirmed)
        self.assertEqual(verify(self.active), preview["revision"])
        self.assertTrue(self.project.transaction.exists())
        fresh = Review(self.project, self.r.path)
        finalize(fresh, version, confirmed)
        self.assertEqual(fresh.data["published"]["revision"], preview["revision"])
        self.assertFalse(self.project.transaction.exists())

    def test_an_open_session_keeps_its_layout_until_the_next_process(self):
        version, confirmed = self.preview()
        preview = self.r.data["preview"]
        game = self.project.game.name
        subprocess.run(["cargo", "build", "--locked", "-p", game, "--bin", game,
                        "--features", "qa", "--target-dir", ROOT / "target"], cwd=ROOT, check=True)
        binary = self.tool.with_name(game + self.tool.suffix)

        def probe():
            data = subprocess.check_output([binary, "--headless", "--assets", self.assets,
                                            "--probe-world", "50", "190"])
            return json.loads(data)

        before = probe()
        self.assertEqual(before["revision"], self.version)
        with Valley(binary, assets=self.assets) as running:
            running.connect()
            self.assertEqual(running.read()["terrain_samples"], 0)
            finalize(self.r, version, confirmed)
            # Starting play from the title recreates the game inside this process.
            running.tap("confirm")
            self.assertEqual(running.read()["page"], "play")
            self.assertEqual(running.read()["terrain_samples"], 0)
            with Valley(binary, assets=self.assets) as fresh:
                fresh.connect()
                fresh.tap("confirm")
                self.assertGreater(preview["samples"], 0)
                self.assertEqual(fresh.read()["terrain_samples"], preview["samples"])
                self.assertEqual(fresh.read()["placements"], 1)
        after = probe()
        self.assertEqual(after["revision"], preview["revision"])
        self.assertEqual(after["placements"], before["placements"])
        self.assertAlmostEqual(after["height"], before["height"] - 2, places=5)
        (self.active / preview["revision"] / "index.json").unlink()
        with self.assertRaises(subprocess.CalledProcessError):
            probe()
