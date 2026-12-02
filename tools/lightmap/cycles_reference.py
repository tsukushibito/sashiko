"""Bake linear diffuse lighting over small, fixed floor patches with Blender 4.2."""

import argparse
import gzip
import hashlib
import json
import math
import os
import statistics
import sys
import traceback
from pathlib import Path

import bpy
from mathutils import Matrix, Vector


FIXTURES = Path(__file__).resolve().parents[2] / "crates/sashiko-lightmap-bake/tests/fixtures/cycles"
SEEDS = (17, 41, 73, 101)
SAMPLES = 2048
SIZE = 4
PATCH_METRES = 0.002
ABS_TOL = 0.002
REL_TOL = 0.04


def fixture_dir(room):
    return FIXTURES / "lucy" if room == "lucy" else FIXTURES


def load_lucy(spec):
    raw = gzip.decompress((fixture_dir("lucy") / spec["file"]).read_bytes())
    if hashlib.sha256(raw).hexdigest() != spec["obj_sha256"]:
        raise ValueError("unexpected Stanford Lucy OBJ")
    vertices = [Vector(tuple(map(float, line.split()[1:]))) for line in raw.splitlines() if line.startswith(b"v ")]
    faces = [tuple(int(i)-1 for i in line.split()[1:]) for line in raw.splitlines() if line.startswith(b"f ")]
    lo, hi = ([op(v[i] for v in vertices) for i in range(3)] for op in (min, max))
    origin = Vector(((lo[0]+hi[0])/2, (lo[1]+hi[1])/2, lo[2]))
    scale = spec["height_m"] / (hi[2]-lo[2])
    mesh = bpy.data.meshes.new("Stanford Lucy")
    mesh.from_pydata([(v-origin)*scale for v in vertices], [], faces)
    mesh.update()
    obj = bpy.data.objects.new("Lucy", mesh)
    bpy.context.collection.objects.link(obj)
    obj.data.materials.append(material("Lucy grey", spec["rgb"]))
    # A common nonoverlapping UV map for Cycles and the external bakers.
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(island_margin=0.012)
    # Concave folds can project onto another face of the same island.
    # Separate overlapping triangles before packing the reference UV sheet.
    bpy.ops.uv.select_all(action="DESELECT")
    bpy.ops.uv.select_overlap()
    bpy.ops.object.mode_set(mode="OBJECT")
    uv = mesh.uv_layers.active.data
    separate = [p for p in mesh.polygons if all(uv[i].select for i in p.loop_indices)]
    for index, face in enumerate(separate):
        shift = Vector((2 + index % 32, 2 + index // 32))
        for i in face.loop_indices:
            uv[i].uv += shift
    if separate:
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.uv.select_all(action="SELECT")
        bpy.ops.uv.pack_islands(margin_method="FRACTION", margin=0.004, shape_method="CONCAVE")
        bpy.ops.object.mode_set(mode="OBJECT")
    return obj


def material(name, rgb, emission=False):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes = mat.node_tree.nodes
    nodes.remove(nodes.get("Principled BSDF"))
    shader = nodes.new("ShaderNodeEmission" if emission else "ShaderNodeBsdfDiffuse")
    shader.inputs["Color"].default_value = (*rgb, 1)
    mat.node_tree.links.new(shader.outputs[0], nodes.get("Material Output").inputs["Surface"])
    return mat


def quad(name, verts, mat):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], [(0, 1, 2, 3)])
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def set_floor_uv(floor, xy, width):
    mesh = floor.data
    layer = mesh.uv_layers.active or mesh.uv_layers.new(name="BakeUV")
    for loop in mesh.loops:
        pos = mesh.vertices[loop.vertex_index].co
        layer.data[loop.index].uv = tuple((pos[i] - xy[i]) / width + 0.5 for i in range(2))


def load_box(spec):
    path = FIXTURES / spec["file"]
    if hashlib.sha256(path.read_bytes()).hexdigest() != spec["sha256"]:
        raise ValueError("unexpected Box.glb hash")
    bpy.ops.import_scene.gltf(filepath=str(path))
    box, = [obj for obj in bpy.context.selected_objects if obj.type == "MESH"]
    # Apply the glTF node hierarchy before placing the cube in Blender world space.
    transform = box.matrix_world.copy()
    box.parent = None
    box.data.transform(transform)
    box.matrix_world = Matrix.Identity(4)
    box.scale = spec["dimensions"]  # source cube has unit sides, centred at the origin
    box.location = spec["centre"]
    bpy.context.view_layer.update()
    corners = [box.matrix_world @ Vector(v) for v in box.bound_box]
    for axis, (c, d) in enumerate(zip(spec["centre"], spec["dimensions"])):
        bounds = min(v[axis] for v in corners), max(v[axis] for v in corners)
        if max(abs(bounds[0] - c + d / 2), abs(bounds[1] - c - d / 2)) > 1e-5:
            raise ValueError("imported Box bounds differ from fixture")
    box.data.materials.clear()
    box.data.materials.append(material("box", spec["rgb"]))


def setup(data, spec, samples):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 8
    scene.cycles.diffuse_bounces = 8
    scene.cycles.sample_clamp_direct = 0
    scene.cycles.sample_clamp_indirect = 0
    scene.world = bpy.data.worlds.new("uniform environment")
    scene.world.use_nodes = True
    scene.world.node_tree.nodes["Background"].inputs["Color"].default_value = (*spec["world_radiance"], 1)
    floor = quad("floor", data["floor"], material("floor", data["floor_reflectance"]))
    for wall in spec.get("walls", []):
        quad(wall["name"], wall["vertices"], material(wall["name"], wall["rgb"]))
    if "emitter" in spec:
        panel = spec["emitter"]
        quad("panel", panel["vertices"], material("panel", panel["rgb_radiance"], emission=True))
        if "height_m" in spec["occluder"]:
            load_lucy(spec["occluder"])
            camera = bpy.data.cameras.new("room camera")
            scene.camera = bpy.data.objects.new("room camera", camera)
            scene.collection.objects.link(scene.camera)
            scene.camera.location = (0, -3.6, 1.14)
            scene.camera.rotation_euler = (Vector((0, 0, 0.98)) - scene.camera.location).to_track_quat("-Z", "Y").to_euler()
            camera.lens = 42
            scene.render.resolution_x, scene.render.resolution_y = 640, 480
            scene.render.resolution_percentage = 100
        else:
            load_box(spec["occluder"])
    bpy.ops.object.select_all(action="DESELECT")
    floor.select_set(True)
    bpy.context.view_layer.objects.active = floor
    set_floor_uv(floor, (0, 0), 2)
    return floor


def bake_pixels(image, mode, full_coverage=True):
    result = bpy.ops.object.bake(type="DIFFUSE", pass_filter={mode}, margin=0, use_clear=True)
    if "FINISHED" not in result:
        raise RuntimeError(f"bake failed: {result}")
    rgba = list(image.pixels)
    if (any(not math.isfinite(x) for x in rgba) or max(rgba[3::4]) < 0.99
            or (full_coverage and min(rgba[3::4]) < 0.99)):
        raise ValueError("invalid or uncovered reference texel")
    return rgba


def measure(floor, spec):
    image = bpy.data.images.new("linear bake", SIZE, SIZE, float_buffer=True, is_data=True)
    nodes = floor.active_material.node_tree.nodes
    target = nodes.new("ShaderNodeTexImage")
    target.image = image
    nodes.active = target
    probes = {}
    for name, xy in spec["floor_probes_xy"].items():
        set_floor_uv(floor, xy, PATCH_METRES)
        probes[name] = {}
        for mode in ("DIRECT", "INDIRECT"):
            values = []
            for seed in SEEDS:
                bpy.context.scene.cycles.seed = seed
                rgba = bake_pixels(image, mode)
                values.append([statistics.mean(rgba[channel::4]) for channel in range(3)])
            mean = [statistics.mean(channel) for channel in zip(*values)]
            for value in values:
                for actual, expected in zip(value, mean):
                    if abs(actual - expected) > ABS_TOL + REL_TOL * abs(expected):
                        raise ValueError(f"seed disagreement: {name} {mode} {values}")
            probes[name][mode.lower()] = {"mean": mean, "per_seed": values}
    return probes


def validate(scenes, world):
    for mode, expected in [("direct", world), ("indirect", (0, 0, 0))]:
        for rgb in scenes["uniform-plane"]["centre"][mode]["per_seed"]:
            if any(abs(a - b) > ABS_TOL + REL_TOL * abs(b) for a, b in zip(rgb, expected)):
                raise ValueError(f"plane {mode}: {rgb} vs {expected}")
    room = scenes.get("diffuse-room") or scenes["lucy-room"]
    for i in range(len(SEEDS)):
        left = room["left"]["indirect"]["per_seed"][i]
        right = room["right"]["indirect"]["per_seed"][i]
        if not (left[0] > left[1] and right[1] > right[0]):
            raise ValueError("missing red/green bleeding")
        if ("shadow" in room and (max(room["shadow"]["direct"]["per_seed"][i]) > ABS_TOL
                or min(room["shadow"]["indirect"]["per_seed"][i]) < ABS_TOL)
                or min(room["front"]["direct"]["per_seed"][i]) < ABS_TOL):
            raise ValueError("unexpected lighting in shadow or exposed patch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--samples", type=int, default=SAMPLES)
    parser.add_argument("--compare", type=Path, help="compare means with saved reference JSON")
    parser.add_argument("--room", choices=["lucy", "box"], default="lucy")
    parser.add_argument("--pages", action="store_true", help="write full reference maps alongside patch values")
    parser.add_argument("--m0", action="store_true", help="also bake full floors and compare the existing CPU baker")
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    if args.m0 and not args.compare:
        args.compare = fixture_dir(args.room) / "reference.json"
    if bpy.app.version != (4, 2, 0):
        raise ValueError("reference requires bpy 4.2.0")
    args.output.mkdir(parents=True, exist_ok=True)
    path = fixture_dir(args.room) / "scenes.json"
    data = json.loads(path.read_bytes())
    scenes = {}
    legacy_scenes = {}
    surface_uv_hash = None
    for name, spec in data["scenes"].items():
        floor = setup(data, spec, args.samples)
        if name == "lucy-room":
            from m0_baseline import lucy_uv
            import numpy as np
            surface_uv_hash = hashlib.sha256(np.asarray(lucy_uv(bpy.data.objects["Lucy"].data), dtype="<f4").tobytes()).hexdigest()
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=str((args.output / (name + ".blend")).resolve()))
        scenes[name] = measure(floor, spec)
        if args.pages or args.m0:
            import m0_baseline

            if args.m0:
                legacy_scenes[name] = m0_baseline.export_scene(spec, SIZE, PATCH_METRES)
            set_floor_uv(floor, (0, 0), 2)
            m0_baseline.bake_floor(floor, args.output / f"{name}-indirect.exr", spec,
                                   scenes[name], SEEDS, bake_pixels)
            if name == "lucy-room":
                lucy = bpy.data.objects["Lucy"]
                bpy.ops.object.select_all(action="DESELECT")
                lucy.select_set(True)
                bpy.context.view_layer.objects.active = lucy
                m0_baseline.bake_page(lucy, args.output / "lucy-surface-indirect.exr",
                                      128, SEEDS, bake_pixels, full_coverage=False)
                scene = bpy.context.scene
                scene.render.image_settings.file_format = "PNG"
                scene.render.image_settings.color_depth = "8"
                scene.render.filepath = str((args.output / "lucy-room.png").resolve())
                # Presentation only; every numerical reference was baked above.
                scene.cycles.samples = 256
                scene.cycles.use_denoising = True
                scene.view_settings.exposure = 1
                bpy.ops.render.render(write_still=True)
    validate(scenes, data["scenes"]["uniform-plane"]["world_radiance"])
    result = {"blender": bpy.app.version_string, "build": bpy.app.build_hash.decode(),
              "device": "Cycles CPU", "scene_sha256": hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest(),
              "seeds": SEEDS, "samples_per_texel": args.samples, "patch_metres": PATCH_METRES,
              "patch_texels_per_axis": SIZE, "max_bounces": 8, "diffuse_bounces": 8,
              "absolute_tolerance": ABS_TOL, "relative_tolerance": REL_TOL,
              "signal": "linear RGB E/pi, receiver albedo excluded", "scenes": scenes}
    if surface_uv_hash:
        result["lucy_surface_uv_sha256"] = surface_uv_hash
    if args.compare:
        reference = json.loads(args.compare.read_bytes())
        if reference["scene_sha256"] != result["scene_sha256"] or reference.get("lucy_surface_uv_sha256") != surface_uv_hash:
            raise ValueError("reference uses a different scene")
        for case, probes in scenes.items():
            for name, modes in probes.items():
                for mode, measurement in modes.items():
                    expected = reference["scenes"][case][name][mode]["mean"]
                    for actual, baseline in zip(measurement["mean"], expected, strict=True):
                        if abs(actual - baseline) > ABS_TOL + REL_TOL * abs(baseline):
                            raise ValueError(f"reference mismatch: {case} {name} {mode}")
    (args.output / "reference.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    if args.m0:
        m0_baseline.compare_legacy(legacy_scenes, result, args.output)
    print("Validated all patches and saved reference.json", flush=True)


if __name__ == "__main__":
    # The pinned Windows bpy wheel can hang during native shutdown after a
    # Cycles bake. This standalone worker has closed its output files in main.
    if sys.platform == "win32" and bpy.app.version == (4, 2, 0):
        try:
            main()
        except Exception:
            traceback.print_exc()
            sys.stderr.flush()
            os._exit(1)
        os._exit(0)
    main()
