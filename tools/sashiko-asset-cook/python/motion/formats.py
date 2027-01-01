"""Offline BVH and self-contained glTF 2 import. Use fbx.py for FBX."""

import io
import json
import struct

import numpy as np
from scipy.spatial.transform import Rotation, Slerp

from scene import Motion, Rig, apply, transpose, yaw


def bvh(text, scale=0.01, section=None):
    hierarchy, rows = text.split("MOTION", 1)
    names, parents, offsets, channels, stack = [], [], [], [], []
    pending = None
    for line in hierarchy.splitlines():
        words = line.split()
        if not words:
            continue
        if words[0] in ("ROOT", "JOINT"):
            pending = len(names)
            names.append(words[1])
            parents.append(stack[-1] if stack else None)
        elif words[0] == "End":
            pending = None
        elif words[0] == "{":
            stack.append(pending)
        elif words[0] == "}":
            stack.pop()
        elif words[0] == "OFFSET" and stack[-1] is not None:
            offsets.append(np.array(words[1:], float) * scale)
        elif words[0] == "CHANNELS":
            fields = words[2:]
            if int(words[1]) != len(fields) or stack[-1] != len(channels):
                raise ValueError("invalid BVH channel order or width")
            if len(stack) == 1:
                if fields[:3] != ["Xposition", "Yposition", "Zposition"]:
                    raise ValueError("expected XYZ root position channels")
                fields = fields[3:]
            if len(fields) != 3 or set(fields) != {"Xrotation", "Yrotation", "Zrotation"}:
                raise ValueError("expected three BVH rotation channels per joint")
            channels.append("".join(x[0] for x in fields))
    if stack or len(channels) != len(names) or len(offsets) != len(names):
        raise ValueError("incomplete BVH hierarchy")
    header, timing, data = rows.strip().split("\n", 2)
    frames = np.loadtxt(io.StringIO(data), ndmin=2)
    if frames.shape != (int(header.split()[-1]), 3 + 3 * len(names)):
        raise ValueError("invalid BVH frame count or channel width")
    # Estimate the bind height from the entire recording even for a short take.
    # Building rotation matrices and world poses only needs selected samples.
    height = np.median(frames[:, 1] * scale)
    if section is not None:
        start, end = section
        if not 0 <= start <= end < len(frames):
            raise ValueError("motion trim outside source")
        frames = frames[start : end + 1]
    hz = round(1 / float(timing.split()[-1]))
    bind = np.array(offsets)
    for i, p in enumerate(parents):
        if p is not None:
            bind[i] += bind[p]
    rig = Rig(names, parents, bind)
    rotations = np.empty((len(frames), len(names), 3, 3))
    for i, order in enumerate(channels):
        local = Rotation.from_euler(
            order, frames[:, 3 + i * 3 : 6 + i * 3], degrees=True
        ).as_matrix()
        rotations[:, i] = local if parents[i] is None else rotations[:, parents[i]] @ local
    pos = rig.fk(rotations) + frames[:, None, :3] * scale
    # BVH root offsets are often zero. Its height comes from the translation channel.
    if abs(rig.bind[0, 1]) < 1e-6:
        bind[:, 1] += height + rig.bind[0, 1]
        rig = Rig(names, parents, bind)
    return Motion(rig, pos, rotations, hz)


def _segments(data):
    magic, version, size = struct.unpack_from("<4sII", data)
    if (magic, version, size) != (b"glTF", 2, len(data)):
        raise ValueError("expected a complete GLB v2")
    pos = 12
    while pos < size:
        length, tag = struct.unpack_from("<I4s", data, pos)
        pos += 8
        if length > size - pos:
            raise ValueError("short GLB chunk")
        yield tag, data[pos : pos + length]
        pos += length


class Glb:
    def __init__(self, data, scale=1.0, turn=0.0):
        chunks = dict(_segments(data))
        self.doc = json.loads(chunks[b"JSON"])
        self.binary = chunks[b"BIN\0"]
        self.scale = scale
        self.turn = yaw(turn)
        nodes = self.doc["nodes"]
        self.nodes = nodes
        parents = {}
        for i, node in enumerate(nodes):
            for child in node.get("children", []):
                if child in parents:
                    raise ValueError("multiple node parents")
                parents[child] = i
        order = [i for i in range(len(nodes)) if i not in parents]
        for i in order:
            order.extend(nodes[i].get("children", []))
        if len(order) != len(nodes):
            raise ValueError("cyclic hierarchy")
        self.order = order
        self.parents = [order.index(parents[i]) if i in parents else None for i in order]
        slots = {n: i for i, n in enumerate(order)}
        self.rest = self.world(None, None)
        if len(self.doc.get("skins", [])) > 1:
            raise ValueError("split GLB files with multiple skins before cooking")
        joints = self.doc.get("skins", [{}])[0].get("joints", order)
        self.bones = sorted(slots[n] for n in joints)
        bones = set(self.bones)
        indices = {order[i]: j for j, i in enumerate(self.bones)}
        chain = []
        for i in self.bones:
            p = self.parents[i]
            while p is not None and p not in bones:
                p = self.parents[p]
            chain.append(None if p is None else indices[order[p]])
        self.rig = Rig(
            [nodes[order[i]].get("name", str(i)) for i in self.bones],
            chain,
            self.rest[0][0, self.bones],
        )

    def view(self, index):
        v = self.doc["bufferViews"][index]
        offset = v.get("byteOffset", 0)
        if v["buffer"] or offset < 0 or not 0 <= v["byteLength"] <= len(self.binary) - offset:
            raise ValueError("invalid GLB buffer view")
        return memoryview(self.binary)[offset : offset + v["byteLength"]]

    def accessor(self, index):
        a = self.doc["accessors"][index]
        if "sparse" in a:
            raise ValueError("expand sparse accessors before cooking")
        width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[a["type"]]
        dtype = np.dtype({5126: "<f4", 5125: "<u4", 5123: "<u2", 5121: "u1"}[a["componentType"]])
        stride = self.doc["bufferViews"][a["bufferView"]].get("byteStride", dtype.itemsize * width)
        values = np.ndarray(
            (a["count"], width),
            dtype,
            self.view(a["bufferView"]),
            a.get("byteOffset", 0),
            strides=(stride, dtype.itemsize),
        )
        return values / np.iinfo(dtype).max if a.get("normalized") else values

    def world(self, tracks, times):
        n = len(times) if times is not None else 1
        pos = np.empty((n, len(self.order), 3))
        rot = np.empty((n, len(self.order), 3, 3))
        scale = np.empty_like(pos)
        for slot, node_id in enumerate(self.order):
            node = self.nodes[node_id]
            if "matrix" in node:
                raise ValueError("decompose node matrices to TRS before cooking")
            tr = node.get("translation", [0.0, 0.0, 0.0])
            r = Rotation.from_quat(node.get("rotation", [0, 0, 0, 1])).as_matrix()
            s = np.array(node.get("scale", [1.0, 1.0, 1.0]))
            if tracks:
                tr = tracks.get((node_id, "translation"), tr)
                r = tracks.get((node_id, "rotation"), r)
                s = tracks.get((node_id, "scale"), s)
            p = self.parents[slot]
            parent_r = self.turn if p is None else rot[:, p]
            parent_s = self.scale if p is None else scale[:, p]
            origin = 0.0 if p is None else pos[:, p]
            pos[:, slot] = origin + apply(parent_r, np.asarray(tr) * parent_s)
            rot[:, slot] = parent_r @ r
            scale[:, slot] = parent_s * s
        return pos, rot, scale

    def animation(self, name=None, hz=60):
        actions = self.doc["animations"]
        action = actions[0] if name is None else next(a for a in actions if a["name"] == name)
        duration = max(float(self.accessor(s["input"])[-1, 0]) for s in action["samplers"])
        times = np.linspace(0, duration, round(duration * hz) + 1)
        tracks = {}
        for channel in action["channels"]:
            target = channel["target"]
            path = target["path"]
            sampler = action["samplers"][channel["sampler"]]
            mode = sampler.get("interpolation", "LINEAR")
            if mode not in ("LINEAR", "STEP"):
                raise ValueError("resample curved GLB tracks before cooking")
            keys = self.accessor(sampler["input"])[:, 0]
            values = self.accessor(sampler["output"])
            t = times.clip(keys[0], keys[-1])
            if mode == "STEP" or len(keys) == 1:
                samples = values[np.searchsorted(keys, t, side="right") - 1]
                if path == "rotation":
                    samples = Rotation.from_quat(samples).as_matrix()
            elif path == "rotation":
                samples = Slerp(keys, Rotation.from_quat(values))(t).as_matrix()
            else:
                samples = np.stack([np.interp(t, keys, v) for v in values.T], -1)
            tracks[target["node"], path] = samples
        p, r, s = self.world(tracks, times)
        if not np.allclose(s[:, self.bones], self.rest[2][:, self.bones], atol=2e-4):
            raise ValueError("animated scale is unsupported for skeletal retargeting")
        return Motion(
            self.rig,
            p[:, self.bones],
            r[:, self.bones] @ transpose(self.rest[1][:, self.bones]),
            hz,
        )
