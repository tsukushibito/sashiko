"""Cook the pinned Sponza glTF into the opaque DDGI TLAS and hit-material stream."""
import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image


def cook(source, output):
    scene = json.loads(source.read_bytes())
    raw = (source.parent / scene["buffers"][0]["uri"]).read_bytes()
    if hashlib.sha256(raw).hexdigest() != "fdbdbfb6a76edeb6626f28a1401bc1536bb1c864131a64e90fbc3df2d2d191bd":
        raise ValueError("Expected the pinned Khronos Sponza mesh")
    node, = scene["nodes"]
    if set(node) != {"scale", "mesh"} or not np.allclose(node["scale"], 0.008):
        raise ValueError("Unexpected Sponza node transform")

    def accessor(index):
        item = scene["accessors"][index]
        view = scene["bufferViews"][item["bufferView"]]
        dtype = np.dtype({5123: "<u2", 5125: "<u4", 5126: "<f4"}[item["componentType"]])
        width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}[item["type"]]
        offset = view.get("byteOffset", 0) + item.get("byteOffset", 0)
        return np.ndarray((item["count"], width), dtype, raw, offset,
                          (view.get("byteStride", width * dtype.itemsize), dtype.itemsize))

    def sample(texture, uv):
        image = scene["textures"][texture["index"]]["source"]
        with Image.open(source.parent / scene["images"][image]["uri"]) as source_image:
            pixels = np.asarray(source_image.convert("RGBA"))
        h, w = pixels.shape[:2]
        return pixels[(uv[:, 1] * h).astype(int), (uv[:, 0] * w).astype(int)] / 255.0

    triangles, records = [], []
    for primitive in scene["meshes"][node["mesh"]]["primitives"]:
        attributes = primitive["attributes"]
        indices = accessor(primitive["indices"]).reshape(-1, 3)
        triangle = accessor(attributes["POSITION"])[indices] * np.float32(node["scale"][0])
        uv = accessor(attributes["TEXCOORD_0"])[indices].mean(axis=1) % 1
        normal = np.cross(triangle[:, 1] - triangle[:, 0], triangle[:, 2] - triangle[:, 0])
        length = np.linalg.norm(normal, axis=1)
        keep = length > 1e-10
        material = scene["materials"][primitive["material"]]
        pbr = material["pbrMetallicRoughness"]
        base = np.ones((len(indices), 4))
        if "baseColorTexture" in pbr:
            base = sample(pbr["baseColorTexture"], uv)
            rgb = base[:, :3]
            base[:, :3] = np.where(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055) ** 2.4)
        base *= pbr.get("baseColorFactor", [1, 1, 1, 1])
        if material.get("alphaMode") == "MASK":
            keep &= base[:, 3] >= material.get("alphaCutoff", 0.5)
        roughness = pbr.get("roughnessFactor", 1.0)
        metallic = pbr.get("metallicFactor", 1.0)
        if "metallicRoughnessTexture" in pbr:
            packed = sample(pbr["metallicRoughnessTexture"], uv[keep])
            roughness = roughness * packed[:, 1]
            metallic = metallic * packed[:, 2]
        record = np.empty((keep.sum(), 8), dtype="<f4")
        record[:, :3] = normal[keep] / length[keep, None]
        record[:, 3] = 1.0 + roughness
        record[:, 4:7] = base[keep, :3]
        record[:, 7] = metallic
        records.append(record)
        triangles.append(triangle[keep])
    output.mkdir(exist_ok=True, parents=True)
    np.concatenate(triangles).astype("<f4").tofile(output / "tri.bin")
    np.concatenate(records).tofile(output / "world.bin")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gltf", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    cook(args.gltf, args.output)
