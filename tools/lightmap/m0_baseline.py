"""M0 measurements for the diffuse Cycles fixtures in cycles_reference.py."""

import json
import subprocess
from pathlib import Path

import bpy
import numpy as np


FLOOR_SIZE = 64
RAYS = (16384, 65536)
ROOT = Path(__file__).resolve().parents[2]


def y_up(p):
    return (p[0], p[2], -p[1])


def export_scene(spec, patch_size, patch_metres):
    """Use the imported Blender mesh, including the GLB node transform."""
    meshes = []
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH":
            continue
        mesh = obj.data
        mesh.calc_loop_triangles()
        nodes = obj.active_material.node_tree.nodes
        shader = nodes.get("Material Output").inputs["Surface"].links[0].from_node
        rgb = list(shader.inputs["Color"].default_value[:3])
        if shader.type == "BSDF_DIFFUSE":
            diffuse, emission = rgb, [0] * 3
        elif shader.type == "EMISSION":
            diffuse, emission = [0] * 3, [c * shader.inputs["Strength"].default_value for c in rgb]
        else:
            raise ValueError(f"unsupported M0 material on {obj.name}: {shader.type}")
        vertices = [y_up(obj.matrix_world @ vertex.co) for vertex in mesh.vertices]
        meshes.append({"triangles": [[vertices[i] for i in t.vertices] for t in mesh.loop_triangles],
                       "diffuse": diffuse, "emission": emission})
    offsets = [((i + 0.5) / patch_size - 0.5) * patch_metres for i in range(patch_size)]
    patches = {name: [y_up((x + dx, y + dy, 0)) for dy in offsets for dx in offsets]
               for name, (x, y) in spec["floor_probes_xy"].items()}
    return {"meshes": meshes, "sky": spec["world_radiance"], "patches": patches}


def bake_floor(floor, path, spec, patches, seeds, bake_pixels):
    scene = bpy.context.scene
    image = bpy.data.images.new("indirect floor", FLOOR_SIZE, FLOOR_SIZE, float_buffer=True, is_data=True)
    floor.active_material.node_tree.nodes.active.image = image
    sums = np.zeros((FLOOR_SIZE, FLOOR_SIZE, 4), dtype=np.float64)
    for seed in seeds:
        scene.cycles.seed = seed
        sums += np.reshape(bake_pixels(image, "INDIRECT"), sums.shape)
    pixels = (sums / len(seeds)).astype(np.float32)
    image.pixels.foreach_set(pixels.ravel())
    settings = scene.render.image_settings
    settings.file_format = "OPEN_EXR"
    settings.color_mode = "RGBA"
    settings.color_depth = "32"
    settings.exr_codec = "ZIP"
    image.save_render(str(path.resolve()), scene=scene)
    stored = bpy.data.images.load(str(path.resolve()), check_existing=False)
    stored.colorspace_settings.name = "Non-Color"
    actual = np.empty_like(pixels)
    stored.pixels.foreach_get(actual.ravel())
    np.testing.assert_array_equal(actual, pixels)
    # Blender image pixels start at the lower left. The floor spans [-1,1] m.
    for name, xy in spec["floor_probes_xy"].items():
        u, v = ((np.array(xy) + 1) * FLOOR_SIZE / 2).astype(int)
        np.testing.assert_allclose(actual[v, u, :3], patches[name]["indirect"]["mean"],
                                   atol=0.006, rtol=0.05, err_msg=f"{path.name} {name}")
    bpy.data.images.remove(stored)


def compare_legacy(fixtures, reference, output):
    runs = []
    for rays in RAYS:
        command = ["cargo", "run", "--locked", "--release", "--quiet", "-p", "sashiko-lightmap-bake",
                   "--example", "legacy_patches", "--", str(rays)]
        result = subprocess.run(command, input=json.dumps(fixtures), stdout=subprocess.PIPE,
                                text=True, cwd=ROOT, check=True)
        runs.append(json.loads(result.stdout))
    report = {"signal": reference["signal"], "scene_sha256": reference["scene_sha256"],
              "backend": "sashiko-lighting-bake CPU", "legacy_rays_per_receiver": RAYS,
              "cycles_samples_per_texel": reference["samples_per_texel"], "cycles_seeds": reference["seeds"],
              "floor_exr_size": FLOOR_SIZE, "scenes": {}}
    for scene, probes in reference["scenes"].items():
        report["scenes"][scene] = {}
        for name, modes in probes.items():
            measured = {}
            for mode, data in modes.items():
                low, high = [np.array(run[scene][name][mode]) for run in runs]
                mean = np.array(data["mean"])
                if not np.isfinite([low, high]).all():
                    raise ValueError(f"nonfinite legacy output: {scene} {name} {mode}")
                measured[mode] = {"cycles_mean": mean.tolist(),
                                  "cycles_max_seed_deviation": np.max(abs(data["per_seed"] - mean), axis=0).tolist(),
                                  "legacy_low": low.tolist(), "legacy_high": high.tolist(),
                                  "legacy_minus_cycles": (high - mean).tolist(),
                                  "legacy_high_minus_low": (high - low).tolist()}
            report["scenes"][scene][name] = measured
    for run in runs:
        plane = run["uniform-plane"]["centre"]
        np.testing.assert_allclose(plane["direct"], fixtures["uniform-plane"]["sky"], rtol=1e-6)
        np.testing.assert_allclose(plane["indirect"], 0, atol=1e-7)
        room = run["diffuse-room"]
        np.testing.assert_allclose(room["shadow"]["direct"], 0, atol=1e-7)
        if (min(room["shadow"]["indirect"]) <= 0 or min(room["front"]["direct"]) <= 0
                or room["left"]["indirect"][0] <= room["left"]["indirect"][1]
                or room["right"]["indirect"][1] <= room["right"]["indirect"][0]):
            raise ValueError("unexpected legacy shadow, exposed floor or colour bleeding")
    (output / "legacy-comparison.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print("scene / patch / pass | Cycles mean RGB | legacy CPU RGB | legacy minus Cycles")
    for scene, patches in report["scenes"].items():
        for patch, modes in patches.items():
            for mode, row in modes.items():
                columns = [", ".join(f"{v:.6f}" for v in row[key])
                           for key in ("cycles_mean", "legacy_high", "legacy_minus_cycles")]
                print(f"{scene} / {patch} / {mode} | " + " | ".join(columns))
