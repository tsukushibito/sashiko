"""M0 measurements for the diffuse Cycles fixtures in cycles_reference.py."""

import bpy
import numpy as np


FLOOR_SIZE = 64


def lucy_uv(mesh):
    mesh.calc_loop_triangles()
    uv = mesh.uv_layers.active.data
    return [list(uv[i].uv) for t in mesh.loop_triangles for i in t.loops]


def bake_page(obj, path, size, seeds, bake_pixels, full_coverage):
    scene = bpy.context.scene
    image = bpy.data.images.new(path.stem, size, size, float_buffer=True, is_data=True)
    nodes = obj.active_material.node_tree.nodes
    target = nodes.new("ShaderNodeTexImage")
    target.image = image
    nodes.active = target
    sums = np.zeros((size, size, 4), dtype=np.float64)
    for seed in seeds:
        scene.cycles.seed = seed
        sums += np.reshape(bake_pixels(image, "INDIRECT", full_coverage), sums.shape)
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
    bpy.data.images.remove(stored)
    return actual


def bake_floor(floor, path, spec, patches, seeds, bake_pixels):
    actual = bake_page(floor, path, FLOOR_SIZE, seeds, bake_pixels, full_coverage=True)
    # Blender image pixels start at the lower left. The floor spans [-1,1] m.
    for name, xy in spec["floor_probes_xy"].items():
        u, v = ((np.array(xy) + 1) * FLOOR_SIZE / 2).astype(int)
        np.testing.assert_allclose(actual[v, u, :3], patches[name]["indirect"]["mean"],
                                   atol=0.006, rtol=0.05, err_msg=f"{path.name} {name}")
