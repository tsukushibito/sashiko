"""Prepare the official sky, cook recipe and distance-LOD geometry for the exported section."""
import argparse
import json
from pathlib import Path
import subprocess

from solar import prepare as prepare_solar_lighting


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="task directory containing gltf/section.gltf")
    parser.add_argument("panorama", type=Path)
    parser.add_argument("meshoptimizer", type=Path, help="installed meshoptimizer 0.23.0 directory")
    parser.add_argument("--settings", type=Path, help="source scene settings, including optional lighting_bake.volumes")
    parser.add_argument("--ue-comparison", action="store_true",
                        help="use UE5.8-style EON direct diffuse for the comparison package")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[2]
    subprocess.run(["node", str(Path(__file__).with_name("reduce.mjs")), str(args.directory / "gltf"),
                    str(args.meshoptimizer.resolve())], check=True)
    solar = prepare_solar_lighting(args.panorama, args.directory)
    recipe = json.loads((args.settings or repo / "examples/renderer-scenes/assets/namaqualand/section-settings.json").read_text())
    if args.ue_comparison:
        recipe["diffuse_policy"] = {"default": "eon"}
    gltf = json.loads((args.directory / "gltf/section.gltf").read_bytes())
    # The scene cooker assigns one primitive ID to each first-seen mesh/slot pair.
    # Classify receivers by authored material across the whole exported section.
    slots = {}
    for node in gltf["nodes"]:
        mesh = node["mesh"]
        for slot, primitive in enumerate(gltf["meshes"][mesh]["primitives"]):
            slots.setdefault((mesh, slot), gltf["materials"][primitive["material"]]["name"])
    ground = {"landscape_main", "landscape_background", "damp_sand"}
    static = ("namaqualand_boulder", "namaqualand_rock", "namaqualand_cliff", "namaqualand_stone")
    recipe["lighting_bake"] = {
        "terrain_primitives": [i for i, name in enumerate(slots.values()) if name in ground],
        "probe_primitives": [i for i, name in enumerate(slots.values())
                             if name not in ground and name != "cliff_side" and not name.startswith(static)],
        **recipe.get("lighting_bake", {}),
    }
    thresholds = {}
    for index, material in enumerate(gltf["materials"]):
        name = material["name"]
        if name.startswith("flower_") or name in ("tiny_purple_succulant", "crystalline_iceplant"):
            thresholds[index] = 900
        elif name.startswith("searsia_lucida"):
            thresholds[index] = 550
        elif name.startswith("namaqualand_boulder_"):
            thresholds[index] = 950
        elif name in ("landscape_main", "landscape_background", "damp_sand"):
            thresholds[index] = 1
    recipe.update(**solar,
                  reduced_gltf=dict(path="gltf/reduced.gltf", min_pixels=3000, material_min_pixels=thresholds))
    (args.directory / "recipe.json").write_text(json.dumps(recipe), encoding="utf8")
    # Keep the monolithic recipe for lighting comparisons. The standard pipeline
    # cooks geometry once and bakes the budgeted surface and probe products.
    lighting = recipe.pop("lighting_bake")
    (args.directory / "scene-only.json").write_text(json.dumps(recipe), encoding="utf8")
    budget = json.loads((repo / "examples/renderer-scenes/assets/namaqualand/budget.json").read_bytes())
    budget["probe_primitives"] = lighting["probe_primitives"]
    (args.directory / "budget.json").write_text(json.dumps(budget), encoding="utf8")


if __name__ == "__main__":
    main()
