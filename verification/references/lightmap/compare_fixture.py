"""Export shared transport geometry and input UVs for the external lightmappers."""
import json
import os
import sys
from pathlib import Path

import numpy as np

from cycles_reference import fixture_dir, setup
from m0_baseline import lucy_uv
import bpy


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
            raise ValueError(f"unsupported fixture material on {obj.name}: {shader.type}")
        vertices = [y_up(obj.matrix_world @ vertex.co) for vertex in mesh.vertices]
        meshes.append({"triangles": [[vertices[i] for i in t.vertices] for t in mesh.loop_triangles],
                       "diffuse": diffuse, "emission": emission})
        if obj.name == "Lucy":
            meshes[-1]["bake_uv"] = lucy_uv(mesh)
    offsets = [((i + 0.5) / patch_size - 0.5) * patch_metres for i in range(patch_size)]
    patches = {name: [y_up((x + dx, y + dy, 0)) for dy in offsets for dx in offsets]
               for name, (x, y) in spec["floor_probes_xy"].items()}
    return {"meshes": meshes, "sky": spec["world_radiance"], "patches": patches}


def charts(scene):
    result = []
    for mesh_index, mesh in enumerate(scene["meshes"]):
        if "bake_uv" in mesh:
            # Keep Lucy as one mesh. Face normals and loop UVs are in the
            # same triangle order as the exact Blender transport geometry.
            triangles = np.asarray(mesh["triangles"])
            crosses = np.cross(triangles[:, 1]-triangles[:, 0], triangles[:, 2]-triangles[:, 0])
            areas = np.linalg.norm(crosses, axis=1)
            if np.any(areas <= 0):
                raise ValueError("degenerate Lucy triangle")
            uv = np.array(mesh["bake_uv"]).reshape(-1, 3, 2)
            uv_area = np.abs(np.cross(uv[:, 1]-uv[:, 0], uv[:, 2]-uv[:, 0])).sum()
            side = np.sqrt(areas.sum()/uv_area)
            result.append(dict(name="Lucy", vertices=triangles.reshape(-1, 3).tolist(),
                               normals=np.repeat(crosses/areas[:, None], 3, axis=0).tolist(),
                               uv=mesh["bake_uv"], extent=[side, side],
                               diffuse=mesh["diffuse"], emission=mesh["emission"]))
            continue
        by_normal = {}
        for triangle in np.asarray(mesh["triangles"]):
            normal = np.cross(triangle[1] - triangle[0], triangle[2] - triangle[0])
            normal /= np.linalg.norm(normal)
            by_normal.setdefault(tuple(normal.round(5)), []).extend(triangle.tolist())
        for normal, vertices in by_normal.items():
            points = np.array(vertices)
            axes = list(np.flatnonzero(np.abs(normal) < 0.001))
            if len(axes) != 2:
                raise ValueError("fixture expects axis-aligned charts")
            coords = points[:, axes].copy()
            if 2 in axes:
                coords[:, axes.index(2)] *= -1  # floor U = X, V = -Z
            extent = np.ptp(coords, axis=0)
            uv = (coords - coords.min(axis=0)) / extent
            is_floor = normal == (0, 1, 0) and np.max(abs(points[:, 1])) < 1e-6
            result.append(dict(name="floor" if is_floor else f"mesh{mesh_index}_{len(result)}",
                               vertices=vertices, normal=normal, uv=uv.tolist(), extent=extent.tolist(),
                               diffuse=mesh["diffuse"], emission=mesh["emission"]))
    if sum(c["name"] == "floor" for c in result) != 1:
        raise ValueError("missing or ambiguous floor")
    return result


if __name__ == "__main__":
    data = json.loads((fixture_dir(sys.argv[2] if len(sys.argv) > 2 else "lucy") / "scenes.json").read_text())
    scenes = {}
    for name, spec in data["scenes"].items():
        setup(data, spec, 1)
        scene = export_scene(spec, 4, 0.002)
        scenes[name] = dict(**scene, charts=charts(scene))
    Path(sys.argv[1]).write_text(json.dumps(scenes), encoding="utf-8")
    if sys.platform == "win32":
        os._exit(0)  # bpy 4.2 Windows teardown, as in cycles_reference.py
