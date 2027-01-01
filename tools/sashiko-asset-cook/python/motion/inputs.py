"""Pinned downloads, trusted FBX conversion and imported motion data."""

from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
from urllib.request import urlopen

import numpy as np

from formats import Glb, bvh
from scene import ImportedRig, Motion, Rig, apply, transpose

HERE = Path(__file__).resolve().parent
SOURCES = json.loads((HERE / "sources.json").read_text("utf8"))
ORIGINALS = HERE / "source"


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


def imported_rig(folder, model):
    """Resolve the model sidecar against the selected catalog generation."""
    def checked(directory, key):
        if len(key) != 64 or any(c not in "0123456789abcdef" for c in key):
            raise ValueError("invalid object digest")
        data = (folder / directory / key).read_bytes()
        if hashlib.sha256(data).hexdigest() != key:
            raise ValueError(f"corrupt {directory}/{key}")
        return data

    asset = json.loads(model.with_name(model.name + ".meta.json").read_bytes())["asset_id"]
    generation = (folder / "current").read_text("ascii").strip()
    catalog = json.loads(checked("catalogs", generation))
    if catalog["version"] != 3:
        raise ValueError("expected catalog version 3")
    rig = catalog["assets"].get(asset, {}).get("rig")
    if not rig:
        raise ValueError(f"no imported rig for {model} in {folder}")
    data = checked("objects", rig["hash"])
    if not data.startswith(b"SKRIG001") or len(data) != rig["size"]:
        raise ValueError("invalid rig object")
    return ImportedRig.from_rest(json.loads(data[8:])), data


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
