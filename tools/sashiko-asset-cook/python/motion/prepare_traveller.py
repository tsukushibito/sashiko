"""Prepare the playable traveller locally. Only use a trusted Mixamo download."""

import argparse
from pathlib import Path
import sys
import tempfile

import numpy as np

from cook import clip_spec, convert, load_recipe, target_spec
import encode
from inputs import HERE, digest, source, verify
import mixamo
from retarget import SkeletonProfile


def clear_slide_floor(rig, parts, world, offsets):
    """Fit the low slide to this mesh, including fingertips, boots and clothing."""
    positions = rig.fk(world, offsets)
    lift = np.zeros(len(world))
    for part in parts:
        ids = part.joints
        relative = part.points[:, None] - rig.bind[ids]
        for frame, (rotation, position) in enumerate(zip(world, positions)):
            y = np.sum(rotation[ids, 1] * relative, axis=2) + position[ids, 1]
            lift[frame] = max(lift[frame], -np.sum(y * part.weights, axis=1).min())
    # Smooth the approach to a contact without lowering the supported pose.
    smooth = np.convolve(np.pad(lift, 1, mode="edge"), [0.25, 0.5, 0.25], mode="valid")
    offsets[:, 0, 1] += np.maximum(lift, smooth)


def prepare(fbx, assets, inputs, fetch):
    if not fbx.is_file() or fbx.suffix.lower() != ".fbx":
        raise ValueError("--mixamo-fbx must point to your skinned Erika Archer FBX")
    recipe = load_recipe(HERE / "recipes.json")
    profiles = recipe["profiles"]
    target = target_spec(recipe, "valley")
    clips = {name: clip_spec(recipe, target, name) for name in target["clips"]}
    hashes = verify(inputs, {clip["file"] for clip in clips.values()}, fetch)
    bridge = inputs / "motion-cache" / digest(HERE / "fbx.py")

    rig, parts, (color, normal) = mixamo.load(fbx)
    dst = profiles[target["profile"]]
    chains = SkeletonProfile.resolve(rig, dst, target["sockets"]).chains
    postures = target_spec(recipe, "primary")["postures"]
    print(
        f"Imported {len(rig.names)} joints, {len(parts)} parts, "
        f"{sum(len(p.triangles) for p in parts)} triangles"
    )
    folder = assets / "traveller"
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        stage = Path(tmp)
        key = encode.rest(stage, rig)
        mesh = encode.geometry(stage, key, rig, parts, None)
        mixamo.write_texture(stage / "traveller.rgba", color)
        mixamo.write_texture(stage / "traveller-normal.rgba", normal, normal=True)
        selection = {}
        for name, spec in clips.items():
            file = spec["file"]
            motion = source(
                inputs / file, spec, bridge / hashes[file], sys.executable, clips.values()
            )
            pose = postures.get(spec.get("posture"))
            # Erika's neck is behind her hips in the bind pose. Preserve the
            # source lean for the idle slot, regardless of the recording rig.
            data = convert(
                motion, rig, profiles[spec["profile"]], dst, spec, pose, match_torso=name == "idle"
            )
            if name == "evade":
                clear_slide_floor(rig, parts, data[0], data[1])
            selection[name] = encode.animation(stage, key, rig, *data)
            print(f"{name}: {len(data[0])} frames")

        # Publish the manifest last. A failed import cannot erase the previous set.
        for file in stage.iterdir():
            file.replace(folder / file.name)
        manifest = stage / "traveller.json"
        manifest.write_bytes(
            encode.compact(dict(version=1, rig=key, mesh=mesh, clips=selection, chains=chains))
            + b"\n"
        )
        manifest.replace(folder / manifest.name)
    print(f"Ready: {folder}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mixamo-fbx", type=Path, required=True)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--inputs", type=Path, help="cache of pinned motion sources")
    parser.add_argument("--offline", action="store_true", help="require cached motion sources")
    args = parser.parse_args()
    inputs = args.inputs or args.assets.parent / "motion-inputs"
    try:
        prepare(args.mixamo_fbx, args.assets, inputs, not args.offline)
    except (ImportError, ValueError, RuntimeError, OSError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
