"""Prepare the daylight recipes for the standard Bistro and Sponza scene viewer."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from environment_map import equal_area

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


def sky_maps(work, strength):
    path = ROOT / "examples/renderer-scenes/assets/bistro/environment/san_giuseppe_bridge_4k.hdr"
    hdr = cv2.imread(str(path), cv2.IMREAD_UNCHANGED)
    if hdr is None or not np.isfinite(hdr).all() or hdr.min() < 0:
        raise ValueError("missing or invalid San Giuseppe Bridge panorama")
    # Use the existing samples' Rec.709 luminance cap for illumination. Preserve
    # chromaticity and use the original panorama for visible background rays.
    y = hdr @ np.array([0.0722, 0.7152, 0.2126], dtype=np.float32)
    lighting = hdr * (strength * np.minimum(1., 4. / np.maximum(y, 1e-8)))[:, :, None]
    scale = 2. ** math.ceil(math.log2(max(1., float(hdr.max()) / 65504)))
    return dict(
        backdrop=equal_area(hdr, work / "display.rgba16f", 2048, scale),
        lighting_sky=equal_area(lighting, work / "lighting.rgba16f", 1024, 1.),
    )


def prepare(name, work, sponza, cook, backends):
    work = work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    bistro = name == "bistro"
    conditions = json.loads((ROOT / f"examples/renderer-scenes/assets/{name}/conditions.json").read_bytes())
    sun = (dict(direction_to_light=[0.519167, 0.4784949, -0.7081725], irradiance_rgb=[8.4, 8., 7.1])
           if bistro else conditions["lighting"]["sun"])
    rgb = np.array(sun["irradiance_rgb"])
    url = "https://developer.nvidia.com/orca/amazon-lumberyard-bistro" if bistro else (
        f"https://github.com/KhronosGroup/glTF-Sample-Assets/tree/{SPONZA_REV}/Models/Sponza")
    recipe = dict(views=camera_views(conditions, bistro), sun_direction=sun["direction_to_light"], sun_color=(rgb / rgb.max()).tolist(),
                  sun_lux=float(rgb @ [0.2126, 0.7152, 0.0722]), sky_color=[0.55, 0.68, 0.92],
                  shadow_resolution=1024, shadow_distance=100., virtual_shadows=True, fxaa=True,
                  **sky_maps(work, 0.92 if bistro else 1.0),
                  attribution=dict(title="Amazon Lumberyard Bistro Exterior" if bistro else "Sponza",
                                   authors="Amazon Lumberyard; HDR by Greg Zaal" if bistro else "Crytek, Frank Meinl, Marko Dabrovic, Alexandre Pestana, Khronos; HDR by Greg Zaal",
                                   source=url, license="CC BY 4.0; environment CC0" if bistro else "CRYENGINE Asset License Agreement; environment CC0",
                                   changes="Cooked mesh and PBR textures, daylight lighting and baked GI for Sashiko."))
    recipe_path = work / "recipe.json"
    recipe_path.write_text(json.dumps(recipe, indent=2), encoding="utf8")
    bake = work / "bake.json"
    lighting_bake = {
        "texels_per_metre": 4,
        "reflection_probes": {"method": "supported", "spacing_metres": 4 if bistro else 2,
                              "max_probes": 96 if bistro else 22, "resident_probes": 32,
                              "blended_probes": 4, "repair": True},
    }
    if bistro:
        lighting_bake["rough_reflection_lightmaps"] = True
        lighting_bake["volumes"] = [
            dict(name="Arcade stonework", min=[22.4, 4.75, 25.8], max=[23.9, 8.3, 27.35]),
            dict(name="Cafe awning", min=[-3.6, 4.6, -1.4], max=[-3.0, 5.1, -0.8]),
            dict(name="Cafe frontage", min=[-1.5, 5.8, -8.0], max=[-1.0, 6.4, -7.4]),
            dict(name="Sheltered seating", min=[13.2, 1.7, 6.7], max=[13.7, 2.2, 7.2]),
        ]
        for volume in lighting_bake["volumes"]:
            volume.update(multiplier=1.0, metric_charts=True)
    bake.write_text(json.dumps({"lighting_bake": lighting_bake}, indent=2), encoding="utf8")
    package = work / "scene"
    with tempfile.TemporaryDirectory(dir=work) as staging:
        directory = Path(staging)
        model = (daylight_bistro(directory, conditions["lighting"]["ambient_occlusion"]["enabled"])
                 if bistro else daylight_sponza(sponza.resolve(), directory))
        subprocess.run([cook, "scene", model, recipe_path, package], check=True)
    coverage = work / "coverage.json"
    with coverage.open("w", encoding="utf8") as report:
        subprocess.run([cook, "preview-lighting", package, bake], check=True, stdout=report)
    for entry in json.loads(coverage.read_bytes())["entries"]:
        if entry["method"] == "missing":
            raise ValueError(entry["issue"])
    subprocess.run([cook, "bake-lighting", package, bake], check=True)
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
    parser.add_argument("--backend", action="append", choices=["vulkan", "d3d12"],
                        help="native shader target, repeat for a multi-backend viewer (default: vulkan)")
    args = parser.parse_args()
    if args.scene == "sponza" and not args.sponza_source:
        parser.error("sponza requires --sponza-source")
    prepare(args.scene, args.output, args.sponza_source, args.cook.resolve(), args.backend or ["vulkan"])
