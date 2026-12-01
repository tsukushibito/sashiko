"""Prepare the daylight recipes for the standard Bistro and Sponza scene viewer."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import numpy as np

from daylight import Daylight

ROOT = Path(__file__).resolve().parents[2]

SPONZA_REV = "4995a638c96dbc94376d3d6164e70fee3ac7f7a2"


def daylight_bistro(directory, ambient_occlusion):
    source = ROOT / "examples/renderer-scenes/assets/bistro/converted"
    doc = json.loads((source / "BistroExterior.gltf").read_bytes())
    # This daylight variant supplies its own lighting. Keep the original node
    # transforms (including the unit conversion) and material UV set zero.
    lights = "KHR_lights_punctual"
    for key in ("extensionsRequired", "extensionsUsed"):
        doc[key] = [name for name in doc.get(key, []) if name != lights]
        if not doc[key]:
            del doc[key]
    doc.get("extensions", {}).pop(lights, None)
    for node in doc["nodes"]:
        node.get("extensions", {}).pop(lights, None)
    # The converted ORM has black R even on exposed fabric and paving. The
    # Bistro comparison profile disables material AO while retaining G and B.
    if not ambient_occlusion:
        for material in doc["materials"]:
            if "occlusionTexture" in material:
                material["occlusionTexture"]["strength"] = 0.0
    def check_uvs(data):
        if isinstance(data, dict):
            if data.get("texCoord", 0) != 0:
                raise ValueError("Bistro daylight variant needs the authored texture UV set")
            for value in data.values():
                check_uvs(value)
        elif isinstance(data, list):
            for value in data:
                check_uvs(value)
    check_uvs(doc["materials"])
    for mesh in doc["meshes"]:
        for primitive in mesh["primitives"]:
            primitive["attributes"].pop("TEXCOORD_1", None)
    return stage_gltf(source, directory, doc, "BistroExterior.gltf")


def daylight_sponza(source, directory):
    raw = (source / "Sponza.gltf").read_bytes()
    if hashlib.sha256(raw).hexdigest() != "646c10cbc8fab990ca29f363e90e2d65155f3a3569506852eb1434a9465b9501":
        raise ValueError(f"expected Khronos Sponza at {SPONZA_REV}")
    doc = json.loads(raw)
    # These four primitives in the pinned asset contain parallel/zero tangent
    # frames. Omit only their tangent stream to request the cooker's MikkTSpace.
    for primitive in doc["meshes"][0]["primitives"]:
        attrs = primitive["attributes"]
        if attrs.get("TANGENT") in (189, 193, 238):
            del attrs["TANGENT"]
    return stage_gltf(source, directory, doc, "Sponza.gltf")


def stage_gltf(source, directory, doc, filename):
    for record in doc["buffers"] + doc["images"]:
        rel = Path(record["uri"])
        if rel.is_absolute() or ".." in rel.parts:
            raise ValueError("expected a local asset URI")
        target = directory / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if not target.exists():
            try:
                os.link(source / rel, target)
            except OSError:
                shutil.copyfile(source / rel, target)
    path = directory / filename
    path.write_text(json.dumps(doc), encoding="utf8")
    return path


def camera_views(conditions, bistro):
    views = {v["name"]: v for v in conditions["views"]}
    if bistro:
        views["bistro-corner"] = dict(position=[-23.01494, 6.42312, -0.15436],
                                      target=[-13.36295, 3.82032, 0.09966], vertical_fov_degrees=37.83862)
    selected = {}
    for key in (("bistro-corner", "street") if bistro else ("gallery", "renderer")):
        v = views[key]
        forward = np.subtract(v["target"], v["position"])
        selected[key] = dict(position=v["position"], forward=(forward / np.linalg.norm(forward)).tolist(),
                             up=[0, 1, 0], vertical_fov_degrees=v["vertical_fov_degrees"], mirror_x=False)
    return selected


def prepare_scene(name, work, sponza, cook, *, cache=None, timings=None, image_workers=None,
                  gpu_batch_images=None, gpu_batch_mib=None):
    work = work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    bistro = name == "bistro"
    conditions = json.loads((ROOT / f"examples/renderer-scenes/assets/{name}/conditions.json").read_bytes())
    url = "https://developer.nvidia.com/orca/amazon-lumberyard-bistro" if bistro else (
        f"https://github.com/KhronosGroup/glTF-Sample-Assets/tree/{SPONZA_REV}/Models/Sponza")
    recipe = dict(views=camera_views(conditions, bistro), sky_color=[0.55, 0.68, 0.92],
                  shadow_resolution=1024, shadow_distance=100., virtual_shadows=True, fxaa=True,
                  **Daylight(name).recipe(work),
                  attribution=dict(title="Amazon Lumberyard Bistro Exterior" if bistro else "Sponza",
                                   authors="Amazon Lumberyard; sky by Hošek and Wilkie" if bistro else "Crytek, Frank Meinl, Marko Dabrovic, Alexandre Pestana, Khronos; sky by Hošek and Wilkie",
                                   source=url, license="CC BY 4.0" if bistro else "CRYENGINE Asset License Agreement",
                                   changes="Cooked mesh and PBR textures, daylight lighting and baked GI for Sashiko."))
    recipe_path = work / "recipe.json"
    recipe_path.write_text(json.dumps(recipe, indent=2), encoding="utf8")
    package = work / "scene"
    with tempfile.TemporaryDirectory(dir=work) as staging:
        directory = Path(staging)
        model = (daylight_bistro(directory, conditions["lighting"]["ambient_occlusion"]["enabled"])
                 if bistro else daylight_sponza(sponza.resolve(), directory))
        args = [cook, "scene", model, recipe_path, package, "--cache", cache or work / "scene-cache"]
        if timings is not None:
            args.extend(["--timings", timings])
        if image_workers is not None:
            args.extend(["--image-workers", str(image_workers)])
        if gpu_batch_mib is not None:
            args.extend(["--gpu-batch-mib", str(gpu_batch_mib)])
        if gpu_batch_images is not None:
            args.extend(["--gpu-batch-images", str(gpu_batch_images)])
        subprocess.run(args, check=True)


def prepare(name, work, sponza, cook, backends, *, cache=None, timings=None, image_workers=None,
            gpu_batch_images=None, gpu_batch_mib=None):
    work = work.resolve()
    prepare_scene(name, work, sponza, cook, cache=cache, timings=timings, image_workers=image_workers,
                  gpu_batch_images=gpu_batch_images, gpu_batch_mib=gpu_batch_mib)
    package = work / "scene"
    from bake_standard import bake_scene
    bake = work / "bake.json"
    shutil.copyfile(ROOT / f"examples/renderer-scenes/assets/{name}/bake.json", bake)
    bake_scene(package, bake, work, cook)
    subprocess.run([sys.executable, ROOT / "tools/shaders/pack_agx.py", "--package", package], check=True)
    for backend in dict.fromkeys(backends):
        profile = ROOT / "examples/renderer-scenes/shader-profiles" / f"{name}.json"
        subprocess.run([cook, "shader", "package", "--profile", profile, "--backend", backend,
                        "--source", ROOT / "crates/sashiko-renderer/standard-shaders", "--output", package / "shaders"],
                       cwd=ROOT, check=True)



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", choices=("bistro", "sponza"))
    parser.add_argument("output", type=Path)
    parser.add_argument("--sponza-source", type=Path, help="pinned Khronos Models/Sponza/glTF directory")
    parser.add_argument("--cook", type=Path, required=True)
    parser.add_argument("--scene-only", action="store_true")
    parser.add_argument("--cache", type=Path, help="static asset conversion cache (default: OUTPUT/scene-cache)")
    parser.add_argument("--timings", type=Path, help="write scene cook timings to JSON")
    parser.add_argument("--gpu-batch-mib", type=int, help="GPU batch working set in MiB (default: 128)")
    parser.add_argument("--gpu-batch-images", type=int, help="maximum ready images per GPU submission")
    parser.add_argument("--image-workers", type=int, help="maximum concurrent texture conversions")
    parser.add_argument("--backend", action="append", choices=["vulkan", "d3d12"],
                        help="native shader target, repeat for a multi-backend viewer (default: vulkan)")
    args = parser.parse_args()
    if args.scene == "sponza" and not args.sponza_source:
        parser.error("sponza requires --sponza-source")
    if args.scene_only:
        prepare_scene(args.scene, args.output, args.sponza_source, args.cook.resolve(),
                      cache=args.cache, timings=args.timings, image_workers=args.image_workers,
                      gpu_batch_images=args.gpu_batch_images, gpu_batch_mib=args.gpu_batch_mib)
    else:
        prepare(args.scene, args.output, args.sponza_source, args.cook.resolve(), args.backend or ["vulkan"],
                cache=args.cache, timings=args.timings, image_workers=args.image_workers,
                gpu_batch_images=args.gpu_batch_images, gpu_batch_mib=args.gpu_batch_mib)
