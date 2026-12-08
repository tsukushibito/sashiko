"""Sample incident radiance at the selected probe positions and test segment visibility."""

import math
import os
from pathlib import Path
import sys

import bpy
from mathutils import Quaternion, Vector
from mathutils.bvhtree import BVHTree
import numpy as np

from cycles_gallery import point, setup


def visibility(fixture, work, inputs):
    triangles = np.fromfile(fixture / "tri.bin", "<f4").reshape(-1, 3)
    faces = np.arange(len(triangles)).reshape(-1, 3)
    tree = BVHTree.FromPolygons(triangles.tolist(), faces.tolist(), all_triangles=True)
    ids, slots = inputs["ids"], inputs["slots"]
    positions = dict(zip(slots, inputs["positions"]))
    surface, biased = inputs["surface"], inputs["biased"]
    lift = biased - surface
    front = surface + .0002 * lift / np.maximum(np.linalg.norm(lift, axis=1, keepdims=True), 1e-10)
    eye = np.asarray((-8.5, 2.1, -4.))
    nearest = [tree.find_nearest(Vector(p))[3] for p in surface]
    first_hit_error = []
    for p in surface:
        ray = p - eye
        length = np.linalg.norm(ray)
        hit, _, _, distance = tree.ray_cast(Vector(eye), Vector(ray / length))
        first_hit_error.append(distance - length if hit is not None else np.nan)
    np.savez(work / "geometry-check.npz", nearest=nearest, first_hit_error=first_hit_error)
    result = {}
    for name, receiver in (("front", front), ("biased", biased)):
        blocked = np.zeros_like(ids, bool)
        for y, i in zip(*np.where(ids >= 0)):
            origin = positions[ids[y, i]]
            ray = receiver[y] - origin
            length = np.linalg.norm(ray)
            if length > .0002:
                hit, _, _, _ = tree.ray_cast(Vector(origin), Vector(ray / length), length - .00005)
                blocked[y, i] = hit is not None
        result[name] = blocked
    np.savez(work / "visibility.npz", **result)


def directions():
    v, u = np.indices((6, 6))
    x, y = ((u.ravel() + .5) / 3 - 1), ((v.ravel() + .5) / 3 - 1)
    z = 1 - abs(x) - abs(y)
    folded = z < 0
    xx = np.where(folded, (1 - abs(y)) * np.sign(x), x)
    yy = np.where(folded, (1 - abs(x)) * np.sign(y), y)
    n = np.stack((xx, yy, z), axis=1)
    return n / np.linalg.norm(n, axis=1, keepdims=True)


def cube_quadrature(size, rotation, normals=None):
    y, x = np.indices((size, size))
    u, v = (2 * (x + .5) / size - 1), (2 * (y + .5) / size - 1)
    camera = np.stack((u, v, -np.ones_like(u)), axis=-1).reshape(-1, 3)
    camera /= np.linalg.norm(camera, axis=1, keepdims=True)
    world = camera @ np.array(rotation.to_matrix()).T
    # Blender image.pixels starts at the bottom left. Convert Blender Z-up to fixture Y-up.
    rays = world[:, [0, 2, 1]].copy()
    rays[:, 2] *= -1
    def area(a, b):
        return np.arctan2(a * b, np.sqrt(1 + a*a + b*b))
    h = 1 / size
    solid = (area(u+h, v+h) - area(u-h, v+h) - area(u+h, v-h) + area(u-h, v-h)).ravel()
    if normals is None:
        normals = directions()
    return np.maximum(normals @ rays.T, 0) * solid


def main():
    gltf, fixture, work = map(Path, sys.argv[1:])
    inputs = np.load(work / "inputs.npz")
    visibility(fixture, work, inputs)
    scene, sun = setup(gltf, fixture)
    sun.energy = 10
    scene.render.use_persistent_data = True
    scene.render.filter_size = .01
    scene.cycles.pixel_filter_type = "BOX"
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    cam = scene.camera
    cam.data.clip_start, cam.data.clip_end = .0001, 500.
    cam.data.sensor_fit = "HORIZONTAL"
    cam.data.lens = cam.data.sensor_width / 2
    cam.rotation_mode = "QUATERNION"
    path = work / "face.exr"
    scene.render.filepath = str(path)
    for seed, size, samples in ((1, 64, 128), (2, 96, 256)):
        scene.render.resolution_x = scene.render.resolution_y = size
        scene.cycles.seed, scene.cycles.samples = seed, samples
        twist = Quaternion(Vector((1, 2, 3)).normalized(), 0 if seed == 1 else .49)
        faces = [twist @ Vector(axis).to_track_quat("-Z", "Y")
                 for axis in (*np.eye(3), *-np.eye(3))]
        weights = [cube_quadrature(size, face) for face in faces]
        np.testing.assert_allclose(np.sum([w.sum(1) for w in weights], axis=0), math.pi, rtol=.001)
        tiles = []
        for slot, pos in zip(inputs["slots"], inputs["positions"]):
            cam.location = point(pos)
            tile = np.zeros((36, 3))
            for face, weight in zip(faces, weights):
                cam.rotation_quaternion = face
                if "FINISHED" not in bpy.ops.render.render(write_still=True):
                    raise RuntimeError("probe render failed")
                image = bpy.data.images.load(str(path), check_existing=False)
                pixels = np.empty(size * size * 4, "f4")
                image.pixels.foreach_get(pixels)
                bpy.data.images.remove(image)
                path.unlink()
                tile += weight @ pixels.reshape(-1, 4)[:, :3]
            # DDGI's linear atlas stores E/(2*pi); the receiver restores the factor two.
            tiles.append(tile / (2 * math.pi))
            print("Integrated", int(slot), seed, flush=True)
        values = np.asarray(tiles)
        assert np.isfinite(values).all() and values.min() >= 0 and values.max() > 0
        np.save(work / f"tiles-{seed}.npy", values)


if __name__ == "__main__":
    main()
    sys.stdout.flush()
    os._exit(0)
