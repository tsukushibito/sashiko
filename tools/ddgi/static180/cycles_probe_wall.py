"""Integrate geometry radiance along the same shading normals at the probe and wall."""

import json
import math
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import bpy
from mathutils import Quaternion, Vector
from mathutils.bvhtree import BVHTree
import numpy as np

from cycles_gallery import point, setup
from cycles_probe_oracle import cube_quadrature, directions


def front_points(fixture, data):
    vertices = np.fromfile(fixture / "tri.bin", "<f4").reshape(-1, 3)
    tree = BVHTree.FromPolygons(vertices.tolist(), np.arange(len(vertices)).reshape(-1, 3).tolist(), all_triangles=True)
    settings = json.loads((fixture / "scene/scene.json").read_bytes())["settings"]
    eye = np.array(settings["views"]["gallery"]["position"])
    front, blocked = [], []
    for surface in data["surface"]:
        direction = Vector(surface-eye).normalized()
        hit, normal, _, _ = tree.ray_cast(Vector(eye), direction)
        if hit is None or np.linalg.norm(np.array(hit)-surface) > .0002:
            raise ValueError("camera ray does not reproduce the receiver")
        if normal.dot(direction) > 0:
            normal.negate()
        p = np.array(hit+.0002*normal)
        ray = p-data["probe"]
        obstacle, _, _, _ = tree.ray_cast(Vector(data["probe"]), Vector(ray).normalized(), np.linalg.norm(ray)-.00005)
        front.append(p)
        blocked.append(obstacle is not None)
    return np.array(front), np.array(blocked)


def integrate(scene, cam, path, pos, rotations, weights):
    cam.location = point(pos)
    total = np.zeros((weights.shape[1], 3))
    for rotation, weight in zip(rotations, weights):
        if not np.any(weight):
            continue
        cam.rotation_quaternion = rotation
        if "FINISHED" not in bpy.ops.render.render(write_still=True):
            raise RuntimeError("Cycles cubemap render failed")
        image = bpy.data.images.load(str(path), check_existing=False)
        pixels = np.empty(weight.shape[1]*4, "f4")
        image.pixels.foreach_get(pixels)
        bpy.data.images.remove(image)
        path.unlink()
        total += weight @ pixels.reshape(-1, 4)[:, :3]
    return total / math.pi


def camera_control(gltf, fixture, out):
    # A small render border keeps the gallery projection, pixel coordinates and sample density.
    data = np.load(out / "inputs.npz")
    y, x = data["y"], data["x"]
    scene, sun = setup(gltf, fixture)
    sun.energy = 10
    w, h = scene.render.resolution_x, scene.render.resolution_y
    scene.render.use_border = True
    scene.render.use_crop_to_border = False
    scene.render.border_min_x, scene.render.border_max_x = (x.min()-4)/w, (x.max()+5)/w
    scene.render.border_min_y, scene.render.border_max_y = 1-(y.max()+5)/h, 1-(y.min()-4)/h
    layer = bpy.context.view_layer
    layer.use_pass_diffuse_indirect = layer.use_pass_diffuse_color = True
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    passes = tree.nodes.new("CompositorNodeRLayers")
    mul = tree.nodes.new("CompositorNodeMixRGB")
    mul.blend_type = "MULTIPLY"
    mul.inputs[0].default_value = 1
    tree.links.new(passes.outputs["DiffInd"], mul.inputs[1])
    tree.links.new(passes.outputs["DiffCol"], mul.inputs[2])
    tree.links.new(mul.outputs[0], tree.nodes.new("CompositorNodeComposite").inputs["Image"])
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    scene.cycles.samples = 4096
    with TemporaryDirectory(dir=out) as tmp:
        path = Path(tmp) / "wall.exr"
        scene.render.filepath = str(path)
        channels = tree.nodes.new("CompositorNodeOutputFile")
        channels.base_path = tmp
        channels.format.file_format, channels.format.color_depth = "OPEN_EXR", "32"
        channels.file_slots[0].path = "indirect-"
        channels.file_slots.new("color-")
        tree.links.new(passes.outputs["DiffInd"], channels.inputs[0])
        tree.links.new(passes.outputs["DiffCol"], channels.inputs[1])
        fields = {}
        for label in ("ordinary", "narrow"):
            if label == "narrow":
                scene.render.filter_size = .01
                scene.cycles.filter_width = .01
                # Use a narrow Gaussian to sample close to the pixel center.
                scene.cycles.pixel_filter_type = "GAUSSIAN"
            for seed in (1, 2):
                scene.cycles.seed = seed
                if "FINISHED" not in bpy.ops.render.render(write_still=True):
                    raise RuntimeError("camera control render failed")
                for prefix, exr in (("", path), ("indirect_", Path(tmp)/"indirect-0001.exr"),
                                    ("color_", Path(tmp)/"color-0001.exr")):
                    image = bpy.data.images.load(str(exr), check_existing=False)
                    assert tuple(image.size) == (w, h)
                    pixels = np.empty(w*h*4, "f4")
                    image.pixels.foreach_get(pixels)
                    bpy.data.images.remove(image)
                    exr.unlink()
                    fields[f"{prefix}{label}_{seed}"] = pixels.reshape(h, w, 4)[h-1-y, x, :3]
        np.savez(out / "camera-control.npz", **fields)


def main(gltf, fixture, out):
    data = np.load(out / "inputs.npz")
    front, blocked = front_points(fixture, data)
    scene, sun = setup(gltf, fixture)
    sun.energy = 10
    cam = scene.camera
    cam.data.clip_start, cam.data.clip_end = .00005, 500.
    cam.data.sensor_fit = "HORIZONTAL"
    cam.data.lens = cam.data.sensor_width / 2
    cam.rotation_mode = "QUATERNION"
    scene.render.use_persistent_data = True
    scene.render.filter_size = .01
    scene.cycles.pixel_filter_type = "BOX"
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    normals = np.vstack((data["normals"], directions()))
    # Choose the pixel nearest the median world position within each dominant normal group.
    axis = abs(data["normals"]).argmax(1)
    anchors = []
    for j in np.unique(axis):
        rows = np.flatnonzero(axis == j)
        distances = np.linalg.norm(front[rows]-np.median(front[rows], axis=0), axis=1)
        anchors.append(rows[distances.argmin()])
    fractions = np.array([.25, .5, .75, .9])
    with TemporaryDirectory(dir=out) as tmp:
        path = Path(tmp) / "face.exr"
        scene.render.filepath = str(path)
        for seed, size, samples, angle in ((1, 48, 96, 0.), (2, 72, 192, .49)):
            scene.render.resolution_x = scene.render.resolution_y = size
            scene.cycles.seed, scene.cycles.samples = seed, samples
            twist = Quaternion(Vector((1, 2, 3)).normalized(), angle)
            rotations = [twist @ Vector(axis).to_track_quat("-Z", "Y") for axis in (*np.eye(3), *-np.eye(3))]
            weights = np.stack([cube_quadrature(size, r, normals) for r in rotations])
            np.testing.assert_allclose(weights.sum(axis=(0, 2)), math.pi, rtol=.001)
            paths = [[integrate(scene, cam, path, data["probe"] + f*(front[i]-data["probe"]),
                                rotations, weights[:, i:i+1])[0] for f in fractions] for i in anchors]
            np.savez(out / f"path-{seed}.npz", rows=anchors, fractions=fractions, light=paths)
            probe = integrate(scene, cam, path, data["probe"], rotations, weights)
            wall = []
            for i, pos in enumerate(front):
                wall.append(integrate(scene, cam, path, pos, rotations, weights[:, i:i+1])[0])
                if (i+1) % 25 == 0:
                    print(f"seed {seed}: {i+1}/{len(front)} wall points", flush=True)
            values = np.vstack((probe, wall))
            if not np.isfinite(values).all() or values.min() < 0:
                raise ValueError("invalid hemisphere integral")
            np.savez(out / f"cycles-{seed}.npz", probe=probe[:len(front)], tile=probe[len(front):]/2,
                     wall=np.array(wall), front=front, blocked=blocked, size=size, samples=samples)


if __name__ == "__main__":
    args = list(map(Path, sys.argv[1:]))
    main(*args)
    camera_control(*args)
    sys.stdout.flush()
    os._exit(0)
