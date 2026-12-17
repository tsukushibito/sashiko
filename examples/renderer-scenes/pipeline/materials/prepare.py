"""Cook six real-time materials from the same reproducible, unlit source meshes."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from geometry import METRES, model
from textures import maps, studio

PROJECT = Path(__file__).resolve().parents[2]
NAMES = ("copper", "paint", "fabric", "coat", "soil", "leaf")


def view(distance):
    return {
        "position": [0, (1.66 + 0.17 * distance) * METRES, distance * METRES],
        "forward": [0, -0.17, -1],
        "up": [0, 1, 0],
        "vertical_fov_degrees": 29.8,
        "mirror_x": False,
    }


def assemble(root):
    maps(root)
    model(root, NAMES)
    recipe = {
        "views": {"materials": view(10.75), "transition": view(64), "distant": view(120)},
        "sun_direction": [-0.52, 0.76, 0.38],
        "sun_color": [1.0, 0.93, 0.85],
        "sun_lux": 4.2,
        "sky_color": [0.029, 0.037, 0.049],
        "shadow_resolution": 1024,
        "shadow_distance": 145 * METRES,
        "fxaa": True,
        "backdrop": studio(root),
        "texture_policy": {"default": "rgba8"},
        "material_overrides": {},
    }
    for slot, name in enumerate(NAMES):
        file = name + ".material.json"
        shutil.copyfile(PROJECT / "assets/materials" / file, root / file)
        recipe["material_overrides"][str(slot)] = file
    (root / "recipe.json").write_text(json.dumps(recipe), encoding="utf-8")


def cook(tool, backend, out):
    scene = out / "scene"
    shaders = out / "shaders"
    if backend not in ("vulkan", "d3d12"):
        raise ValueError("the materials target requires Vulkan or D3D12")
    with tempfile.TemporaryDirectory(dir=out) as d:
        src = Path(d)
        assemble(src)
        subprocess.run(
            [tool, "scene", src / "gallery.gltf", src / "recipe.json", scene], check=True
        )
    rows = json.loads(subprocess.check_output([tool, "material-report", scene]))
    for name, row in zip(NAMES, rows):
        row["name"] = name
    (out / "material-report.json").write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")
    profile = [
        "--profile",
        PROJECT / "shader-profiles/materials.json",
        "--backend",
        backend,
        "--output",
        shaders,
    ]
    standard = PROJECT.parents[1] / "crates/sashiko-renderer/standard-shaders"
    subprocess.run([tool, "shader", "package", *profile, "--source", standard], check=True)
    subprocess.run([tool, "shader", "material", *profile, "--scene", scene], check=True)


if __name__ == "__main__":
    cook(sys.argv[1], sys.argv[2], Path(sys.argv[3]))
