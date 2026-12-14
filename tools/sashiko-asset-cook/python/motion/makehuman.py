"""Build the clothed Valley traveller from pinned CC0 MPFB data, offline.

The recipe uses MakeHuman hm08 helper groups, morphs and the CUBE joint
placement rule of the GameEngine rig. Only exposed head/neck and hands of
the base are emitted; other parts come from fitted clothing meshes.
"""

import gzip
import io
import json
from pathlib import PurePosixPath
from zipfile import ZipFile

import numpy as np
from PIL import Image
from scipy.spatial import cKDTree

from scene import Part, Rig, influences


def obj(data):
    positions, uv, groups = [], [], {"default": []}
    group = groups["default"]
    for line in data.decode("utf8").splitlines():
        if line.startswith("v "):
            positions.append(line.split()[1:4])
        elif line.startswith("vt "):
            uv.append(line.split()[1:3])
        elif line.startswith("g "):
            group = groups.setdefault(line.split()[1], [])
        elif line.startswith("f "):
            corners = [tuple(int(i) - 1 for i in c.split("/")[:2]) for c in line.split()[1:]]
            for i in range(2, len(corners)):
                group.append([corners[0], corners[i - 1], corners[i]])
    return (
        np.array(positions, float),
        np.array(uv, float) * [1, -1] + [0, 1],
        {k: np.array(v) for k, v in groups.items() if v},
    )


def picture(archive, name):
    return Image.open(io.BytesIO(archive.read(name))).convert("RGBA")


def surface(points, uv, corners, weights, image):
    pairs, index = np.unique(corners.reshape(-1, 2), axis=0, return_inverse=True)
    pos, uv_idx = pairs.T
    slots, values = influences(weights[pos])
    # Split seams after accumulating the geometric normals.
    tri = corners[:, :, 0]
    a, b, c = points[tri].transpose(1, 0, 2)
    normals = np.zeros_like(points)
    np.add.at(normals, tri, np.cross(b - a, c - a)[:, None, :])
    return Part(points[pos], index.reshape(-1, 3), uv[uv_idx], slots, values, image, normals[pos])


def fit(archive, item, body, weights, rigid=None, texture=None, tint=(1.0, 1.0, 1.0), tuck=None):
    (path,) = [n for n in archive.namelist() if n.endswith("/" + item + ".mhclo")]
    directory = PurePosixPath(path).parent
    scale = np.ones(3)
    table = []
    for line in archive.read(path).decode().splitlines():
        w = line.split()
        if not w:
            continue
        if w[0] == "obj_file":
            geometry = str(directory / w[1])
        elif w[0] == "material":
            material = str(directory / w[1])
        elif w[0] in ("x_scale", "y_scale", "z_scale"):
            i = "xyz".index(w[0][0])
            scale[i] = abs(body[int(w[1]), i] - body[int(w[2]), i]) / float(w[3])
        elif w[0] == "delete_verts":
            break
        elif w[0].isdigit():
            if len(w) == 1:
                w = w * 3 + ["1", "0", "0"] + ["0"] * 3
            if len(w) != 9:
                raise ValueError(f"unsupported {item} vertex map")
            table.append(w)
    table = np.array(table, float)
    source = table[:, :3].astype(int)
    coeff = table[:, 3:6, None]
    p = (body[source] * coeff).sum(axis=1) + table[:, 6:] * scale
    if tuck is not None:
        # Both garments fit the bare body. Taper the sweater inside the
        # waistband before computing normals, keeping the sleeves untouched.
        pelvis, rib = tuck
        t = np.clip((rib[1] - p[:, 1]) / (rib[1] - pelvis[1]), 0, 1)
        t[np.abs(p[:, 0] - pelvis[0]) > 1.5 * (rib[1] - pelvis[1])] = 0
        taper = (0.22 * t**2 * (3 - 2 * t))[:, None]
        p[:, ::2] += (pelvis[::2] - p[:, ::2]) * taper
    rest, uv, groups = obj(archive.read(geometry))
    if len(rest) != len(p):
        raise ValueError(f"{item} vertex count differs")
    w = (weights[source] * coeff).sum(axis=1).clip(min=0)
    if rigid is not None:
        w.fill(0)
        w[:, rigid] = 1.0
    if not texture:
        diffuse = next(
            l.split()[-1]
            for l in archive.read(material).decode().splitlines()
            if l.strip().startswith("diffuseTexture ")
        )
        texture = str(directory / diffuse)
    image = picture(archive, texture)
    if tint != (1.0, 1.0, 1.0):
        image = Image.fromarray(
            np.clip(np.array(image) * np.array([*tint, 1.0], np.float32), 0, 255).astype(np.uint8)
        )
    return surface(p, uv, np.concatenate(list(groups.values())), w, image)


def traveller(folder):
    with ZipFile(folder / "mpfb.zip") as archive:
        prefix = archive.namelist()[0] + "src/mpfb/data/"
        body, uv, groups = obj(archive.read(prefix + "3dobjs/base.obj"))
        for ancestry, weight in [("asian", 0.6), ("african", 0.15), ("caucasian", 0.25)]:
            name = prefix + "targets/macrodetails/" + ancestry + "-female-young.target.gz"
            change = np.loadtxt(io.BytesIO(gzip.decompress(archive.read(name))))
            body[change[:, 0].astype(int)] += weight * change[:, 1:4]
        bones = json.loads(archive.read(prefix + "rigs/standard/rig.game_engine.json"))
        skin = json.loads(archive.read(prefix + "rigs/standard/weights.game_engine.json"))[
            "weights"
        ]
    names = ["Root"]
    for b in names:
        names.extend(n for n, spec in bones.items() if spec["parent"] == b)
    parents = [names.index(bones[n]["parent"]) if n != "Root" else None for n in names]
    heads = [groups[bones[n]["head"]["cube_name"]] for n in names]
    bind = np.array([body[np.unique(group[:, :, 0])].mean(axis=0) for group in heads])
    weights = np.zeros((len(body), len(names)))
    for i, n in enumerate(names):
        for v, influence in skin[n]:
            weights[v, i] = influence
    # Garments can be fitted to helper geometry with no skin weights.
    valid = np.flatnonzero(weights.sum(axis=1) > 0)
    missing = np.flatnonzero(weights.sum(axis=1) == 0)
    nearest = cKDTree(body[valid]).query(body[missing], k=1)[1]
    weights[missing] = weights[valid[nearest]]
    head = names.index("head")
    keep = body[:, 1] >= bind[names.index("neck_01"), 1] - 0.75
    for side in "lr":
        wrist = bind[names.index("hand_" + side)]
        direction = wrist - bind[names.index("lowerarm_" + side)]
        keep |= ((body - wrist) @ direction > -0.09) & (np.linalg.norm(body - wrist, axis=1) < 2.4)
    faces = groups["body"]
    with ZipFile(folder / "skins01.zip") as archive:
        (texture,) = [
            n
            for n in archive.namelist()
            if n.endswith("/young_lightskinned_female_diffuse_Bronze.png")
        ]
        exposed = surface(
            body, uv, faces[keep[faces[:, :, 0]].all(axis=1)], weights, picture(archive, texture)
        )
    with ZipFile(folder / "makehuman_system_assets.zip") as archive:
        eyes = fit(archive, "high-poly", body, weights, head, "eyes/materials/brown_eye.png")
        brows = fit(archive, "eyebrow001", body, weights, head)
        hair = fit(archive, "ponytail01", body, weights, head)
    with ZipFile(folder / "shirts01.zip") as archive:
        shirt = fit(
            archive,
            "toigo_fisherman_sweater",
            body,
            weights,
            tint=(0.33, 1.46, 2.05),
            tuck=bind[[names.index(joint) for joint in ("pelvis", "spine_02")]],
        )
    with ZipFile(folder / "pants01.zip") as archive:
        pants = fit(archive, "cortu_cargo_pants", body, weights, tint=(1.4, 1.7, 1.9))
        # This garment is opaque. Its diffuse map stores a mask in alpha.
        pants.color.putalpha(255)
    with ZipFile(folder / "shoes01.zip") as archive:
        boots = fit(archive, "toigo_ankle_boots_female", body, weights, tint=(0.62, 0.52, 0.43))
    parts = [exposed, shirt, pants, boots, hair, eyes, brows]
    ground = boots.points[:, 1].min()
    offset = np.array([0, ground, 0])
    scale = 1.76 / (exposed.points[:, 1].max() - ground)
    for part in parts:
        part.points = (part.points - offset) * scale
    return Rig(names, parents, (bind - offset) * scale), parts
