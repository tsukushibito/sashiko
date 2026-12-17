"""Asset-free regression tests for the valley tree cooker and package reader."""
from io import BytesIO
from hashlib import sha256
import json
import struct
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import numpy as np

import package
import prepare
import quiver


def split_trunk():
    """A tapered trunk with two UV charts meeting at the same 3D positions."""
    points, faces = [], []
    for side in (0, 1):
        first = len(points)
        for row in range(41):
            height = row / 40
            radius = 1.0 - .3 * height + .03 * np.cos(row)
            for col in range(33):
                angle = ((side * 32 + col) % 64) * np.pi / 32
                x, z = np.cos(angle), np.sin(angle)
                u = side * .6 + col / 80
                points.append((radius*x, height*5, radius*z, x, 0., z, u, height))
                if row and col:
                    i = first + row * 33 + col
                    faces.extend(((i-34, i, i-33), (i-34, i-1, i)))
    return np.array(points, dtype='<f4'), np.array(faces, dtype='<u4')


class ScanTests(unittest.TestCase):
    def test_trunk_reuses_endpoints_and_keeps_near_and_middle_uv_seams(self):
        source, faces = split_trunk()
        corners = {tuple(row) for row in source}
        levels = list(quiver.levels(source, faces, "trunk"))
        self.assertEqual(len(levels), 3)
        for level, (_, vertices, indices) in enumerate(levels):
            with self.subTest(level=level):
                self.assertTrue(all(tuple(row) in corners for row in vertices))
                triangles = vertices[indices.reshape(-1, 3)]
                self.assertGreater(len(triangles), 0)
                self.assertLessEqual(len(triangles), quiver.TARGETS["trunk"][level])
                a, b, c = triangles[:, 0, :3], triangles[:, 1, :3], triangles[:, 2, :3]
                normals = np.cross(b - a, c - a)
                self.assertTrue(np.all(np.linalg.norm(normals, axis=1) > 0))
                if level < 2:
                    # Both charts must survive. No face may sample across the gap.
                    right = triangles[:, :, 6] > .5
                    self.assertTrue(right.any() and not right.all())
                    self.assertTrue(np.all(right == right[:, :1]))
                    self.assertTrue(np.all(np.sum(normals * triangles[:, 0, 3:6], axis=1) > 0))


def tree_archive(changes):
    data = BytesIO()
    with ZipFile(data, "w") as writer:
        for name in package.WORLD_MESHES:
            if name.startswith("quiver-"):
                stride = 32
            elif name.endswith(("-wood", "-leaves", "-shadow")):
                stride = 28
            else:
                continue
            count = changes.get(name, 1)
            mesh = struct.pack("<II", 3, 3 * count) + bytes(3 * stride)
            mesh += struct.pack("<III", 0, 1, 2) * count
            writer.writestr("valley/" + name + ".mesh", mesh)
    return ZipFile(data)


class GroundCoverTests(unittest.TestCase):
    def setUp(self):
        self.doc = {"version": prepare.HERBS["version"], "prototypes": [
            {"key": key, "seed": seed, "radius": 1.,
             "sizes": [[3, 3] if limit else [0, 0] for limit in limits]}
            for key, seed, limits in prepare.HERB_KEYS
        ]}

    def test_cache_needs_the_complete_ground_cover_and_matched_limits(self):
        with TemporaryDirectory() as temp:
            out = Path(temp)
            for name in prepare.HERB_MESHES:
                (out / f"{name}.mesh").touch()
            for name in prepare.HERBS["maps"]:
                (out / f"{name}.rgba").touch()
            catalog = out / "herbs.json"
            catalog.write_text(json.dumps(self.doc))
            self.assertTrue(prepare.herbs_ready(out))
            for size in ([0, 0], [3, 5], [3, 3361 * 3], [3, True]):
                self.doc["prototypes"][0]["sizes"][0] = size
                catalog.write_text(json.dumps(self.doc))
                self.assertFalse(prepare.herbs_ready(out))
            self.doc["prototypes"][0]["sizes"][0] = [3, 3]
            self.doc["prototypes"][0]["key"] = "../unexpected"
            self.assertFalse(prepare.valid_herbs(self.doc))

    def test_packaged_mesh_header_must_match_its_catalog(self):
        data = BytesIO()
        with ZipFile(data, "w") as writer:
            writer.writestr("valley/herbs.json", json.dumps(self.doc))
            writer.writestr("valley/herb-grass-0-0.mesh", struct.pack("<II", 3, 6)
                            + bytes(3 * prepare.HERBS["stride"] + 24))
        with ZipFile(data) as archive:
            with self.assertRaisesRegex(ValueError, "ground cover mesh"):
                package.check_herbs(archive)


class RecipeTests(unittest.TestCase):
    def test_profiling_and_packaging_only_use_the_current_generation(self):
        with TemporaryDirectory() as folder, patch.object(prepare.sound, "files", return_value=[]):
            assets = Path(folder)
            world = assets / "world"
            for sequence in range(2):
                raw = json.dumps({"version": 2, "chunks": [], "sequence": sequence}).encode()
                revision = sha256(raw).hexdigest()
                (world / revision).mkdir(parents=True)
                index = world / revision / "index.json"
                index.write_bytes(raw)
                (world / "current").write_text(revision, encoding="ascii")
                prepare.write_recipe(assets)
                files = json.loads((assets / "package.json").read_text(encoding="utf-8"))["files"]
                self.assertEqual([path for path in files if path.startswith("world/")],
                                 ["world/current", f"world/{revision}/index.json"])
                self.assertEqual([path for path in files if path.endswith(".forest")],
                                 [f"{revision}.forest"])
            index.write_bytes(b"corrupt")
            with self.assertRaisesRegex(ValueError, "damaged world index"):
                prepare.write_recipe(assets)


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.catalog = [{"key": key, "triangles": [2, 2, 2], "shadow_triangles": 1}
                        for key in package.TREE_KEYS]

    def test_reuse_needs_the_trusted_order_seeds_and_all_files(self):
        seeds = prepare.TREES["seeds"]
        for i, p in enumerate(self.catalog):
            p.update(radius=0.04, seed=seeds[i % len(seeds)])
        doc = {"version": prepare.TREES["version"], "prototypes": self.catalog}
        with TemporaryDirectory() as root:
            out = Path(root)
            path = out / "trees.json"
            self.assertFalse(prepare.trees_ready(out))
            path.write_text(json.dumps(doc))
            for key in prepare.TREE_MESHES:
                (out / f"{key}.mesh").touch()
            self.assertFalse(prepare.trees_ready(out))
            for name in prepare.TREE_TEXTURES:
                (out / f"{name}.rgba").touch()
            self.assertFalse(prepare.trees_ready(out))
            for name in prepare.CANOPIES:
                with (out / name).open("wb") as file:
                    file.write(b"SCN2")
                    file.truncate(prepare.CANOPY_BYTES)
            self.assertTrue(prepare.trees_ready(out))
            (out / name).write_bytes(b"SCN0")
            self.assertFalse(prepare.trees_ready(out))
            for field, value in (
                ("seed", seeds[0] + 1), ("seed", float(seeds[0])), ("radius", 0),
                ("triangles", None), ("triangles", [2, 2]), ("triangles", [1, 2, 2]),
                ("triangles", [2, 2, 2.0]), ("triangles", [2, 2, 1601]),
                ("shadow_triangles", None), ("shadow_triangles", 513), ("shadow_triangles", 0),
            ):
                with self.subTest(field=field, value=value):
                    original = self.catalog[0][field]
                    self.catalog[0][field] = value
                    self.assertFalse(prepare.valid_catalog(doc))
                    self.catalog[0][field] = original
            self.catalog[0]["key"] = "traveller/unlisted"
            path.write_text(json.dumps(doc))
            self.assertFalse(prepare.trees_ready(out))

    def test_combined_budget_applies_to_both_tree_formats(self):
        key = package.TREE_KEYS[0]
        with tree_archive({f"{key}-shadow": 2}) as archive:
            with self.assertRaisesRegex(ValueError, "triangle counts"):
                package.check_tree_meshes(archive, self.catalog)
        for level, limit in enumerate((10000, 4800, 1600)):
            for name in (f"{key}-{level}-wood", f"quiver-{level}-crown"):
                # One triangle in the other part puts the tree over budget.
                with self.subTest(name=name), tree_archive({name: limit}) as archive:
                    with self.assertRaisesRegex(ValueError, f"exceeds {limit}"):
                        package.check_tree_meshes(archive, self.catalog)

    def test_catalog_must_match_even_below_budget(self):
        with tree_archive({}) as archive:
            package.check_tree_meshes(archive, self.catalog)
            self.catalog[-1]["triangles"][1] = 3
            with self.assertRaisesRegex(ValueError, "catalog"):
                package.check_tree_meshes(archive, self.catalog)

    def test_empty_scan_crown_is_rejected(self):
        with tree_archive({"quiver-2-crown": 0}) as archive:
            with self.assertRaisesRegex(ValueError, "invalid tree mesh"):
                package.check_tree_meshes(archive, self.catalog)

    def test_package_checks_lazy_pages_and_their_required_models(self):
        item = struct.pack("<QII7fI", 1, 0, 0, 0, 0, 0, 1, 1, 1, 0, 1)
        tiles = package.CANOPIES
        tile_digest = sha256(b"tile").hexdigest()
        directory = {
            "revision": "world",
            "required": [True] + [False] * (len(tiles) - 1),
            "prototypes": [{"digest": tile_digest}] * len(tiles),
            "nodes": [{"population": 1, "page": {"size": 48, "hash": sha256(item).hexdigest()}}],
        }

        def check(payload=item, image=b"tile"):
            index = json.dumps(directory).encode()
            data = b"SFR1" + struct.pack("<I", len(index)) + sha256(index).digest() + index
            with ZipFile(BytesIO(), "w") as archive:
                for key in tiles:
                    archive.writestr("valley/" + key, image)
                archive.writestr("valley/world.forest", data + payload)
                package.check_forest(archive, "world")

        check()
        with self.assertRaisesRegex(ValueError, "corrupt forest page"):
            check(item[:-1])
        with self.assertRaisesRegex(ValueError, "prototype changed"):
            check(image=b"changed")
        directory["required"][0] = False
        with self.assertRaisesRegex(ValueError, "invalid forest placement"):
            check()
