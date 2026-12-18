"""Pinned downloads, trusted FBX conversion and example-specific data sources."""

from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
from urllib.request import urlopen

import numpy as np
from PIL import Image

from formats import Glb, bvh
from scene import Motion, Part, Rig, apply, transpose

HERE = Path(__file__).resolve().parent
SOURCES = json.loads((HERE / "sources.json").read_text("utf8"))
HUMAN = {k for k in SOURCES if k.endswith(".zip")}
ROOT = (HERE / "../../../..").resolve()
PRIMARY = ROOT / "crates/sashiko/tests/fixtures/characters/primary"
ORIGINALS = ROOT / "examples/echoes-of-the-valley/characters/source"


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def verify(directory, names, fetch):
    def check(name):
        dest = directory / name
        expected = SOURCES.get(name)
        if not dest.exists() and expected and expected.get("in_repo"):
            # A checkout without LFS has a small pointer instead of the GLB.
            # Never publish a pointer or an unverified file to the cache.
            original = ORIGINALS / name
            if original.is_file() and digest(original) == expected["sha256"]:
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(original, dest)
            else:
                raise ValueError(f"check Git LFS or supply the pinned original: {name}")
        if not dest.exists() and fetch and expected:
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp = dest.with_suffix(".part")
            with urlopen(expected["url"], timeout=180) as response, tmp.open("wb") as output:
                shutil.copyfileobj(response, output)
            if digest(tmp) != expected["sha256"]:
                raise ValueError(f"unexpected source digest: {name}")
            tmp.replace(dest)
        content = digest(dest)
        if expected and expected["sha256"] != content:
            raise ValueError(f"source hash mismatch: {name}")
        return name, content

    with ThreadPoolExecutor(max_workers=4) as pool:
        return dict(pool.map(check, sorted(names)))


def primary():
    """Extract the mesh and rest positions only from the existing 62-joint fixture."""
    data = PRIMARY.with_suffix(".skin").read_bytes()
    version, vertices, indices, joints, frames = struct.unpack_from("<8s4I", data)
    # The original Blender recipe sorts retained vertex-group names.
    names = ["pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "Head"]
    for side in "lr":
        names.extend(
            n + "_" + side
            for n in ("thigh", "calf", "foot", "ball", "clavicle", "upperarm", "lowerarm", "hand")
        )
        names.extend(
            f"{digit}_{segment}_{side}"
            for digit in ("index", "middle", "pinky", "ring", "thumb")
            for segment in ("01", "02", "03", "04_leaf")
        )
    names.sort()
    if version != b"SURSKIN2" or len(names) != joints:
        raise ValueError("unexpected Quaternius fixture")
    v = np.frombuffer(data, dtype="12<f4,4<u2,4<f4", count=vertices, offset=24)
    ix = np.frombuffer(data, dtype="<u4", count=indices, offset=24 + v.nbytes)
    joints = np.frombuffer(
        data, dtype="<u4,12<f4", offset=24 + v.nbytes + ix.nbytes + frames * joints * 48
    )
    parents = joints["f0"]
    order = np.flatnonzero(parents == 0xFFFFFFFF).tolist()
    for j in order:
        order.extend(np.flatnonzero(parents == j).tolist())
    inverse = np.argsort(order)
    rig = Rig(
        [names[i] for i in order],
        [None if parents[i] == 0xFFFFFFFF else int(inverse[parents[i]]) for i in order],
        joints["f1"][order, 3::4].astype(float),
    )
    image = Image.frombytes("RGBA", (256, 256), PRIMARY.with_suffix(".rgba").read_bytes())
    points = v["f0"].astype(float)
    return rig, [
        Part(
            points[:, :3],
            ix.reshape(-1, 3),
            points[:, 10:12],
            inverse[v["f1"]],
            v["f2"],
            image,
            points[:, 3:6],
        )
    ]


def model(directory, item):
    if item["model"] == "makehuman":
        from makehuman import traveller

        return traveller(directory)
    if item["model"] == "primary":
        return primary()
    source = Glb(
        (directory / item["model"]).read_bytes(), item.get("scale", 1.0), item.get("yaw", 0.0)
    )
    rig, parts = source.rig, list(source.parts())
    if "motion_root" in item:
        # In-place game poses start at the hips. A separate exporter root
        # may only be discarded if it has no skin weights and one child.
        if (rig.names[0] != item["motion_root"] or rig.parents.count(None) != 1
                or rig.parents.count(0) != 1 or rig.parents[1] != 0):
            raise ValueError("expected a single motion root above the hips")
        for part in parts:
            if np.any(part.weights[part.joints == 0]):
                raise ValueError("motion root has skin weights")
            part.joints = np.maximum(0, part.joints - 1)
        rig = Rig(rig.names[1:], [None] + [p - 1 for p in rig.parents[2:]], rig.bind[1:])
    return rig, parts


def fbx(path, action, cache, bpy, actions):
    if not all(name.isidentifier() for name in actions):
        raise ValueError("expected simple FBX action names")
    output = cache / (action + ".npz")
    if not output.is_file():
        if bpy is None:
            raise ValueError("pass --bpy <Python with bpy 4.2.0> to convert FBX")
        # Import each armature once and export all missing selected takes.
        missing = sorted(name for name in actions if not (cache / (name + ".npz")).is_file())
        subprocess.run(
            [str(bpy), str(HERE / "fbx.py"), str(path), str(cache), *missing], check=True
        )
    with np.load(output, allow_pickle=False) as data:
        rig = Rig(
            data["names"].tolist(),
            [None if i < 0 else int(i) for i in data["parents"]],
            data["bind"],
        )
        return Motion(rig, data["pos"], data["rot"], int(data["hz"]))


def glb_take(data, item):
    """Compose only actions from this GLB, in the original rig's space."""
    motion = data.animation(item.get("action"))
    rig = motion.rig
    if "subtree" in item:
        # Bring across local motion below the attachment, leaving its
        # parent (and any props held by other limbs) in the base pose.
        branch, action = item["subtree"]
        other = data.animation(action)
        joint = rig.names.index(branch)
        parent = rig.parents[joint]
        if parent is None or len(other.positions) != len(motion.positions):
            raise ValueError("expected a non-root subtree on the same clock")
        basis = motion.rotations[:, parent] @ transpose(other.rotations[:, parent])
        selected = {joint}
        for i, p in enumerate(rig.parents):
            if i == joint or p in selected:
                selected.add(i)
                motion.rotations[:, i] = basis @ other.rotations[:, i]
                motion.positions[:, i] = motion.positions[:, p] + apply(
                    basis, other.positions[:, i] - other.positions[:, p]
                )
    if "then" in item:
        other = data.animation(item["then"])
        for attr in ("positions", "rotations"):
            a, b = getattr(motion, attr), getattr(other, attr)
            if not np.allclose(a[-1], b[0], atol=1e-5):
                raise ValueError("action splice requires a shared boundary pose")
            setattr(motion, attr, np.concatenate((a, b[1:])))
    return motion


def source(path, item, cache, bpy, selected):
    ext = path.suffix.lower()
    if ext == ".bvh":
        return bvh(path.read_text("utf8"), item.get("scale", 0.01), item.get("range"))
    if ext == ".glb":
        data = Glb(path.read_bytes(), item.get("scale", 1.0), item.get("yaw", 0.0))
        motion = glb_take(data, item)
    elif ext == ".fbx":
        actions = {take["action"] for take in selected if take["file"] == item["file"]}
        motion = fbx(path, item["action"], cache, bpy, actions)
    else:
        raise ValueError(f"unsupported source {path}")
    if "range" in item:
        lo, hi = item["range"]
        return motion.section(lo, hi + 1)
    return motion
