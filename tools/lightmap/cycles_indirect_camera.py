"""Render the Lucy comparison camera with only reflected diffuse indirect light."""
import argparse
import json
import os
import sys
from pathlib import Path

import bpy

from cycles_reference import SAMPLES, SEEDS, fixture_dir, setup


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("png", type=Path)
    args = parser.parse_args()
    if bpy.app.version != (4, 2, 0):
        raise ValueError("reference requires Blender 4.2.0")
    data = json.loads((fixture_dir("lucy") / "scenes.json").read_bytes())
    setup(data, data["scenes"]["lucy-room"], SAMPLES)
    scene = bpy.context.scene
    scene.cycles.seed = SEEDS[0]
    layer = bpy.context.view_layer
    layer.use_pass_diffuse_indirect = True
    layer.use_pass_diffuse_color = True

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

    # Match the linear x2 exposure and sRGB transfer used by budget_compare.camera_images.
    scene.display_settings.display_device = "sRGB"
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure = 1
    scene.view_settings.gamma = 1
    scene.render.dither_intensity = 0
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.image_settings.color_depth = "8"
    args.png.parent.mkdir(exist_ok=True, parents=True)
    scene.render.filepath = str(args.png.resolve())
    if "FINISHED" not in bpy.ops.render.render(write_still=True):
        raise RuntimeError("Cycles did not finish the indirect camera render")


if __name__ == "__main__":
    main()
    if sys.platform == "win32":
        os._exit(0)  # Avoid the pinned bpy wheel's shutdown hang after rendering.
