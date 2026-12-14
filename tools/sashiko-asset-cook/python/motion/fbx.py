"""FBX bridge. Run in Blender or with the official bpy wheel, on trusted FBX only."""

import argparse
import math
from pathlib import Path
import sys
import bpy
from mathutils import Matrix
import numpy as np


def export(source, directory, clips, rate):
    if bpy.app.version != (4, 2, 0):
        raise ValueError("the FBX recipe uses bpy 4.2.0")
    directory.mkdir(exist_ok=True, parents=True)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=str(source.resolve()))
    scene = bpy.context.scene
    (rig,) = (o for o in scene.objects if o.type == "ARMATURE")
    bones = list(rig.data.bones)
    names = [b.name for b in bones]
    parents = [names.index(b.parent.name) if b.parent else -1 for b in bones]
    # Armature -Y facing, +Z up to engine +Z facing, +Y up.
    basis = Matrix.Rotation(-math.pi / 2, 3, "X")
    bind = np.array([basis @ b.head_local for b in bones])
    inverse = [
        b.matrix_local.to_quaternion().inverted().to_matrix() @ basis.transposed() for b in bones
    ]
    fps = scene.render.fps / scene.render.fps_base
    for name in clips:
        (action,) = [a for a in bpy.data.actions if a.name.split("|")[-1] == name]
        rig.animation_data.action = action
        if hasattr(action, "slots"):
            rig.animation_data.action_slot = action.slots[0]
        start, end = action.frame_range
        count = round((end - start) * rate / fps)
        if count < 1:
            raise ValueError(f"empty action {name}")
        pos, rot = [], []
        for frame in range(count + 1):
            t = start + (end - start) * frame / count
            scene.frame_set(math.floor(t), subframe=t % 1)
            pose = [rig.pose.bones[key] for key in names]
            pos.append([basis @ b.head for b in pose])
            rot.append(
                [
                    basis @ b.matrix.to_quaternion().to_matrix() @ inv
                    for b, inv in zip(pose, inverse)
                ]
            )
        np.savez(
            directory / (name + ".npz"),
            names=names,
            parents=parents,
            bind=bind,
            pos=pos,
            rot=rot,
            hz=rate,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument("clips", nargs="+")
    parser.add_argument("--rate", type=int, default=60)
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else None)
    export(args.source, args.directory, args.clips, args.rate)
