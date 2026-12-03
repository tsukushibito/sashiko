"""Render an independent foreground reference using the package camera, sun and lighting sky.

Run with the Blender 4.2 bpy Python. Outputs are scene-linear, premultiplied RGBA.
"""

import argparse
import json
import math
import os
from pathlib import Path
import sys

import bpy
from mathutils import Vector
import numpy as np


def blender_vector(xyz):
    return Vector((xyz[0], -xyz[2], xyz[1]))


def configure_world(scene, package, manifest):
    world = bpy.data.worlds.new("Cooked lighting sky")
    scene.world = world
    world.use_nodes = True
    tree = world.node_tree
    background = tree.nodes.get("Background")
    env = manifest.get("environment")
    if env is None:
        background.inputs["Color"].default_value = [*manifest["settings"]["sky_color"], 1]
        background.inputs["Strength"].default_value = 1
        return
    record = env["maps"][1]
    height, width = record["height"], record["width"]
    pixels = (
        np.fromfile(package / "objects" / record["data"]["hash"], "<f2", count=height * width * 4)
        .reshape(height, width, 4)
        .astype("f")
    )
    # Blender's Z-up lat-long U is 0.5-atan2(y,x)/tau. The glTF conversion
    # maps this to the renderer's 0.5+atan2(z,x)/tau. bpy image row zero is south.
    shift = env["yaw_radians"] * width / math.tau
    integer = math.floor(shift)
    f = shift - integer
    pixels = (1 - f) * np.roll(pixels, -integer, axis=1) + f * np.roll(pixels, -integer - 1, axis=1)
    image = bpy.data.images.new("Package HDR radiance", width, height, float_buffer=True)
    image.colorspace_settings.name = "Non-Color"
    image.pixels.foreach_set(np.ascontiguousarray(pixels[::-1]).ravel())
    tex = tree.nodes.new("ShaderNodeTexEnvironment")
    tex.image = image
    tree.links.new(tex.outputs["Color"], background.inputs["Color"])
    background.inputs["Strength"].default_value = env["nits_per_unit"]


def render(args):
    manifest = json.loads((args.package / "scene.json").read_bytes())
    settings = manifest["settings"]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(args.gltf.resolve()))
    scene = bpy.context.scene
    for obj in list(scene.objects):
        if obj.type in {"CAMERA", "LIGHT"}:
            bpy.data.objects.remove(obj, do_unlink=True)
    configure_world(scene, args.package, manifest)
    if settings["sun_lux"]:
        tint = np.array(settings["sun_color"])
        rgb = tint * settings["sun_lux"] / (tint @ [0.2126, 0.7152, 0.0722])
        sun = bpy.data.lights.new("Solar illuminance", "SUN")
        sun.energy = rgb.max()
        sun.color = rgb / rgb.max()
        sun.angle = 0
        obj = bpy.data.objects.new("Sun", sun)
        scene.collection.objects.link(obj)
        obj.rotation_euler = (-blender_vector(settings["sun_direction"])).to_track_quat("-Z", "Y").to_euler()
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = args.samples
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 8
    scene.cycles.diffuse_bounces = 8
    scene.cycles.glossy_bounces = 8
    scene.cycles.transparent_max_bounces = 16
    scene.cycles.sample_clamp_direct = 0
    scene.cycles.sample_clamp_indirect = 0
    scene.render.threads_mode = "FIXED"
    scene.render.threads = args.threads
    scene.render.resolution_x, scene.render.resolution_y = 512, 288
    scene.render.resolution_percentage = 100
    scene.render.use_persistent_data = True
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    scene.render.image_settings.color_mode = "RGBA"
    camera = bpy.data.cameras.new("Package camera")
    obj = bpy.data.objects.new("Camera", camera)
    scene.collection.objects.link(obj)
    scene.camera = obj
    camera.sensor_fit = "VERTICAL"
    camera.sensor_height = 24
    camera.clip_start, camera.clip_end = 0.02, 1500
    args.output.mkdir(parents=True, exist_ok=True)
    for name in args.views or settings["views"]:
        view = settings["views"][name]
        if view["mirror_x"] or view["up"] != [0, 1, 0]:
            raise ValueError("unsupported reference camera")
        obj.location = blender_vector(view["position"])
        obj.rotation_euler = blender_vector(view["forward"]).to_track_quat("-Z", "Y").to_euler()
        camera.lens = 12 / math.tan(math.radians(view["vertical_fov_degrees"] / 2))
        for seed in (17, 41):
            scene.cycles.seed = seed
            scene.render.filepath = str((args.output / f"{name}-{seed}.exr").resolve())
            bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gltf", type=Path)
    parser.add_argument("package", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("views", nargs="*")
    parser.add_argument("--samples", type=int, default=128)
    parser.add_argument("--threads", type=int, default=12)
    render(parser.parse_args())
    sys.stdout.flush()
    if sys.platform == "win32":
        os._exit(0)
