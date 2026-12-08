"""Render the gallery's material-weighted diffuse indirect pass with bpy 4.2.0."""

import argparse
import json
import math
import os
from pathlib import Path
import sys

import bpy
from mathutils import Vector


def point(v):
    return Vector((v[0], -v[2], v[1]))


def setup(gltf, fixture):
    if bpy.app.version != (4, 2, 0):
        raise ValueError("expected bpy 4.2.0")
    settings = json.loads((fixture / "scene/scene.json").read_bytes())["settings"]
    view = settings["views"]["gallery"]
    assert settings["sky_color"] == [0, 0, 0] and settings["sun_lux"] == 10
    assert settings["sun_color"] == [1, 1, 1] and not view["mirror_x"]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(gltf))
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.use_adaptive_sampling = scene.cycles.use_denoising = False
    scene.cycles.max_bounces, scene.cycles.diffuse_bounces = 12, 8
    scene.render.resolution_x, scene.render.resolution_y = 576, 444
    scene.render.resolution_percentage = 100
    scene.render.threads_mode, scene.render.threads = "FIXED", 12
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "OPTIX"
    prefs.get_devices()
    for dev in prefs.devices:
        dev.use = dev.type == "OPTIX"
    if any(dev.use for dev in prefs.devices):
        scene.cycles.device = "GPU"
    print("Cycles device", scene.cycles.device, flush=True)
    scene.world = bpy.data.worlds.new("Black exterior")
    scene.world.color = (0, 0, 0)
    sun = bpy.data.lights.new("Sun", "SUN")
    sun.angle = math.radians(.53)
    lamp = bpy.data.objects.new("Sun", sun)
    scene.collection.objects.link(lamp)
    lamp.rotation_euler = (-point(settings["sun_direction"])).to_track_quat("-Z", "Y").to_euler()
    cam = bpy.data.cameras.new("Gallery")
    cam.sensor_fit = "VERTICAL"
    cam.lens = .5 * cam.sensor_height / math.tan(math.radians(view["vertical_fov_degrees"]) / 2)
    scene.camera = bpy.data.objects.new("Gallery", cam)
    scene.collection.objects.link(scene.camera)
    scene.camera.location = point(view["position"])
    scene.camera.rotation_euler = point(view["forward"]).to_track_quat("-Z", "Y").to_euler()
    return scene, sun


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("gltf", type=Path)
    p.add_argument("fixture", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    scene, sun = setup(args.gltf, args.fixture)

    layer = bpy.context.view_layer
    layer.use_pass_diffuse_indirect = layer.use_pass_diffuse_color = True
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    passes = tree.nodes.new("CompositorNodeRLayers")
    multiply = tree.nodes.new("CompositorNodeMixRGB")
    multiply.blend_type = "MULTIPLY"
    multiply.inputs[0].default_value = 1
    tree.links.new(passes.outputs["DiffInd"], multiply.inputs[1])
    tree.links.new(passes.outputs["DiffCol"], multiply.inputs[2])
    tree.links.new(multiply.outputs[0], tree.nodes.new("CompositorNodeComposite").inputs["Image"])
    combined = tree.nodes.new("CompositorNodeOutputFile")
    combined.base_path = str(args.output)
    combined.format.file_format = scene.render.image_settings.file_format = "OPEN_EXR"
    combined.format.color_depth = scene.render.image_settings.color_depth = "32"
    tree.links.new(passes.outputs["Image"], combined.inputs[0])
    for label, seed, samples, energy in (("dark", 1, 64, 0), ("lit1", 1, 4096, 10), ("lit2", 2, 4096, 10)):
        scene.cycles.seed, scene.cycles.samples, sun.energy = seed, samples, energy
        scene.render.filepath = str(args.output / (label + ".exr"))
        combined.file_slots[0].path = label + "-combined-"
        if "FINISHED" not in bpy.ops.render.render(write_still=True):
            raise RuntimeError("Cycles render failed: " + label)
        print("Rendered", label, flush=True)


if __name__ == "__main__":
    main()
    sys.stdout.flush()
    os._exit(0)  # The Windows bpy wheel can hang during interpreter shutdown.
