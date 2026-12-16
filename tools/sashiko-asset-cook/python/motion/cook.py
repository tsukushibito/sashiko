"""Cook selected local animation clips and skins. All retargeting happens here."""

import argparse
import hashlib
import json
from pathlib import Path
import sys

import numpy as np
from scipy.interpolate import PchipInterpolator
from scipy.spatial.transform import Rotation, Slerp

import encode
from inputs import HERE, HUMAN, PRIMARY, digest, model, source, verify
from retarget import RetargetMap, SkeletonProfile, center_stride, extract_turn, mirror, seamless
from scene import Rig
from stride import fit_stride, mirror_blend, settle_feet, stride_phases


def resample(rotations, offsets, after):
    """Interpolate the pose at normalized times including either endpoint."""
    before = np.linspace(0, 1, len(rotations))
    if np.array_equal(before, after):
        return rotations, offsets
    world = np.stack(
        [
            Slerp(before, Rotation.from_matrix(bone))(after).as_matrix()
            for bone in rotations.transpose(1, 0, 2, 3)
        ],
        axis=1,
    )
    values = np.stack(
        [np.interp(after, before, a) for a in offsets.reshape(len(before), -1).T], axis=1
    )
    return world, values.reshape(len(after), -1, 3)


def annotate(tracks, item, frames, endpoints=None):
    # Intervals describe the final take, after mirroring and phase shifts.
    # Only the target joint index, not the recipe's role or name, is shipped.
    contacts = {}
    for role, window in item.get("stance", {}).items():
        if not endpoints or role not in endpoints or endpoints[role] in contacts:
            raise ValueError(f"missing or duplicate contact endpoint: {role}")
        if not isinstance(window, list) or len(window) != 2:
            raise ValueError(f"expected [start, duration] for {role}")
        start, duration = window
        if (
            any(type(v) not in (float, int) for v in window)
            or not 0 <= start < 1
            or not 0 < duration <= 1
            or (not item.get("loop") and start + duration > 1)
        ):
            raise ValueError(f"invalid contact interval for {role}")
        joint = endpoints[role]
        contacts[joint] = dict(joint=joint, start=start, duration=duration)
    if contacts:
        tracks["contacts"] = [contacts[j] for j in sorted(contacts)]
    if item.get("steps"):
        tracks["events"] = tracks["sync_markers"] = [
            {"frame": 0, "id": 1},
            {"frame": frames // 2, "id": 2},
        ]
    for key in ("events", "sync_markers"):
        if key in item:
            tracks[key] = item[key]
        ids, times = set(), set()
        for event in tracks.get(key, []):
            if (
                set(event) != {"frame", "id"}
                or type(event["frame"]) is not int
                or not 0 <= event["frame"] < frames
                or type(event["id"]) is not int
                or not 0 <= event["id"] < 2**32
            ):
                raise ValueError(f"invalid {key} marker {event}")
            if key == "sync_markers" and (event["id"] in ids or event["frame"] in times):
                raise ValueError("sync markers require unique ids and frames")
            ids.add(event["id"])
            times.add(event["frame"])
    for key, shape in (("root_translation", (frames + 1, 3)), ("root_yaw", (frames + 1,))):
        if key in item:
            values = np.asarray(item[key])
            if (
                values.shape != shape
                or values.dtype.kind not in "fiu"
                or not np.isfinite(values).all()
                or np.any(values[0] != 0)
            ):
                raise ValueError(f"{key}: expected {shape} boundary samples starting at zero")
            tracks[key] = item[key]


def curve(keys, end):
    """Shape-preserving cubic through authored [tick, value] keys."""
    data = np.asarray(keys, dtype=float)
    if (
        data.ndim != 2
        or data.shape[1] != 2
        or len(data) < 2
        or not np.isfinite(data).all()
        or data[0, 0] != 0
        or data[-1, 0] != end
        or np.any(np.diff(data[:, 0]) <= 0)
    ):
        raise ValueError("expected increasing keys spanning the whole take")
    return PchipInterpolator(*data.T)(np.arange(end + 1))


def footbase_contacts(positions, world, bind, profile, feet, markers):
    """Split each heel-to-heel step at the flat interval in the retargeted take."""
    count = len(positions)
    if len(feet) != 2 or len(markers) != 2 or markers[0]["frame"] >= markers[1]["frame"]:
        raise ValueError("footbase needs two feet in heel-strike order")
    result = {}
    for i, (leg, toe) in enumerate(feet):
        ankle = profile.contacts[leg]
        ball = profile.chains[toe][-1]
        start = markers[i]["frame"]
        stop = markers[1 - i]["frame"] + i * count
        # Compare the sole under the ankle and ball in the same reference
        # plane. Both move with the hip, including the constant floor offset.
        def sole_y(j):
            return positions[:, j, 1] - world[:, j, 1, 1] * bind[j, 1]

        height = (sole_y(ball) - sole_y(ankle))[np.arange(start, stop) % count]
        # Wait for the ball to settle. Allow a few mm of heel rise before
        # release, so small differences between left and right don't chatter.
        flat = np.flatnonzero(height <= 0.001)
        raised = np.flatnonzero(height < -0.002)
        if not len(flat) or not len(raised) or not flat[0] or flat[0] >= raised[0]:
            raise ValueError(f"missing heel-to-toe roll for {leg}")
        land = start + int(flat[0])
        # At full walk speed a tick can span slightly more than one sample.
        # Hold a brief overlap through the start of heel lift, never land early.
        lift = max(land + 2, start + int(raised[0]))
        if lift >= stop or np.any(height[land - start : lift - start] > 0.001):
            raise ValueError(f"discontinuous flat contact for {leg}")
        for joint, begin, end in ((ankle, start, lift), (ball, land, stop)):
            if joint in result:
                raise ValueError("duplicate footbase endpoint")
            result[joint] = dict(joint=joint, start=(begin % count) / count, duration=(end - begin) / count)
    return [result[j] for j in sorted(result)]


def native_pose(motion, target, pivot):
    """Transfer the original skin rotations and hip path, including the fingers."""
    source = motion.rig
    if target.names != source.names[pivot:]:
        raise ValueError("native action has different joints")
    # A shared armature may live in another file. Check its actual bind
    # hierarchy before reusing rotations, including unanimated end joints.
    parents = [p + pivot if p is not None else None for p in target.parents[1:]]
    if parents != source.parents[pivot + 1:] or not np.allclose(
        target.bind, source.bind[pivot:], atol=1e-5, rtol=0
    ):
        raise ValueError("native action has a different bind skeleton")
    world = motion.rotations[:, pivot:].copy()
    offsets = np.tile(target.offsets, (len(world), 1, 1))
    offsets[:, 0] = motion.positions[:, pivot]
    if not np.allclose(target.fk(world, offsets), motion.positions[:, pivot:], atol=1e-5):
        raise ValueError("native action does not follow its bind skeleton")
    return world, offsets


def convert(motion, target, src, dst, item, posture=None, *, match_torso=False, native=False):
    mapping = RetargetMap(motion.rig, target, src, dst)
    tracks = {}
    loop = item.get("loop", False)
    frames = item.get("frames", round((len(motion.positions) - 1) * 60 / motion.hz) + int(not loop))
    if frames < 2:
        raise ValueError("empty clip")
    if item.get("extract_turn"):
        if loop or item.get("center") or item.get("speed"):
            raise ValueError("turn extraction requires an uncentered one-shot")
        chains = mapping.src.chains
        path, angle = extract_turn(motion, mapping.pivot, chains["leg_l"][0], chains["leg_r"][0])
        if item.get("mirror"):
            path[:, 0] *= -1
            angle *= -1
        # One-shots hold their last pose through the final tick.
        before = np.linspace(0, 1, len(angle))
        after = np.r_[np.linspace(0, 1, frames), 1.0]
        root = np.stack([np.interp(after, before, axis) for axis in path.T], axis=1)
        tracks["root_translation"] = (root * mapping.scale).round(7).tolist()
        tracks["root_yaw"] = np.interp(after, before, angle).round(7).tolist()
    elif item.get("center"):
        chains = mapping.src.chains
        trajectory = center_stride(motion, mapping.pivot, chains["leg_l"][0], chains["leg_r"][0])
        if item.get("extract"):
            travel = trajectory[-1] * mapping.scale
            if item.get("mirror"):
                travel[0] *= -1
            tracks["root_translation"] = (
                np.linspace([0.0] * 3, travel, frames + 1).round(7).tolist()
            )
    if native:
        world, offsets = native_pose(motion, target, mapping.pivot)
    else:
        world, offsets = mapping.convert(motion, match_torso=match_torso)
        if item.get("pin", True):
            mapping.pin(motion, world, offsets)
    if item.get("ground"):
        # Calibrate the floor without changing the vertical arc. A negative
        # offset leaves the knees room to extend during runtime foot roll.
        feet = list(mapping.dst.contacts.values())
        y = target.fk(world, offsets)[:, feet, 1] - target.bind[feet, 1]
        offsets[:, mapping.hip, 1] += item.get("ground_offset", 0.0) - np.percentile(y, 8)
    if loop:
        seamless(world, offsets)
    # Loops have a synthetic end boundary. One-shots retain the end pose.
    world, offsets = resample(world, offsets, np.linspace(0, 1, frames, endpoint=not loop))
    if "phase" in item:
        if not loop:
            raise ValueError("phase shift requires a loop")
        world, offsets = (np.roll(a, -item["phase"], axis=0) for a in (world, offsets))
    if item.get("mirror"):
        world, offsets = mirror(target, world, offsets)
    if "mirror_blend" in item:
        if not loop:
            raise ValueError("expected a looping stance or stride")
        alternating = item.get("steps", False)
        world, offsets = mirror_blend(target, world, offsets, item["mirror_blend"], alternating)
        if not alternating:
            # Resting in a narrower stagger straightens the knees slightly.
            # Shift the whole loop once, preserving the original breathing.
            feet = list(mapping.dst.contacts.values())
            y = target.fk(world, offsets)[:, feet, 1] - target.bind[feet, 1]
            offsets[:, mapping.hip, 1] -= y.mean()
    if "stride" in item:
        if not loop or not item.get("steps") or frames % 2:
            raise ValueError("stride edits require a loop with two equal steps")
        stride = item["stride"]
        if "fit" in stride:
            fit_stride(target, world, offsets, mapping.dst, **stride["fit"])
        if "timing" in stride:
            # Restore the excluded loop boundary for interpolation across the seam.
            times = stride_phases(frames, **stride["timing"])
            world, offsets = resample(
                np.concatenate([world, world[:1]]), np.concatenate([offsets, offsets[:1]]), times
            )
        settle_feet(world, mapping.dst, stride["support"], stride.get("heel", 0))
    if not native:
        mapping.pose_unmapped(world, posture)
    if "height" in item:
        # For low actions set vertical clearance relative
        # to rest hip height without adding horizontal travel to the skin.
        height = curve(item["height"], frames - 1)
        offsets[:, mapping.hip, 1] += (
            height * target.bind[mapping.hip, 1] - target.fk(world, offsets)[:, mapping.hip, 1]
        )
    if "distance" in item:
        if loop or "speed" in item or "root_translation" in item or "root_translation" in tracks:
            raise ValueError("ambiguous one-shot motion")
        path = np.zeros((frames + 1, 3))
        path[:, 2] = curve(item["distance"], frames)
        if path[0, 2] != 0 or np.any(np.diff(path[:, 2]) < -1e-7):
            raise ValueError("expected monotone forward travel from zero")
        tracks["root_translation"] = path.round(7).tolist()
    if "speed" in item:
        base, peak = item["speed"]
        path = np.zeros((frames + 1, 3))
        phase = np.arange(frames, 0, -1) * np.pi / frames
        path[1:, 2] = np.cumsum((base + (peak - base) * np.sin(phase)) / 60.0)
        tracks["root_translation"] = path.tolist()
    annotate(tracks, item, frames, mapping.dst.contacts)
    if "footbase" in item:
        if not loop or "contacts" in tracks or not item.get("steps"):
            raise ValueError("footbase requires a looping stride without manual contacts")
        tracks["contacts"] = footbase_contacts(
            target.fk(world, offsets), world, target.bind, mapping.dst,
            item["footbase"], tracks["sync_markers"],
        )
    return world, offsets, loop, tracks


def fingerprint():
    import PIL
    import scipy

    # Local modifications also invalidate the cache, independent of Git state.
    parts = ["motion-v1", sys.version, np.__version__, scipy.__version__, PIL.__version__]
    parts.extend(
        p.read_text("utf8") for p in sorted(HERE.glob("*.py")) if not p.name.startswith("test_")
    )
    return hashlib.sha256(encode.compact(parts)).hexdigest()


def cached_file(folder, content, ext):
    if not isinstance(content, str) or len(content) != 64 or not content.isalnum():
        return False
    path = folder / (content + ext)
    return path.is_file() and digest(path) == content


def read_index(path):
    try:
        item = json.loads(path.read_text("utf8"))
        return item if isinstance(item, dict) else {}
    except (FileNotFoundError, ValueError):
        return {}


def geometry(inputs, folder, cache, hashes, name, item):
    # Clip choices and mapping edits don't invalidate a mesh. Include the
    # checked-in Primary geometry as well as all external model sources.
    spec = {
        k: v
        for k, v in item.items()
        if k not in ("clips", "profile", "postures", "sockets", "base", "overrides", "shared_rig")
    }
    if spec["model"] == "primary":
        sources = [digest(PRIMARY.with_suffix(ext)) for ext in (".skin", ".rgba")]
    elif spec["model"] == "makehuman":
        sources = {k: hashes[k] for k in HUMAN}
    else:
        sources = hashes[spec["model"]]
    index = cache / (
        "model-" + hashlib.sha256(encode.compact([spec, sources])).hexdigest() + ".json"
    )
    saved = read_index(index)
    texture = folder / (name + ".png")
    if (
        texture.is_file()
        and digest(texture) == saved.get("albedo")
        and cached_file(folder, saved.get("mesh"), ".smesh")
        and cached_file(folder, saved.get("rig"), ".srig")
    ):
        # Preserve authoring precision for a new clip baked against a warm mesh.
        rig = Rig(saved["names"], saved["parents"], np.asarray(saved["bind"]))
        if encode.rest(folder, rig) == saved["rig"]:
            return rig, saved["rig"], saved["mesh"]
    rig, parts = model(inputs, item)
    key = encode.rest(folder, rig)
    mesh = encode.geometry(folder, key, rig, parts, texture.name)
    index.write_bytes(
        encode.compact(
            dict(
                rig=key,
                mesh=mesh,
                albedo=digest(texture),
                names=rig.names,
                parents=rig.parents,
                bind=rig.bind.tolist(),
            )
        )
    )
    return rig, key, mesh


def plant_interval(window, frames):
    return (
        isinstance(window, list)
        and len(window) == 2
        and all(type(v) is int for v in window)
        and 0 <= window[0] < window[1] <= frames
    )


def load_recipe(path):
    """Expand paired takes before selecting, caching or loading any source.

    The suffix identifies the load-bearing leg, independent of turn sign.
    Contact ranges use [first, end) on the resampled, unmirrored take.
    """
    recipe = json.loads(path.read_text("utf8"))
    pairs = recipe.get("paired_clips", {})
    for name, pair in pairs.items():
        spec = dict(pair)
        leg = spec.pop("support", None)
        intervals = spec.pop("plants", None)
        frames = spec.get("frames")
        if (
            leg not in ("l", "r")
            or type(frames) is not int
            or frames < 2
            or not isinstance(intervals, list)
            or len(intervals) != 2
            or "mirror" in spec
            or "stance" in spec
            or spec.get("loop")
            or not all(plant_interval(window, frames) for window in intervals)
        ):
            raise ValueError(f"invalid paired take {name}")
        for side in ("l", "r"):
            key = f"{name}_{side}"
            if key in recipe["clips"]:
                raise ValueError(f"duplicate clip {key}")
            reflected = side != leg
            stance = {
                role: [a / frames, (b - a) / frames]
                for role, (a, b) in zip(
                    ("leg_l", "leg_r"), reversed(intervals) if reflected else intervals
                )
            }
            recipe["clips"][key] = dict(spec, mirror=reflected, stance=stance)
    for target in recipe["targets"].values():
        for name in target.pop("pairs", []):
            if name not in pairs:
                raise ValueError(f"unknown paired take {name}")
            for key in (f"{name}_l", f"{name}_r"):
                if key in target["clips"]:
                    raise ValueError(f"duplicate clip {key} in target")
                target["clips"].append(key)
    return recipe


def target_spec(recipe, name):
    """A different selection may reuse a target's model, profile and postures."""
    item = recipe["targets"][name]
    if "base" not in item:
        return item
    base = item["base"]
    if not base.isidentifier() or "base" in recipe["targets"][base]:
        raise ValueError("expected a simple base target")
    return {**recipe["targets"][base], **item}


def clip_spec(recipe, target, name):
    """Keep public slot names stable when a different character needs a different take."""
    return recipe["clips"][target.get("overrides", {}).get(name, name)]


def cook(args):
    recipe = load_recipe(args.recipe)
    profiles = recipe["profiles"]
    targets, files = {}, set()
    for name in args.targets or recipe["targets"]:
        if not name.isidentifier():
            raise ValueError(f"invalid target name {name}")
        item = target_spec(recipe, name)
        clips = [n for n in item["clips"] if not args.clips or n in args.clips]
        if not clips:
            continue
        targets[name] = item, clips
        files.update(clip_spec(recipe, item, n)["file"] for n in clips)
        if item["model"] == "makehuman":
            files.update(HUMAN)
        elif item["model"] != "primary":
            files.add(item["model"])
    if not targets or (
        args.clips and set(args.clips).difference(n for _, clips in targets.values() for n in clips)
    ):
        raise ValueError("no target consumes the requested selection")
    hashes = verify(args.inputs, files, args.fetch)
    folder = args.output
    folder.mkdir(parents=True, exist_ok=True)
    build_id = fingerprint()
    bridge = digest(HERE / "fbx.py")
    cache = args.inputs / "motion-cache" / build_id
    cache.mkdir(parents=True, exist_ok=True)
    selected = [clip_spec(recipe, item, k) for item, clips in targets.values() for k in clips]
    for name, (item, clips) in targets.items():
        rig, key, mesh = geometry(args.inputs, folder, cache, hashes, item.get("base", name), item)
        dst = profiles[item["profile"]]
        selection = {}
        for clip in clips:
            spec = clip_spec(recipe, item, clip)
            native = "motion_root" in item and (
                spec["file"] == item["model"] or spec["file"] in item.get("shared_rig", ())
            )
            src = profiles[spec["profile"]]
            posture = item.get("postures", {}).get(spec.get("posture"))
            data_hash = hashes[spec["file"]]
            token = hashlib.sha256(
                encode.compact([build_id, data_hash, spec, src, dst, key, posture, native])
            ).hexdigest()
            index = cache / (token + ".json")
            content = read_index(index).get("clip")
            if cached_file(folder, content, ".sclip"):
                selection[clip] = content
                print(name, clip, "reused", content[:12])
                continue
            motion = source(
                args.inputs / spec["file"],
                spec,
                args.inputs / "motion-cache" / bridge / data_hash,
                args.bpy,
                selected,
            )
            data = convert(motion, rig, src, dst, spec, posture, native=native)
            content = encode.animation(folder, key, rig, *data)
            selection[clip] = content
            index.write_bytes(encode.compact({"clip": content}))
            print(name, clip, len(data[0]), "frames", content[:12])
        chains = SkeletonProfile.resolve(rig, dst, item.get("sockets")).chains
        document = dict(version=1, rig=key, mesh=mesh, clips=selection, chains=chains)
        (folder / (name + ".json")).write_bytes(encode.compact(document) + b"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--recipe", type=Path, default=HERE / "recipes.json")
    parser.add_argument("--targets", nargs="+")
    parser.add_argument("--clips", nargs="+")
    parser.add_argument("--fetch", action="store_true", help="download missing pinned inputs")
    parser.add_argument("--bpy", type=Path, help="path to Python with bpy for FBX")
    cook(parser.parse_args())
