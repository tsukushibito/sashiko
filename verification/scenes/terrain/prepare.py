"""Build only the pinned CC0 ravine inputs and reviewed native shaders."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
from urllib.request import Request, urlopen

import cv2
import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook/python"))
from desktop_package import shaders
import ibl_filter
from ground_cover import atlases
from terrain_material import Scan, ground_pair


def sources(folder, offline):
    folder.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in json.loads((HERE / "sources.json").read_bytes()).items():
        file = folder / name
        if file.is_file() and hashlib.sha256(file.read_bytes()).hexdigest() == digest:
            continue
        if offline:
            raise ValueError(f"Missing or corrupt cached input {name}")
        request = Request(url, headers={"User-Agent": "Sashiko terrain-lab/1.0"})
        print("Fetching", name, flush=True)
        with urlopen(request, timeout=90) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Unexpected source revision for {name}")
        file.write_bytes(data)


def texture(cache, out, key, name, alpha=None):
    image = Image.open(cache / (name + ".jpg")).convert("RGBA")
    if alpha:
        image.putalpha(Image.open(cache / alpha).convert("L"))
    write_map(out, key, image)


def write_map(out, key, image):
    count = max(image.size).bit_length()
    with (out / (key + ".rgba")).open("wb") as file:
        file.write(struct.pack("<III", *image.size, count))
        for _ in range(count):
            file.write(image.tobytes())
            image = image.resize(tuple(max(1, n // 2) for n in image.size), Image.Resampling.BOX)


def woodgrain(cache, out):
    # Single raw board, no nails or plank seams. The grain in the scan runs
    # down the image. Rotate the GL normal into along/across-grain axes.
    grey = Image.open(cache / "rough_wood_diff_1k.jpg").convert("L")
    x, y, _ = Image.open(cache / "rough_wood_nor_gl_1k.jpg").convert("RGB").split()
    rough = Image.open(cache / "rough_wood_rough_1k.jpg").convert("L")
    write_map(out, "woodgrain", Image.merge("RGBA", (grey, y.point(lambda v: 255 - v), x, rough)))


def cedar(cache, out):
    # Use the production vegetation cooker. It verifies its own LFS inputs.
    tree = cache / "cedar"
    subprocess.run([
        "cargo", "run", "--release", "--quiet", "--locked", "-p", "sashiko-vegetation-studio",
        "--", "generate", "--preset", "sugi", "--seed", "44", "--out", str(tree.resolve()),
    ], cwd=ROOT, check=True)
    (out / "cedar.tree").write_bytes((tree / "model.tree").read_bytes())
    for key in ("bark", "twigs"):
        write_map(out, key, Image.open(tree / (key + ".png")).convert("RGBA"))


def model(cache, out, name, node, key, budget):
    # These two source nodes have tightly packed, indexed triangles.
    doc = json.loads((cache / (name + ".gltf")).read_bytes())
    data = (cache / (name + ".bin")).read_bytes()

    def stream(index, n):
        acc = doc["accessors"][index]
        view = doc["bufferViews"][acc["bufferView"]]
        if view["buffer"] or "byteStride" in view:
            raise ValueError("unexpected vertex layout")
        dtype = {5126: "<f4", 5123: "<u2", 5125: "<u4"}[acc["componentType"]]
        offset = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        return np.frombuffer(data, dtype, acc["count"] * n, offset).reshape(-1, n)

    node = doc["nodes"][node]
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    transform = (np.eye(3) + 2 * (w * skew + skew @ skew)) @ np.diag(node.get("scale", [1] * 3))
    vertices, indices = [], []
    for part in doc["meshes"][node["mesh"]]["primitives"]:
        a = part["attributes"]
        p = stream(a["POSITION"], 3) @ transform.T
        normals = stream(a["NORMAL"], 3) @ np.linalg.inv(transform)
        uv = stream(a["TEXCOORD_0"], 2)
        indices.append(stream(part["indices"], 1).reshape(-1, 3) + np.uint32(sum(map(len, vertices))))
        vertices.append(np.column_stack((p, normals, uv)))
    v = np.vstack(vertices)
    faces = np.vstack(indices)
    low = v[:, :3].min(axis=0)
    high = v[:, :3].max(axis=0)
    v[:, :3] -= [(high[0]+low[0])/2, low[1], (high[2]+low[2])/2]
    v[:, :3] /= np.max(high - low)
    # Cluster by position, preserving the separate UV charts of leaf cards.
    for lod, divisions in enumerate(budget):
        groups = np.rint(v[:, :3] * divisions)
        # Keep separate UV islands at every level. Sharing those vertices
        # streaks whole texture strips across small rock faces.
        spatial, pos = np.unique(groups, axis=0, return_inverse=True)
        pos = pos.reshape(-1)
        if key == "rock":
            count = np.bincount(pos, minlength=len(spatial))
            centers = np.column_stack([np.bincount(pos, weights=v[:, k])/count for k in range(3)])
        groups = np.column_stack((groups, np.rint(v[:, 6:8] * (8 if key == "rock" else 10))))
        _, first, group = np.unique(groups, axis=0, return_index=True, return_inverse=True)
        reduced = group.reshape(-1)[faces]
        reduced = reduced[(reduced != np.roll(reduced, 1, axis=1)).all(axis=1)]
        unique = v[first].copy()
        if key == "rock":
            # Split UVs may not split the position on a shared edge.
            unique[:, :3] = centers[pos[first]]
            geom = pos[first][reduced]
            reduced = reduced[(geom != np.roll(geom, 1, axis=1)).all(axis=1)]
        # Collapsed triangles can remove the last reference to a vertex.
        # Keep the original triangle order but pack only reachable records.
        used, remapped = np.unique(reduced.reshape(-1), return_inverse=True)
        unique = unique[used]
        with (out / f"{key}-{lod}.mesh").open("wb") as file:
            file.write(struct.pack("<II", len(used), reduced.size))
            file.write(unique.astype("<f4").tobytes())
            file.write(remapped.astype("<u4").tobytes())
        print(key, lod, "triangles", len(reduced), flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    cache = args.folder / "source"
    sources(cache, args.offline)
    out = args.folder / "game"
    out.mkdir(exist_ok=True)
    def scan(name):
        return Scan(*(cache / f"{name}_{suffix}_2k.jpg"
                      for suffix in ["diff", "nor_gl", "rough", "ao", "disp"]))

    atlases(out, cache)
    ground_pair(out, scan("rocky_trail_02"), scan("forest_ground_04"), 2048)
    texture(cache, out, "trail", "gravelly_sand")
    texture(cache, out, "stone", "cliff_side")
    texture(cache, out, "stone_n", "cliff_side-normal")
    woodgrain(cache, out)
    texture(cache, out, "wood_n", "forrest_ground_03-normal")
    texture(cache, out, "rock", "namaqualand_boulder_02_diff_1k")
    texture(cache, out, "leaves", "wild_rooibos_bush_diff_1k", "wild_rooibos_bush-alpha.jpg")
    model(cache, out, "namaqualand_boulder_02", 0, "rock", [48, 15, 7])
    model(cache, out, "wild_rooibos_bush", 3, "shrub", [34, 9])
    cedar(cache, out)
    hdr = cv2.imdecode(np.frombuffer((cache / "goegap.hdr").read_bytes(), np.uint8), cv2.IMREAD_UNCHANGED)
    sky = np.clip(hdr[:, :, ::-1].astype(np.float64), 0., 4.)
    for key, levels in [
        ("irradiance", [ibl_filter.irradiance(sky, 64, 32, 256)]),
        ("specular", ibl_filter.prefilter(sky, 256, 128, 128)[:5]),
        ("brdf", [ibl_filter.brdf_lut(128, 128, 128)]),
    ]:
        (out / (key + ".hdr16")).write_bytes(ibl_filter.rgba16_bytes(levels))
    shaders(out, "terrain")


if __name__ == "__main__":
    main()
