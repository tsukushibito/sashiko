"""Extract the individual game leaves from a Studio batch, before measurement."""
import argparse
import json
import struct
from pathlib import Path

import numpy as np

import tip


class Stream:
    def __init__(self, path, magic):
        self.file = path.open("rb")
        assert self.file.read(4) == magic

    def read(self, n=1, kind="I"):
        return struct.unpack(f"<{n}{kind}", self.file.read(4 * n))

    def mesh(self):
        n, indices = self.read(2)
        data = np.fromfile(self.file, "<f4", n * 14).reshape(n, 14)
        triangles = np.fromfile(self.file, "<u4", indices)
        return data, triangles

    def surface(self):
        x, y = self.read(2)
        self.file.seek(20 + 4 * x * y, 1)


def leaves(vertices, cedar):
    # In a cedar only the outside of the needle spiral is still individual.
    # Omit folded, textured cores for all variants. Include every oak leaf.
    if cedar:
        vertices = vertices[(vertices[:, 6] * 4).astype(int) % 4 < 2]
    return vertices[:, :12].copy()


def prepare(src, dest, patch=False):
    model = json.loads((src / "tree.json").read_bytes())
    cedar = json.loads((src / "preset.json").read_bytes())["species"] == "sugi"
    if patch and not cedar:
        raise ValueError("--needle-patch requires a cedar specimen")
    if patch:
        master = json.loads((src / model["woodland"]["original"]).read_bytes())
    tree = Stream(src / "model.tree", b"STW2")
    keys = Stream(src / model["woodland"]["leaf_controls"], b"SBL1")
    assert tree.read() == (2,)
    tree.surface()
    for _ in range(3):
        tree.mesh()
    tree.surface()
    height, scale = tree.read(2, "f")
    forms, = tree.read()
    assert keys.read() == (forms,)
    groups = []
    for form in range(forms):
        v, _ = tree.mesh()
        tree.mesh()
        spurs, = tree.read()
        assert (spurs > 0) == cedar
        if patch:
            axes = tip.needles(tree, spurs)
        else:
            for _ in range(spurs):
                tree.read(6, "f")
                blades, = tree.read()
                tree.file.seek(48 * blades, 1)
        count, = tree.read()
        trs = np.fromfile(tree.file, "<f4", count * 12).reshape(count, 4, 3)
        trs[:, :, 1] *= scale
        frames = trs.transpose(0, 2, 1).copy()
        nc, = keys.read()
        params = np.fromfile(keys.file, "<f4", nc * 12).reshape(nc, 12)
        if patch:
            params = np.vstack(axes)
            shape = tip.specimen(src, master, form, axes)
        else:
            shape = leaves(v, cedar)
        groups.append((frames, params, shape))
    tree.file.close()
    keys.file.close()

    if patch:
        triangle = tip.INDICES
        groups, reference, height = tip.cluster(groups, height)
    else:
        triangle = [0, 1, 2] if cedar else [
            j for i in range(6) for j in (i, (i + 1) % 6, 6)
        ]
        # The Studio export has already applied the inverse-transpose,
        # tangent orthogonalisation and primitive ordering.
        doc = json.loads((src / "tree-0.gltf").read_bytes())
        prim = doc["meshes"][0]["primitives"][1]
        accessor = doc["accessors"][prim["attributes"]["POSITION"]]
        v = doc["bufferViews"][accessor["bufferView"]]
        assert v["byteStride"] == 48
        reference = np.fromfile(src / "tree-0.bin", "<f4", accessor["count"] * 12,
                                offset=v["byteOffset"]).reshape(-1, 12)
        reference = leaves(reference, cedar)

    header = []
    frames = []
    controls = []
    local = []
    table = []
    pose = 0
    leaf = 0
    n = max(triangle) + 1
    forms = len(groups)
    for trs, params, shape in groups:
        count = len(trs)
        nc = len(params)
        assert len(shape) == n * nc
        frames.append(trs)
        controls.append(params)
        local.append(shape)
        header.append([pose, count, leaf, nc])
        table.append(np.repeat(np.arange(pose, pose + count, dtype=np.uint32), nc))
        pose += count
        leaf += nc
    tags = np.concatenate(table)
    size = len(tags)
    assert len(reference) == n * size
    repeated = np.vstack([np.tile(x, (h[1], 1)) for x, h in zip(controls, header)])
    repeated[:, 11] += tags * 16
    indices = np.arange(size, dtype=np.uint32)[:, None] * n + np.array(triangle, np.uint32)
    with dest.open("wb") as out:
        out.write(struct.pack("<6If", 2 if patch else int(cedar), forms, pose, leaf, size, len(triangle), height))
        np.array(header, "<u4").tofile(out)
        np.vstack(frames).tofile(out)
        np.vstack(controls).tofile(out)
        np.vstack(local).tofile(out)
        repeated.tofile(out)
        indices.tofile(out)
        reference.tofile(out)
        # Mip chain shared with the scene. TreeMap::Twigs follows three
        # 512-square RGBA8 bark maps. Keep the original alpha coverage.
        with (src / "model.foliage").open("rb") as f:
            f.seek(3 * 1398100)
            out.write(f.read(5592404))
    # Shader controls are read through one index grid per branch size.
    frame = 48 * pose
    grid = 4 * len(triangle)
    single = n * 48 + grid
    largest = max(row[-1] for row in header)
    print("geometry bytes", single * size, frame + single * leaf,
          frame + 48 * leaf + grid * largest, frame + (48 + grid) * size)
    print(src.name, size, "leaves,", size * len(triangle) // 3, "triangles,",
          forms, "templates,", pose, "shoots")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("src", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--needle-patch", action="store_true",
                        help="compare the original needles on up to 96 adjacent cedar shoots")
    args = parser.parse_args()
    prepare(args.src, args.dest, args.needle_patch)
