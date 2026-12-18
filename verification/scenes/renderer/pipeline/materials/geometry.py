"""Generate the small glTF fixture. Keep binary geometry out of source control."""

import json
import numpy as np

TAU = np.pi * 2
# Model this as a tabletop study (one unit = one decimetre). At the
# scene viewer's 2 cm near plane, a distant sample at 12 m keeps enough
# depth precision to separate thin leaves and the sides of the plinth.
METRES = 0.1


def unit(a):
    return a / np.maximum(np.linalg.norm(a, axis=-1, keepdims=True), 1e-10)


class Scene:
    def __init__(self):
        self.groups = {}

    def grid(self, slot, pos, u, v, normal=None, tangent=None):
        dv, du = np.gradient(pos, axis=(0, 1))
        n = unit(np.cross(du, dv)) if normal is None else normal
        t = unit(du) if tangent is None else tangent
        # All charts are right-handed, including the X / -Z terrain projection.
        bit = np.ones_like(u)
        rows, columns = u.shape
        cells = np.arange(rows * columns).reshape(u.shape)[:-1, :-1, None]
        indices = (cells + [0, 1, columns, 1, columns + 1, columns]).flatten()
        uv = np.stack([u, v], axis=-1)
        attributes = np.concatenate([pos, n, t, bit[:, :, None], uv], axis=-1)
        self.groups.setdefault(slot, []).append((attributes.reshape(-1, 12), indices))

    def lathe(self, slot, center, radius, height, segments=96, normals=None):
        u, v = np.meshgrid(np.linspace(0, 1, segments + 1), np.linspace(0, 1, len(radius)))
        a = (u - 0.5) * TAU
        x, z = np.sin(a), np.cos(a)
        p = np.stack([x * radius, np.broadcast_to(height, a.T.shape).T, z * radius], axis=-1)
        t = np.stack([z, x * 0, -x], axis=-1)
        n = unit(p) if normals == "sphere" else None
        self.grid(slot, p + center, u, v, n, t)

    def sphere(self, slot, center, r):
        phi = np.linspace(-np.pi / 2, np.pi / 2, 65)
        self.lathe(
            slot,
            center,
            np.maximum(r * np.cos(phi), 0.0001)[:, None],
            r * np.sin(phi),
            128,
            "sphere",
        )

    def cylinder(self, slot, center, r, h, inlay=None):
        bevel = min(0.045, h * 0.18)
        radii = np.array(
            [
                0.0001,
                r - bevel * 1.2,
                r - bevel,
                r - bevel * 0.29,
                r,
                r,
                r - bevel * 0.29,
                r - bevel,
                r - bevel * 1.2,
                0.0001,
            ]
        )
        heights = [0, 0, 0, bevel * 0.29, bevel, h - bevel, h - bevel * 0.29, h, h, h]
        if inlay is None:
            self.lathe(slot, center, radii[:, None], heights)
            return
        # The brass band replaces part of the profile. Stacking a slightly
        # wider disc over the plinth creates depth ties in the distant view.
        low, high = h - 0.094, h - 0.072
        self.lathe(slot, center, radii[:6, None], [*heights[:5], low])
        self.lathe(inlay, center, radii[4:6, None], [low, high])
        self.lathe(slot, center, radii[4:, None], [high, *heights[5:]])

    def write(self, root, names):
        views, accessors, meshes = [], [], []
        buffer = bytearray()

        def add(a, kind, indices=False):
            data = a.astype("<u4" if indices else "<f4")
            views.append(dict(buffer=0, byteOffset=len(buffer), byteLength=data.nbytes))
            buffer.extend(data.tobytes())
            entry = dict(
                bufferView=len(views) - 1,
                componentType=5125 if indices else 5126,
                count=len(data),
                type=kind,
            )
            if kind == "VEC3":
                entry.update(min=data.min(axis=0).tolist(), max=data.max(axis=0).tolist())
            accessors.append(entry)
            return len(views) - 1

        for slot in range(len(names)):
            pieces = self.groups[slot]
            vertices = np.vstack([a for a, _ in pieces])
            offsets = np.cumsum([0] + [len(a) for a, _ in pieces])
            ids = np.concatenate([tri + i for (_, tri), i in zip(pieces, offsets)])
            uv = add(vertices[:, 10:12], "VEC2")
            attributes = dict(
                POSITION=add(vertices[:, :3], "VEC3"),
                NORMAL=add(vertices[:, 3:6], "VEC3"),
                TANGENT=add(vertices[:, 6:10], "VEC4"),
                TEXCOORD_0=uv,
                TEXCOORD_1=uv,
            )
            meshes.append(
                {
                    "primitives": [
                        dict(attributes=attributes, material=slot, indices=add(ids, "SCALAR", True))
                    ]
                }
            )
        mats = [{"name": name} for name in names]
        for row, (color, metal, rough) in zip(
            mats[-3:],
            [
                ([0.12, 0.15, 0.18, 1], 0, 0.63),
                ([0.035, 0.045, 0.059, 1], 0, 0.8),
                ([0.68, 0.42, 0.19, 1], 1, 0.34),
            ],
        ):
            row["pbrMetallicRoughness"] = dict(
                baseColorFactor=color, metallicFactor=metal, roughnessFactor=rough
            )
        doc = dict(
            asset={"version": "2.0"},
            scene=0,
            scenes=[{"nodes": list(range(len(meshes)))}],
            nodes=[{"mesh": i, "scale": [METRES] * 3} for i in range(len(meshes))],
            meshes=meshes,
            materials=mats,
            accessors=accessors,
            bufferViews=views,
            buffers=[dict(uri="gallery.bin", byteLength=len(buffer))],
        )
        (root / "gallery.bin").write_bytes(buffer)
        (root / "gallery.gltf").write_text(json.dumps(doc), encoding="utf-8")


def model(root, names):
    scene = Scene()
    # A sweep plus a raised rear row, all in one primitive per material.
    u, v = np.meshgrid(np.linspace(0, 1, 4), np.linspace(0, 1, 48))
    # Round the join between the seamless floor and the studio wall.
    bend = np.clip((v - 0.25) * 2, 0, 1) * np.pi / 2
    z = 6 - np.minimum(36 * v, 9) - 1.5 * np.sin(bend)
    y = 1.5 * (1 - np.cos(bend)) + np.maximum(v - 0.75, 0) * 26
    scene.grid(7, np.stack([u * 30 - 15, y, z], axis=-1), u, v)
    for row in range(2):
        z = 1.05 if row else -1.36
        h = 0.24 if row else 2.07
        for col in range(3):
            x = (col - 1) * (2.63 if row else 3.08)
            slot = row * 3 + col
            scene.cylinder(6, [x, 0, z], 1.067, h, inlay=8)
            if slot in (0, 1, 3):
                scene.sphere(slot, [x, h + 0.947, z], 0.95)
            if slot == 2:
                # A hanging, fluted swatch on a circular stand.
                u, v = np.meshgrid(np.linspace(0, 1, 161), np.linspace(0, 1, 36))
                a = TAU * (u - 0.5)
                warp = 10 * a + 1.25 * v + np.sin(v * 5)
                r = 0.88 - v * 0.30 + (0.13 - 0.038 * v) * np.sin(warp)
                height = v * 1.70 + 0.092 + (1 - v) * (0.057 * np.cos(warp) + 0.029 * np.sin(3 * a))
                pos = np.stack([r * np.sin(a), height, r * np.cos(a)], axis=-1)
                scene.grid(2, pos + [x, h, z], u, v)
                scene.cylinder(8, [x, h + 1.773, z], 0.695, 0.063)
            if slot == 4:
                # A low circular terrain sample with a broken silhouette.
                scene.cylinder(4, [x, h, z], 0.966, 0.31)
                u, v = np.meshgrid(np.linspace(0, 1, 145), np.linspace(0, 1, 72))
                a = TAU * (u - 0.5)
                r = 0.966 * (1 - 0.9999 * v)
                p, q = np.sin(a) * r, np.cos(a) * r

                def peak(cx, cz, spread):
                    return np.exp(-((p - cx) ** 2 + (q - cz) ** 2) * spread)

                ridges = 1.16 * peak(-0.23, -0.13, 5.7) + 0.89 * peak(0.35, -0.24, 7.1)
                strata = np.abs(np.sin(11 * p - 4 * q + 2 * np.sin(5 * q)))
                rough = np.cos(21 * q + 9 * p) + 0.65 * np.cos(32 * p + 26 * q)
                y = 0.31 + (1 - (r / 0.966) ** 3) * (
                    0.11 + ridges * (0.84 + 0.22 * strata + 0.032 * rough)
                )
                # Planar mapping avoids a normal-map singularity at the summit.
                pos = np.stack([p, y, q], axis=-1)
                dv, du = np.gradient(pos, axis=(0, 1))
                n = unit(np.cross(du, dv))
                t = unit(np.stack([n[:, :, 1], -n[:, :, 0], p * 0], axis=-1))
                scene.grid(4, pos + [x, h, z], 0.5 + 0.69 * p, 0.5 - 0.69 * q, n, t)
            if slot == 5:
                scene.cylinder(6, [x, h, z], 0.32, 0.34)
                for i in range(17):
                    u, v = np.meshgrid(np.linspace(0, 1, 12), np.linspace(0, 1, 18))
                    a = 2.40 * i
                    length = 1.28 + 0.39 * np.cos(i * 1.33)
                    spread = 0.28 + 0.62 * (i % 5) / 4
                    w = (u - 0.5) * 0.68
                    forward = v * spread * 1.12 + w * w * 0.76
                    y = 0.20 + length * v - spread * v * v * 0.67 + 0.095 * np.sin(v * 6 + a)
                    pos = np.stack(
                        [
                            np.cos(a) * w + np.sin(a) * forward,
                            y,
                            -np.sin(a) * w + np.cos(a) * forward,
                        ],
                        axis=-1,
                    )
                    scene.grid(5, pos + [x, h, z], u, v)
    scene.write(root, [*names, "plinth", "sweep", "brass"])
