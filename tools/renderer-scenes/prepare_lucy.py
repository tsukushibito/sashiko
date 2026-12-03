"""Cook the Stanford Lucy diffuse room with the geometry of the Cycles fixture."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "crates/sashiko-lightmap-bake/tests/fixtures/cycles/lucy"


def meshes():
    data = json.loads((FIXTURE / "scenes.json").read_bytes())
    room = data["scenes"]["lucy-room"]
    quad = [[0, 1, 2], [0, 2, 3]]
    yield "floor", data["floor"], quad, data["floor_reflectance"], [0] * 3
    for wall in room["walls"]:
        yield wall["name"], wall["vertices"], quad, wall["rgb"], [0] * 3
    yield "panel", room["emitter"]["vertices"], quad, [0] * 3, room["emitter"]["rgb_radiance"]
    model = room["occluder"]
    raw = gzip.decompress((FIXTURE / model["file"]).read_bytes())
    if hashlib.sha256(raw).hexdigest() != model["obj_sha256"]:
        raise ValueError("unexpected Lucy mesh digest")
    vertices = np.array(
        [line.split()[1:] for line in raw.splitlines() if line.startswith(b"v ")], dtype=np.float32
    )
    faces = np.array([line.split()[1:] for line in raw.splitlines() if line.startswith(b"f ")], dtype=int) - 1
    lo, hi = vertices.min(axis=0), vertices.max(axis=0)
    origin = (lo + hi) * 0.5
    origin[2] = lo[2]
    vertices = (vertices - origin) * (model["height_m"] / (hi[2] - lo[2]))
    yield "Lucy", vertices, faces, model["rgb"], [0] * 3


def prepare(work, cook):
    work.mkdir(parents=True, exist_ok=True)
    doc = dict(
        asset={"version": "2.0"},
        scenes=[{"nodes": []}],
        scene=0,
        nodes=[],
        meshes=[],
        materials=[],
        bufferViews=[],
        accessors=[],
        extensionsUsed=["KHR_materials_emissive_strength"],
    )
    payload = bytearray()

    def accessor(data, shape, component):
        data = np.ascontiguousarray(data)
        view = len(doc["bufferViews"])
        doc["bufferViews"].append(dict(buffer=0, byteOffset=len(payload), byteLength=data.nbytes))
        payload.extend(data.tobytes())
        item = dict(bufferView=view, componentType=component, count=len(data), type=shape)
        if shape == "VEC3":
            item.update(min=data.min(axis=0).tolist(), max=data.max(axis=0).tolist())
        doc["accessors"].append(item)
        return len(doc["accessors"]) - 1

    for name, vertices, faces, color, emission in meshes():
        tri = np.asarray(vertices, dtype="<f4")[faces][:, :, [0, 2, 1]].copy()
        tri[:, :, 2] *= -1
        n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        n /= np.linalg.norm(n, axis=1)[:, None]
        xyz = tri.reshape(-1, 3)
        pos = accessor(xyz, "VEC3", 5126)
        normal = accessor(np.repeat(n, 3, axis=0), "VEC3", 5126)
        uv = accessor(np.tile(np.array([[0, 0], [1, 0], [0, 1]], dtype="<f4"), (len(tri), 1)), "VEC2", 5126)
        index = accessor(np.arange(len(xyz), dtype="<u4"), "SCALAR", 5125)
        material = dict(
            name=name,
            pbrMetallicRoughness=dict(baseColorFactor=[*color, 1], metallicFactor=0, roughnessFactor=1),
            doubleSided=True,
        )
        if max(emission):
            material.update(
                emissiveFactor=[v / max(emission) for v in emission],
                extensions={"KHR_materials_emissive_strength": {"emissiveStrength": max(emission)}},
            )
        i = len(doc["meshes"])
        doc["materials"].append(material)
        doc["meshes"].append(
            dict(
                name=name,
                primitives=[
                    dict(
                        attributes=dict(POSITION=pos, NORMAL=normal, TEXCOORD_0=uv), indices=index, material=i
                    )
                ],
            )
        )
        doc["nodes"].append(dict(mesh=i, name=name))
        doc["scenes"][0]["nodes"].append(i)
    doc["buffers"] = [dict(uri="lucy.bin", byteLength=len(payload))]
    (work / "lucy.bin").write_bytes(payload)
    (work / "lucy.gltf").write_text(json.dumps(doc))
    recipe = ROOT / "examples/renderer-scenes/assets/lucy/scene.json"
    subprocess.run([cook, "scene", work / "lucy.gltf", recipe, work / "scene"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cook", required=True, type=Path)
    parser.add_argument("--bake", action="store_true")
    args = parser.parse_args()
    prepare(args.output.resolve(), args.cook.resolve())
    if args.bake:
        package = args.output.resolve() / "scene"
        recipe = ROOT / "examples/renderer-scenes/assets/lucy/budget.json"
        with tempfile.TemporaryDirectory(dir=args.output) as scratch:
            atlas = Path(scratch).resolve() / "atlas"
            subprocess.run([args.cook.resolve(), "bake-budget", package, recipe, atlas], check=True)
            subprocess.run([args.cook.resolve(), "attach-budget", package, atlas], check=True)
