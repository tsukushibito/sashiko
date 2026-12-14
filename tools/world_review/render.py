"""Launch a project viewer. All persistent state changes stay in Review."""
from hashlib import sha256
import os
import struct
from pathlib import Path
import shutil
import subprocess
import tempfile

from .annotations import Frame, fingerprint
from .cook import exclusive, rename, verify
from .review import encode, read


def executable(project, *, validation=False):
    name = project.game.name
    target = project.root / "target"
    features = "review,development-validation" if validation else "review"
    subprocess.run(["cargo", "build", "--release", "--locked", "-p", name, "--bin", name,
                    "--features", features, "--target-dir", str(target)],
                   cwd=project.root, check=True)
    return target / "release" / (name + (".exe" if os.name == "nt" else ""))


def same_pose(a, b):
    def floats(p):
        return struct.pack("<6f", *p["eye"], p["yaw"], p["pitch"], p["fov_y"])
    return floats(a) == floats(b) and all(a[k] == b[k] for k in ("extent", "tick", "terrain_only"))


def run(review, backend, view, dest, version=None, live=False, binary=None):
    if backend not in ("vulkan", "d3d12"):
        raise ValueError("unsupported desktop backend")
    base = review.folder / "base/world"
    candidate = review.version(version) / "world" if version else None
    if verify(base) != review.data["base"] or (candidate and verify(candidate) != version):
        raise ValueError("snapshot changed before render")
    request = {"base": str(base), "candidate": str(candidate) if candidate else None,
               "viewpoint": view, "output": str(dest)}
    if not live:
        request["shots"] = [{"after": flag, "viewpoint": view}
                            for flag in ([False, True] if candidate else [False])]
    file = dest.with_suffix(".json")
    file.write_bytes(encode(request))
    command = [binary or executable(review.project), "--review-session", file,
               "--assets", review.assets]
    if backend == "vulkan":
        command.append("--vulkan")
    result = subprocess.run(command, capture_output=True, timeout=None if live else 180)
    if result.returncode:
        raise ValueError(result.stderr.decode("utf-8", "replace").strip() or "viewer failed")
    shots = sorted(p for p in dest.iterdir() if p.is_dir() and p.name.isdecimal())
    if any(not (shot / "frame.json").is_file() for shot in shots):
        raise ValueError("incomplete capture, no shots were imported")
    if not live and len(shots) != len(request["shots"]):
        raise ValueError("incomplete comparison")
    for index, path in enumerate(shots):
        after = read(path / "frame.json")["after"]
        frame = Frame(path, version if after else review.data["base"])
        if frame.info["backend"] != backend:
            raise ValueError("unexpected capture backend")
        if not live and (after != bool(index) or not same_pose(frame.view, view)):
            raise ValueError("camera or world changed during capture")
    return shots


def capture(review, expected, backend, view=None, live=False, binary=None):
    review.check(review.load(), expected)
    with tempfile.TemporaryDirectory(dir=review.folder) as tmp:
        paths = run(review, backend, view or review.project.viewpoint, Path(tmp) / "frames",
                    live=live, binary=binary)
        if paths:
            return review.capture(expected, paths)
    return None


def pair(review, key, scope):
    frame = review.frame(key)
    version = review.data[scope]["revision"]
    identity = {"frame": fingerprint(frame.folder), "candidate": version,
                "backend": frame.info["backend"], "base": review.data["base"]}
    folder = review.folder / "comparisons" / sha256(encode(identity)).hexdigest()
    return frame, version, folder


def comparison(review, key, scope):
    """A previous result may only match these exact frame and candidate hashes."""
    _, _, folder = pair(review, key, scope)
    if not (folder / "compare.json").is_file():
        return None
    info = read(folder / "compare.json")
    for name in ("before", "after"):
        if sha256((folder / f"{name}.png").read_bytes()).hexdigest() != info[name]:
            raise ValueError(f"damaged comparison {folder}")
    return folder


def compare(review, expected, key, scope, live=False, binary=None):
    if scope not in ("candidate", "preview") or not review.data[scope]:
        raise ValueError(f"no {scope} to compare")
    if review.data["revision"] != expected or review.load()["revision"] != expected:
        raise ValueError("reload the review before rendering")
    frame, version, folder = pair(review, key, scope)
    if live or not comparison(review, key, scope):
        with tempfile.TemporaryDirectory(dir=review.folder) as tmp:
            paths = run(review, frame.info["backend"], frame.view, Path(tmp) / "frames",
                        version=version, live=live, binary=binary)
            if live:
                if review.load()["revision"] != expected:
                    raise ValueError("review changed during the 3D comparison; reload the current proposals")
                return None
            prepared = Path(tmp) / "pair"
            prepared.mkdir()
            info = {}
            for label, path in zip(("before", "after"), paths):
                meta = read(path / "frame.json")
                for name in ("focus_cell", "viewport", "exposure_ev", "clip_from_world", "grid"):
                    if meta[name] != frame.info[name]:
                        raise ValueError(f"comparison changed {name}")
                info[label] = fingerprint(path)["color.png"]
                shutil.copyfile(path / "color.png", prepared / (label + ".png"))
            (prepared / "compare.json").write_bytes(encode(info))
            folder.parent.mkdir(exist_ok=True)
            with exclusive(review.folder / ".lock"):
                if review.load()["revision"] != expected:
                    raise ValueError("review changed while rendering; discard the result")
                if not folder.exists():
                    rename(prepared, folder)
    if review.load()["revision"] != expected:
        raise ValueError("review changed while rendering; discard the result")
    return comparison(review, key, scope)
