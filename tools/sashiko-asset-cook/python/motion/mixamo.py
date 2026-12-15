"""Import a locally supplied, skinned Mixamo FBX. Never export its animation."""

from contextlib import redirect_stdout
from io import BytesIO, StringIO
import re
import struct

import numpy as np
from PIL import Image, ImageOps

from scene import Part, Rig, influences, normalize


def canonical(name):
    # Keep the namespace on the root. The other joints use the same side
    # suffixes as the humanoid mirror, relaxed hand pose and attachment paths.
    name = name.rsplit(":", 1)[-1]
    for prefix, side in (("Left", "_l"), ("Right", "_r")):
        if name.startswith(prefix):
            bone = name[len(prefix) :]
            digit = re.fullmatch(r"Hand(Thumb|Index|Middle|Ring|Pinky)([1-4])", bone)
            if digit:
                return f"{digit[1].lower()}_0{digit[2]}{side}"
            return {
                "UpLeg": "thigh",
                "Leg": "calf",
                "Foot": "foot",
                "ToeBase": "ball",
                "Shoulder": "clavicle",
                "Arm": "upperarm",
                "ForeArm": "lowerarm",
                "Hand": "hand",
            }.get(bone, bone) + side
    return {
        "Hips": "mixamorig:Hips",
        "Spine": "spine_01",
        "Spine1": "spine_02",
        "Spine2": "spine_03",
        "Neck": "neck_01",
    }.get(name, name)


def material(slot):
    maps = {}
    if slot.material and slot.material.use_nodes:
        for node in slot.material.node_tree.nodes:
            if node.type != "TEX_IMAGE":
                continue
            for link in node.outputs["Color"].links:
                if link.to_socket.name == "Base Color":
                    maps["color"] = node.image
                if link.to_node.type == "NORMAL_MAP":
                    maps["normal"] = node.image
    if not maps.get("color"):
        raise ValueError(f"{slot.name}: expected an embedded base color map")
    return maps["color"], maps.get("normal")


def mesh_part(obj, names, basis):
    mesh = obj.data
    if len(obj.material_slots) != 1 or not mesh.uv_layers.active:
        raise ValueError(f"{obj.name}: expected one material and a UV set per mesh")
    matrix = basis @ np.asarray(obj.matrix_world)[:3]
    if np.linalg.det(matrix[:, :3]) <= 0:
        raise ValueError("invalid or reflected mesh transform")
    points = np.array([v.co for v in mesh.vertices]) @ matrix[:, :3].T + matrix[:, 3]
    weights = np.zeros((len(points), len(names)))
    remap = {g.index: names.index(g.name) for g in obj.vertex_groups if g.name in names}
    for v in mesh.vertices:
        for group in v.groups:
            if group.group in remap:
                weights[v.index, remap[group.group]] = group.weight

    # Triangulate in corner space. Splits at UV seams and hard normals must
    # still refer to the original vertex's skin weights.
    mesh.calc_loop_triangles()
    uv = np.array([v.uv for v in mesh.uv_layers.active.data])
    uv[:, 1] = 1.0 - uv[:, 1]
    normals = np.array([n.vector for n in mesh.corner_normals])
    vertices = np.array([loop.vertex_index for loop in mesh.loops])
    _, first, index = np.unique(
        np.column_stack((vertices, uv, normals)), axis=0, return_index=True, return_inverse=True
    )
    triangles = index[np.array([t.loops[:] for t in mesh.loop_triangles])]
    v = vertices[first]
    joints, weights = influences(weights[v])
    normal = normals[first] @ np.linalg.inv(matrix[:, :3])
    return Part(points[v], triangles, uv[first], joints, weights, None, normal)


def pixels(image):
    if not image.packed_file:
        raise ValueError("download FBX Binary with embedded textures and skin")
    with Image.open(BytesIO(image.packed_file.data)) as src:
        if max(src.size) > 4096:
            raise ValueError("oversized Mixamo texture")
        return src.convert("RGBA")


def pack_materials(groups):
    """Place used UV rectangles at native resolution. The eyes share the
    skin material and eyelashes fit below it on Erika's second atlas page."""
    size = (4096, 2048)
    albedo = Image.new("RGBA", size)
    normal = Image.new("RGBA", size, (128, 128, 255, 255))
    regions = []
    pad = 4
    for (base, bump), parts in groups.items():
        uv = np.concatenate([part.uv for part in parts])
        if not np.isfinite(uv).all() or uv.min() < 0 or uv.max() > 1:
            raise ValueError("expected non-repeating Mixamo UVs")
        color = pixels(base)
        if base.filepath.lower().endswith("erika_archer_clothes_diffuse.png"):
            # This material is unusually dark under the valley's physical sky.
            # Lift the diffuse response in linear light with a shoulder so the
            # highlights retain texture. Skin, alpha and normal data stay intact.
            s = np.arange(256) / 255
            v = np.where(s <= 0.04045, s / 12.92, ((s + 0.055) / 1.055) ** 2.4)
            v = 6 * v / (1 + 5 * v)
            lut = np.where(v <= 0.0031308, 12.92 * v, 1.055 * v ** (1 / 2.4) - 0.055)
            color = color.point(np.rint(255 * lut).tolist() * 3 + list(range(256)))
        lo = np.maximum(0, np.floor(uv.min(axis=0) * color.size).astype(int) - pad)
        hi = np.minimum(color.size, np.ceil(uv.max(axis=0) * color.size).astype(int) + pad)
        w, h = hi - lo
        regions.append((h, w, lo, hi, color, bump, parts))
    x = y = column = 0
    for h, w, lo, hi, color, bump, parts in sorted(regions, key=lambda r: -r[0]):
        if y + h > size[1]:
            x, y, column = x + column, 0, 0
        if x + w > size[0] or h > size[1]:
            raise ValueError("Mixamo materials do not fit the traveller atlas")
        rect = (*lo, *hi)
        albedo.paste(color.crop(rect), (x, y))
        if bump:
            data = pixels(bump).resize(color.size).crop(rect)
            # Tangents use the final top-down UVs, so the bitangent reverses.
            r, g, b, _ = data.split()
            data = Image.merge("RGB", (r, ImageOps.invert(g), b))
            normal.paste(data, (x, y))
        for part in parts:
            part.uv = (part.uv * color.size - lo + [x, y]) / size
        column = max(column, w)
        y += h
    return albedo, normal


def write_texture(path, image, *, normal=False):
    """Sashiko RGBA8 mip chain. Average albedo in linear light with alpha
    coverage, and tangent-space vectors in signed space."""
    levels = max(image.size).bit_length()
    srgb = np.arange(256, dtype=np.float32) / 255
    linear = np.where(srgb <= 0.04045, srgb / 12.92, ((srgb + 0.055) / 1.055) ** 2.4)
    with path.open("wb") as stream:
        stream.write(struct.pack("<III", *image.size, levels))
        stream.write(image.tobytes())
        for _ in range(1, levels):
            w, h = image.size
            dst = (max(1, w // 2), max(1, h // 2))

            def box(plane):
                return np.asarray(Image.fromarray(plane).resize(dst, Image.Resampling.BOX))

            if normal:
                rgb = np.asarray(image.resize(dst, Image.Resampling.BOX), dtype=np.float32)
                rgb = (normalize(rgb[:, :, :3] - 127.5) + 1) * 127.5
                alpha = np.full(rgb.shape[:2], 255)
            else:
                rgba = np.asarray(image)
                coverage = rgba[:, :, 3].astype(np.float32)
                alpha = box(coverage)
                rgb = np.stack(
                    [box(linear[c] * coverage) for c in rgba[:, :, :3].transpose(2, 0, 1)], -1
                )
                rgb /= np.maximum(alpha[:, :, None], 1e-6)
                rgb = (
                    np.where(rgb <= 0.0031308, rgb * 12.92, 1.055 * rgb ** (1 / 2.4) - 0.055) * 255
                )
            value = np.dstack((rgb, alpha)).round().clip(0, 255).astype(np.uint8)
            image = Image.fromarray(value)
            stream.write(value.tobytes())


def load(path):
    import bpy

    if bpy.app.version != (4, 2, 0):
        raise ValueError("the Mixamo importer uses bpy 4.2.0")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    # Mixamo files may contain unsupported custom FBX properties. Keep those
    # notices off stdout. Blender import errors still propagate.
    with redirect_stdout(StringIO()):
        result = bpy.ops.import_scene.fbx(
            filepath=str(path.resolve()), use_anim=False, use_image_search=False
        )
    if "FINISHED" not in result:
        raise ValueError("cannot import Mixamo FBX")
    objects = bpy.context.scene.objects
    armatures = [obj for obj in objects if obj.type == "ARMATURE"]
    if len(armatures) != 1:
        raise ValueError("expected a single Mixamo armature")
    arm = armatures[0]
    bones = list(arm.data.bones)
    names = [b.name for b in bones]
    if not names or names[0].rsplit(":", 1)[-1] != "Hips":
        raise ValueError("expected a Mixamo Hips root")
    # Read the bind hierarchy and undeformed vertices, even if the FBX
    # includes a selected animation or is saved at a non-neutral frame.
    basis = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]])
    rig = Rig(
        [canonical(n) for n in names],
        [names.index(b.parent.name) if b.parent else None for b in bones],
        np.array([arm.matrix_world @ b.head_local for b in bones]) @ basis.T,
    )
    groups = {}
    parts = []
    # FBX import can link objects in different orders between runs. Make the
    # vertex and triangle ordering independent of Blender's scene iteration.
    for obj in sorted(objects, key=lambda item: item.name):
        if obj.type == "MESH" and obj.find_armature() == arm:
            part = mesh_part(obj, names, basis)
            groups.setdefault(material(obj.material_slots[0]), []).append(part)
            parts.append(part)
    if not parts or not any(bump for _, bump in groups):
        raise ValueError("expected a skinned Mixamo model with embedded normal maps")
    if not 0.7 <= rig.bind[0, 1] <= 1.35 or rig.bind[rig.names.index("ball_l"), 2] <= 0:
        raise ValueError("expected human scale and +Z forward after FBX conversion")
    return rig, parts, pack_materials(groups)
