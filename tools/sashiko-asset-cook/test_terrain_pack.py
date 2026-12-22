"""Project boundaries, immutable image references and material selection."""

from pathlib import Path
from unittest.mock import patch
import os
import struct
import sys
import tempfile
import unittest

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent / "python"))
import terrain_pack as pack
import vegetation
import catalog


class TerrainLibrary(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.src = Path(tmp.name) / "source"
        self.dst = Path(tmp.name) / "project"
        self.src.mkdir()
        file = self.src / "original"
        file.write_bytes(b"editable material")
        self.digest = pack.put(self.src, file)
        pack.insert(
            self.src,
            dict(id="loam", images={"preview.png": self.digest}, surface=dict(id="loam", name="Loam")),
        )

    def test_mineral_edits_use_verified_scans_but_preview_uses_cooked_color(self):
        self.dst.mkdir()
        origins = {}
        for suffix in ("ao", "disp", "rough", "diff", "nor_gl"):
            path = self.src / f"loam_{suffix}_2k.jpg"
            pixel = (140, 130, 245) if suffix == "nor_gl" else (75, 102, 160)
            Image.new("RGB", (8, 8), pixel).save(path)
            origins[path.name] = ("", pack.sha(path))
        mip_chain = bytes([128, 128, 128, 255]) * (8**2 + 4**2 + 2**2 + 1)
        for name in pack.BASE["soil"]:
            (self.src / name).write_bytes(struct.pack("<III", 8, 8, 4) + mip_chain)

        files = pack.mineral_images(self.src, self.src, origins, "soil", "loam", self.dst)
        for name, suffix in [("soil", "diff"), ("soil_n", "nor_gl")]:
            with Image.open(files[name + ".rgba.png"]) as editable:
                with Image.open(self.src / f"loam_{suffix}_2k.jpg") as scan:
                    self.assertEqual(editable.convert("RGB").tobytes(), scan.convert("RGB").tobytes())
        with Image.open(files["preview.png"]) as preview:
            self.assertEqual(preview.getpixel((0, 0))[:3], (128, 128, 128))

        (self.src / "loam_nor_gl_2k.jpg").write_bytes(b"damaged")
        with self.assertRaisesRegex(ValueError, "ground original mismatch"):
            pack.mineral_images(self.src, self.src, origins, "soil", "loam", self.dst)

    def test_plant_tools_follow_the_project_build_target(self):
        root = self.src.resolve()
        with patch.dict(os.environ):
            os.environ.pop("CARGO_TARGET_DIR", None)
            self.assertEqual(vegetation.release_dir(root), root / "target/release")
            os.environ["CARGO_TARGET_DIR"] = "other"
            self.assertEqual(vegetation.release_dir(root), root / "other/release")
            isolated = self.dst.resolve()
            os.environ["CARGO_TARGET_DIR"] = str(isolated)
            self.assertEqual(vegetation.release_dir(root), isolated / "release")

    def test_import_clone_and_isolation(self):
        pack.import_material(self.src, self.dst, "loam")
        pack.import_material(self.dst, self.dst, "loam", "clay")
        self.assertEqual(len(list((self.dst / "images").iterdir())), 1)
        doc = pack.load(self.dst / "library.json")
        self.assertEqual(doc["materials"]["clay"]["surface"]["id"], "clay")
        doc["materials"]["loam"]["surface"]["name"] = "Custom"
        pack.replace(self.dst / "library.json", doc)
        with self.assertRaises(ValueError):
            pack.import_material(self.src, self.dst, "loam")
        self.assertEqual(pack.load(self.dst / "library.json"), doc)
        self.assertNotIn("Custom", (self.src / "library.json").read_text())

    def test_corrupt_image_and_missing_reference_do_not_commit(self):
        pack.image(self.src, self.digest).write_bytes(b"damaged")
        with self.assertRaises(ValueError):
            pack.import_material(self.src, self.dst, "loam")
        with self.assertRaises(FileNotFoundError):
            pack.image(self.src, "0" * 64)
        with self.assertRaises(ValueError):
            pack.image(self.src, "../original")
        self.assertFalse((self.dst / "library.json").exists())

    def test_plant_and_mineral_selection_omit_unreferenced_source_images(self):
        original = self.src / 'original'
        original.write_bytes(b'normal map')
        normal = pack.put(self.src, original)
        pack.insert(
            self.src,
            dict(id="moss", kind="cover", images={"normal": normal, "preview.png": self.digest}),
        )
        doc = pack.load(self.src / 'library.json')
        view = catalog.project_view(self.src, self.dst, doc, ['moss'], False)
        self.assertEqual(set(view['materials']), {'moss'})
        self.assertEqual(view['materials']['moss']['images'], {'normal': normal})
        self.assertEqual(list((self.dst / 'images').iterdir()), [self.dst / 'images' / normal])
        catalog.project_view(self.src, self.dst, doc, [], False)
        self.assertEqual(list((self.dst / 'images').iterdir()), [])

    def test_stale_tree_update_cannot_replace_other_design(self):
        entry = dict(id='oak', kind='tree', images={'bark': self.digest}, design={'seed': 1})
        pack.insert(self.src, entry)
        modified = dict(entry, design={'seed': 2})
        catalog.commit_record(self.src, modified, entry)
        with self.assertRaises(ValueError):
            catalog.commit_record(self.src, dict(entry, design={'seed': 3}), entry)
        self.assertEqual(pack.load(self.src / 'library.json')['materials']['oak'], modified)

    def test_invalid_selection_keeps_existing_project(self):
        selection = dict(cover=["a", "b", "c", "d", "e"])
        pack.replace(self.src / "selection.json", selection)
        with self.assertRaises(ValueError):
            pack.apply_palette(self.src, self.dst, [dict(id="loam")] * 5)
        with self.assertRaises(KeyError):
            pack.apply_palette(self.src, self.dst, pack.load(pack.PRESET))
        self.assertEqual(pack.load(self.src / "selection.json"), selection)
        self.assertFalse(self.dst.exists())


if __name__ == "__main__":
    unittest.main()
