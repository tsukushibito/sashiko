"""Prepare matched Sponza geometry and render linear diffuse indirect with bpy 4.2."""

import argparse
import hashlib
import json
import os
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix
from mathutils.bvhtree import BVHTree

ROOT = Path(__file__).resolve().parents[3]
WIDTH, HEIGHT = 144, 111
ALBEDO = 0.6
PANEL_X = (-4.739024, 2.899622)
RADIANCE = [16.0] * 3
CAPTURES = (119, 134, 149, 164, 179, 299, 539)


def unit(vector):
    return vector / np.linalg.norm(vector)


def geometry(path):
    gltf = json.loads(path.read_bytes())
    raw = (path.parent / gltf["buffers"][0]["uri"]).read_bytes()
    if (
        hashlib.sha256(raw).hexdigest()
        != "fdbdbfb6a76edeb6626f28a1401bc1536bb1c864131a64e90fbc3df2d2d191bd"
    ):
        raise ValueError("Unexpected Sponza mesh revision")
    (node,) = gltf["nodes"]
    if set(node) != {"scale", "mesh"} or not np.allclose(node["scale"], 0.008):
        raise ValueError("Expected the pinned Khronos Sponza node and scale")

    def values(index, columns):
        a = gltf["accessors"][index]
        v = gltf["bufferViews"][a["bufferView"]]
        dtype = {5123: "<u2", 5125: "<u4", 5126: "<f4"}[a["componentType"]]
        stride = v.get("byteStride", columns * np.dtype(dtype).itemsize)
        start = a.get("byteOffset", 0) + v.get("byteOffset", 0)
        return np.ndarray(
            (a["count"], columns), dtype, raw, start, (stride, np.dtype(dtype).itemsize)
        )

    triangles = []
    for primitive in gltf["meshes"][node["mesh"]]["primitives"]:
        if (
            gltf["materials"][primitive["material"]].get("alphaMode", "OPAQUE")
            != "OPAQUE"
        ):
            continue
        positions = values(primitive["attributes"]["POSITION"], 3)
        indices = values(primitive["indices"], 1).reshape(-1, 3)
        triangles.append(positions[indices] * node["scale"][0])
    t = np.concatenate(triangles)
    n = np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0])
    lengths = np.linalg.norm(n, axis=1)
    keep = lengths > 1e-10
    return t[keep], n[keep] / lengths[keep, None], hashlib.sha256(raw).hexdigest()


def surface(name, points, faces, material):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], faces)
    mesh.materials.append(material)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def material(name, node_type, color):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nodes = mat.node_tree.nodes
    shader = nodes.new(node_type)
    shader.inputs["Color"].default_value = (*color, 1)
    mat.node_tree.links.new(
        shader.outputs[0], nodes.get("Material Output").inputs["Surface"]
    )
    return mat, shader


def prepare(source, out, spp):
    if bpy.app.version[:2] != (4, 2):
        raise ValueError("Expected Blender 4.2")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    triangles, normals, source_hash = geometry(source)
    triangles.astype("<f4").tofile(out / "triangles.bin")
    world = np.zeros((len(normals), 2, 4), "<f4")
    world[:, 0, :3], world[:, 1, :3] = normals, ALBEDO
    world.tofile(out / "world.bin")
    positions, inverse = np.unique(
        triangles.reshape(-1, 3), axis=0, return_inverse=True
    )
    faces = inverse.reshape(-1, 3).tolist()
    verts = positions.tolist()
    bvh = BVHTree.FromPolygons(verts, faces, all_triangles=True)
    surface(
        "Sponza",
        verts,
        faces,
        material("diffuse", "ShaderNodeBsdfDiffuse", [ALBEDO] * 3)[0],
    )
    emitters = []
    for i, x in enumerate(PANEL_X):
        mat, emission = material(
            f"panel-{i}", "ShaderNodeEmission", [v / 18 for v in RADIANCE]
        )
        emission.inputs["Strength"].default_value = 18
        emitters.append(emission)
        surface(
            f"panel-{i}",
            [
                (x + a, 10.431109, -0.559192 + b)
                for a, b in [(-2.5, -0.5), (2.5, -0.5), (2.5, 0.5), (-2.5, 0.5)]
            ],
            [(0, 1, 2, 3)],
            mat,
        )
    scene.render.engine = "CYCLES"
    scene.cycles.samples = spp
    scene.cycles.use_adaptive_sampling = scene.cycles.use_denoising = False
    scene.cycles.max_bounces = scene.cycles.diffuse_bounces = 8
    scene.cycles.pixel_filter_type = "BOX"
    scene.cycles.filter_width = 0.01
    scene.render.threads_mode = "FIXED"
    scene.render.threads = 12
    scene.render.resolution_x, scene.render.resolution_y = WIDTH, HEIGHT
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    scene.render.film_transparent = False
    scene.world = bpy.data.worlds.new("black")
    scene.world.color = (0, 0, 0)
    camera = bpy.data.cameras.new("pinhole")
    camera.sensor_fit = "VERTICAL"
    cam = bpy.data.objects.new("camera", camera)
    scene.collection.objects.link(cam)
    scene.camera = cam
    bpy.context.view_layer.use_pass_diffuse_indirect = True
    scene.use_nodes = True
    tree = scene.node_tree
    tree.nodes.clear()
    passes = tree.nodes.new("CompositorNodeRLayers")
    tree.links.new(
        passes.outputs["DiffInd"],
        tree.nodes.new("CompositorNodeComposite").inputs["Image"],
    )
    views = json.loads(
        (ROOT / "verification/scenes/renderer/assets/sponza/conditions.json").read_bytes()
    )["views"]
    a, b = views
    fov = np.deg2rad(a["vertical_fov_degrees"])
    camera.lens = 0.5 * camera.sensor_height / np.tan(fov / 2)
    y, x = np.mgrid[:HEIGHT, :WIDTH]
    sx = (2 * (x + 0.5) - WIDTH) / HEIGHT * np.tan(fov / 2)
    sy = (HEIGHT - 2 * (y + 0.5)) / HEIGHT * np.tan(fov / 2)

    def pose(t):
        def lerp(key):
            return (1 - t) * np.array(a[key]) + t * np.array(b[key])

        pos = lerp("position")
        forward = unit(lerp("target") - pos)
        right = unit(np.cross(forward, [0, 1, 0]))
        up = np.cross(right, forward)
        return pos, forward, right, up

    records, matrices = [], []
    for t in (0, 0.25, 0.5, 0.75, 1):
        pos, forward, right, up = pose(t)
        rays = forward + sx[..., None] * right + sy[..., None] * up
        pixels = np.zeros((HEIGHT, WIDTH, 2, 4), "<f4")
        for (iy, ix), direction in zip(np.ndindex(HEIGHT, WIDTH), rays.reshape(-1, 3)):
            hit, _, face, distance = bvh.ray_cast(pos, direction)
            if hit is None or np.dot(normals[face], direction) >= 0:
                continue
            # The matching Cycles frame sees the emitting rectangles themselves.
            if abs(direction[1]) > 1e-6:
                k = (10.431109 - pos[1]) / direction[1]
                p = pos + k * direction
                if (
                    0 < k * np.linalg.norm(direction) < distance
                    and abs(p[2] + 0.559192) < 0.5
                    and any(abs(p[0] - cx) < 2.5 for cx in PANEL_X)
                ):
                    continue
            pixels[iy, ix, 0, :3], pixels[iy, ix, 1, :3] = hit, normals[face]
        records.append(pixels)
        transform = np.eye(4)
        transform[:3, :3] = np.stack((right, up, -forward), axis=1)
        transform[:3, 3] = pos
        matrices.append(transform)
    data = np.concatenate([r.reshape(-1, 2, 4) for r in records])
    np.pad(data, ((0, -len(data) % 64), (0, 0), (0, 0))).tofile(out / "receivers.bin")
    timeline = []
    for frame in range(1500):
        t = np.clip((frame - 119) / 60, 0, 1)
        timeline.append([*pose(t)[0], float(frame < 300)])
    np.savetxt(out / "route.txt", timeline, fmt="%.9g")
    fixture = dict(
        width=WIDTH,
        height=HEIGHT,
        triangles=len(triangles),
        samples=spp,
        gltf_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
        bin_sha256=source_hash,
        blender=bpy.app.version_string,
        albedo=ALBEDO,
        radiance=RADIANCE,
        panel_x=PANEL_X,
        views=views,
        captures=CAPTURES,
    )
    (out / "fixture.json").write_text(json.dumps(fixture, indent=2))
    # Independent reference of stationary transport for every captured pose.
    for view, enabled in [
        (0, True),
        (4, True),
        (4, False),
        (1, True),
        (2, True),
        (3, True),
    ]:
        cam.matrix_world = Matrix(matrices[view].tolist())
        emitters[0].inputs["Strength"].default_value = 18 if enabled else 0
        images = []
        for seed in (17, 41):
            scene.cycles.seed = seed
            scene.render.filepath = str(
                out / f"reference-{view}-{int(enabled)}-{seed}.exr"
            )
            bpy.ops.render.render(write_still=True)
            image = bpy.data.images.load(scene.render.filepath, check_existing=False)
            raw = np.empty(WIDTH * HEIGHT * 4, np.float32)
            image.pixels.foreach_get(raw)
            images.append(raw.reshape(HEIGHT, WIDTH, 4)[::-1, :, :3].copy())
            bpy.data.images.remove(image)
        np.save(out / f"reference-{view}-{int(enabled)}.npy", np.mean(images, axis=0))
        np.save(
            out / f"reference-{view}-{int(enabled)}-delta.npy",
            (images[0] - images[1]) / 2,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--spp", type=int, default=1024)
    args = parser.parse_args()
    if args.spp <= 0:
        parser.error("samples must be positive")
    args.output.mkdir(parents=True, exist_ok=True)
    prepare(args.source, args.output.resolve(), args.spp)
    sys.stdout.flush()
    os._exit(0)  # bpy 4.2 wheel may hang during interpreter shutdown.
