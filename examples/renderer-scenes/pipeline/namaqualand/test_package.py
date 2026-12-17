import hashlib
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from package_files import display_files
from package_windows import build
from prepare_stream import prepare


class ScenePackageTests(unittest.TestCase):
    def test_stream_and_zip_preserve_display_and_full_texture_class(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "source"
            store = source / "objects"
            store.mkdir(parents=True)

            def blob(data):
                key = hashlib.sha256(data).hexdigest()
                (store / key).write_bytes(data)
                return {"hash": key, "size": len(data)}

            vertices = [(x, y, 0.) + (0.,) * 9 for x, y in [(0., 0.), (1., 0.), (0., 1.)]]
            mesh = blob(b"RMESH001" + struct.pack("<II", 3, 3)
                        + b"".join(struct.pack("<12f", *v) for v in vertices)
                        + struct.pack("<3I", 0, 1, 2))
            image = blob(b"RIMAG001" + struct.pack("<4I", 8, 8, 4, 0) + bytes(340))
            transform = [[int(i == j) for j in range(4)] for i in range(4)]
            scene = {"attribution": [], "settings": {"views": {}},
                     "primitives": [{"mesh": mesh, "images": [image, None, None, None]}],
                     "placements": [{"primitive": 0, "transform": transform}]}
            (source / "scene.json").write_text(json.dumps(scene))
            recipe = b'{"curve":"agx","fixed_ev":2}'
            (source / "display.json").write_bytes(recipe)
            with self.assertRaises(FileNotFoundError):
                list(display_files(source))
            lut = b"test LUT bytes"
            (source / "agx-base.rgba16f").write_bytes(lut)
            streamed = root / "streamed"
            prepare(source, streamed, 1024, 64, 1, 2)
            plan = json.loads((streamed / "scene.json").read_bytes())["streaming"]
            self.assertEqual(plan["reservation"]["images"],
                             [{"width": 8, "height": 8, "levels": 4, "format": "rgba8"}])
            viewer = root / "viewer"
            viewer.write_bytes(b"test fixture")
            args = SimpleNamespace(scene=streamed, viewer=viewer, version="test", output=root / "out")
            with patch("package_windows.add_shaders"), patch("package_windows.notices"), patch("package_windows.subprocess.run"), \
                    patch.dict("os.environ", WINDIR=str(root)):
                build(args)
            with ZipFile(args.output / "test-win64.zip") as archive:
                self.assertEqual(archive.read("scene/display.json"), recipe)
                self.assertEqual(archive.read("scene/agx-base.rgba16f"), lut)
            (source / "display.json").write_text('{"curve":"neutral"}')
            self.assertEqual(list(display_files(source)), [source / "display.json"])
