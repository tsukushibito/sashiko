"""Asset-free regression tests for the valley tree cooker and package reader."""
from io import BytesIO
import struct
import unittest
from zipfile import ZipFile

import numpy as np

import package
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
            elif name.endswith(("-wood", "-leaves")):
                stride = 28
            else:
                continue
            count = changes.get(name, 1)
            mesh = struct.pack("<II", 3, 3 * count) + bytes(3 * stride)
            mesh += struct.pack("<III", 0, 1, 2) * count
            writer.writestr("valley/" + name + ".mesh", mesh)
    return ZipFile(data)


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.catalog = [{"key": key, "triangles": [2, 2, 2]} for key in package.TREE_KEYS]

    def test_combined_budget_applies_to_both_tree_formats(self):
        key = package.TREE_KEYS[0]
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
