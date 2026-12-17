"""Check the Blender writer's output against the Rust reader's shared fixtures."""
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook/python"))
import sashiko_skin


def fixture():
    vertices = [
        sashiko_skin.pack_vertex(p, (0, 0, 1), (1, 0, 0, -1), uv, (1, 0, 0, 0), (.75, .25, 0, 0))
        for p, uv in [((0, 0, 0), (0, 0)), ((1, 0, 0), (1, 0)), ((0, 1, 0), (0, 1))]
    ]

    def translated(x):
        return [(1, 0, 0, x), (0, 1, 0, 0), (0, 0, 1, 0)]

    poses = b"".join(sashiko_skin.pack_transform(translated(x)) for x in range(6))
    bind = [(None, translated(0)), (0, translated(1))]
    return sashiko_skin.encode_skin(vertices, [2, 0, 1], 2, poses, bind_joints=bind)


class TestSkinWriter(unittest.TestCase):
    def test_cooked_fixtures(self):
        path = ROOT / "crates/sashiko-asset/tests/fixtures/skin/v2.skin"
        self.assertEqual(fixture(), path.read_bytes())

    def test_incomplete_bind_hierarchy(self):
        with self.assertRaises(ValueError):
            sashiko_skin.encode_skin([bytes(72)], [0, 0, 0], 1, bytes(48), bind_joints=[])
