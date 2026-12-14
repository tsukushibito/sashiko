"""Explicit Windows/GPU regression for reviewed shots on both sides of a cell boundary."""
import argparse
from pathlib import Path
import shutil
import subprocess
import sys

from review import PROJECT
from world_review.annotations import Frame, fingerprint
from world_review.cook import compile_world
from world_review.render import executable, same_pose
from world_review.review import encode


def survey(adapter, output):
    # Use only the project grid. No dependency on which content a designer has
    # already authored in this checkout and no writes to the game's world.
    empty = output / "empty"
    empty.mkdir()
    shutil.copyfile(PROJECT.source / "world.json", empty / "world.json")
    base = compile_world(adapter, empty, output / "base", [
        {"op": "add", "item": {"id": "rock-01", "kind": "boulder", "x": 46, "z": 190, "scale": 3, "turn": 1}},
        {"op": "add", "item": {"id": "tree-01", "kind": "tree", "x": 53, "z": 185, "scale": 4, "turn": 0}},
        {"op": "add", "item": {"id": "bush-01", "kind": "bush", "x": 43, "z": 195, "scale": 3, "turn": 0}},
    ])
    candidate = compile_world(adapter, output / "base/source", output / "candidate", [
        {"op": "sculpt", "stroke": {"center": [50, 190], "radius": 11, "strength": 3, "brush": "lower"}},
        {"op": "move", "id": "rock-01", "x": 56, "z": 189},
    ])
    return base["revision"], candidate["revision"]


def sequence():
    view = dict(eye=[48, 10.3, 206], yaw=0.045, pitch=-0.29, fov_y=55, extent=[960, 540],
                tick=240, terrain_only=False)
    reverse = dict(view, eye=[51, 13, 166], yaw=3.1, pitch=-0.34)
    far = dict(view, eye=[-204, 53, -190], yaw=3.2, pitch=-0.55)
    side = dict(view, eye=[62, 9, 189], yaw=-1.63, pitch=-0.39)
    views = [view, view, reverse, reverse, dict(view, terrain_only=True), far, view, side, side, view, view, view]
    return [dict(viewpoint=pose, after=i in (1, 2, 7, 10)) for i, pose in enumerate(views)]


def targets(frame):
    def select(x, y, mode="auto"):
        return frame.select([dict(type="pin", points=[[x, y]])], mode)[0]

    for x, y, label in [(368, 284, "rock-01"), (576, 206, "tree-01"),
                        (808, 375, "image"), (595, 360, "terrain")]:
        result = select(x, y)
        if result.get("placement", {}).get("id", result["kind"]) != label:
            raise AssertionError((frame.folder, x, y, result))
    if not select(576, 206)["uncertain"]:
        raise AssertionError("cutout foliage needs confirmation")
    behind = select(576, 206, "terrain")
    if behind["kind"] != "terrain" or behind["center"][2] >= 185:
        raise AssertionError(behind)
    return behind["center"]


def check(binary, assets, root, backend, revisions):
    shots = sequence()
    output = root / backend
    request = root / (backend + ".json")
    request.write_bytes(encode(dict(base=str(root / "base/world"), candidate=str(root / "candidate/world"),
                                    output=str(output), viewpoint=shots[0]["viewpoint"], shots=shots)))
    command = [binary, "--assets", assets, "--review-session", request]
    if backend == "vulkan":
        command.append("--vulkan")
    subprocess.run(command, check=True, timeout=300)
    hashes = []
    for i, shot in enumerate(shots):
        folder = output / f"{i:04d}"
        frame = Frame(folder, revisions[int(shot["after"])], masked_kinds=PROJECT.masked_kinds)
        if (frame.info["backend"] != backend or frame.info["after"] != shot["after"]
                or not same_pose(frame.view, shot["viewpoint"])):
            raise AssertionError(f"wrong viewer state in {folder}")
        if i == 0:
            print(backend, "corrected terrain behind tree", targets(frame), flush=True)
        if frame.view["terrain_only"] and frame.labels.max() > 2:
            raise AssertionError("unexpected manual object in the terrain layer")
        hashes.append(fingerprint(folder))
    for a, b in [(0, 6), (0, 9), (0, 11), (1, 10)]:
        for artifact in ["selection.bin", "color.png"]:
            if hashes[a][artifact] != hashes[b][artifact]:
                raise AssertionError(f"{backend} restored frames {a}, {b} differ in {artifact}")
    for a, b in [(0, 1), (2, 3), (0, 4), (7, 8)]:
        if hashes[a]["color.png"] == hashes[b]["color.png"]:
            raise AssertionError(f"{backend} switch at {a}, {b} did not change the picture")
    print(backend, "12 views, 4 identical restored pairs and 4 visible changes", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path, help="prepared Valley game directory")
    parser.add_argument("output", type=Path, help="new capture directory")
    parser.add_argument("--backend", choices=["d3d12", "vulkan"], help="default runs both in sequence")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Windows, validation layers and a GPU are required")
    root = args.output.resolve()
    root.mkdir(parents=True)
    revisions = survey(PROJECT.adapter, root)
    binary = executable(PROJECT, validation=True)
    for backend in ([args.backend] if args.backend else ["d3d12", "vulkan"]):
        check(binary, args.assets.resolve(), root, backend, revisions)
