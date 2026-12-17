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
from prepare_contact_reference import prepare as prepare_contact
from prepare_stream import prepare
from partition_shadows import pieces


class ScenePackageTests(unittest.TestCase):
    def test_shadow_mesh_preserves_uv_sets(self):
        for version, width in [(b"RMESH001", 12), (b"RMESH002", 14)]:
            vertices = b"".join(struct.pack(f"<{width}f", *range(i, i + width))
                                for i in (0, 1, 2))
            raw = version + struct.pack("<II", 3, 3) + vertices + struct.pack("<3I", 1, 2, 0)
            self.assertEqual(list(pieces(raw, 2.0)), [raw])

    @patch("prepare_contact_reference.CONTACT_MATERIALS", {1: "rock"})
    def test_contact_uses_original_primitives_in_node_order_after_baking(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "source"
            (source / "objects").mkdir(parents=True)
            (source / "lighting-inputs").mkdir()
            (source / "display.json").write_text('{"curve":"neutral"}')
            raw = struct.pack("<8sII", b"RMESH001", 3, 3)
            rock = {"hash": hashlib.sha256(raw).hexdigest(), "size": len(raw)}
            (source / "objects" / rock["hash"]).write_bytes(raw)
            model = {"scenes": [{"nodes": [1, 0, 2]}], "nodes": [{"mesh": 0}, {"mesh": 1}, {"mesh": 1}],
                     "meshes": [{"primitives": [{}]}, {"primitives": [{"indices": 0, "material": 0}]}],
                     "materials": [{"name": "rock"}], "accessors": [{"count": 3}]}
            gltf = root / "section.gltf"
            gltf.write_text(json.dumps(model))
            original = [{"mesh": rock}, {"mesh": {"hash": "grass"}}]
            drawing = {"mesh": {"hash": "drawing"}}
            scene = {"primitives": original + [drawing], "baked": {"mesh_uvs": {}},
                     "mesh_lods": [{"source": p["mesh"]} for p in original]}
            manifest = json.dumps(scene).encode()
            (source / "scene.json").write_bytes(manifest)
            record = source / "lighting-inputs" / (hashlib.sha256(manifest).hexdigest() + ".json")
            record.write_text(json.dumps({"primitives": original}))
            out = root / "aligned"
            prepare_contact(source, gltf, out)
            aligned = json.loads((out / "scene.json").read_bytes())
            self.assertEqual(aligned["mesh_lods"], [scene["mesh_lods"][1]])
            self.assertEqual(aligned["primitives"], scene["primitives"])
            self.assertTrue((out / "display.json").exists())
            record.write_text(json.dumps({"primitives": original[::-1]}))
            with self.assertRaisesRegex(ValueError, "lighting inputs"):
                prepare_contact(source, gltf, root / "invalid")
            self.assertFalse((root / "invalid").exists())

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
            mesh = blob(b"RMESH002" + struct.pack("<II", 3, 3)
                        + b"".join(struct.pack("<14f", *v, 0.25, 0.75) for v in vertices)
                        + struct.pack("<3I", 0, 1, 2))
            image = blob(b"RIMAG001" + struct.pack("<4I", 8, 8, 4, 0) + bytes(340))
            transform = [[int(i == j) for j in range(4)] for i in range(4)]
            scene = {"attribution": [], "settings": {"views": {}},
                     "primitives": [{"mesh": mesh, "images": [image]}],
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
