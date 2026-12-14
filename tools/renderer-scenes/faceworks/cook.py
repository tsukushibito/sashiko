"""Private FaceWorks input adapter. All positions and diffusion distances use metres."""
import json
from pathlib import Path
import sys

import cv2
import numpy as np
from PIL import Image
from shots import conditions
from optics import diffusion_table, lid_contact


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def geometry(path):
    p, n, t, indices, verts = [], [], [], [], {}
    with path.open(encoding="latin1") as obj:
        for line in obj:
            fields = line.split()
            if not fields:
                continue
            tag = fields[0]
            if tag in ("v", "vn", "vt"):
                {"v": p, "vn": n, "vt": t}[tag].append(tuple(map(float, fields[1:4])))
            if tag == "f":
                face = []
                for field in fields[1:]:
                    ip, it, inn = [int(i) - 1 for i in field.split("/")]
                    if min(ip, it, inn) < 0:
                        raise ValueError("expected positive OBJ indices")
                    u, v = t[it][:2]
                    key = p[ip] + n[inn] + (u, 1.0 - v)
                    face.append(verts.setdefault(key, len(verts)))
                for i in range(2, len(face)):
                    indices.append((face[0], face[i - 1], face[i]))
    v = np.asarray(list(verts))
    tri = np.asarray(indices, "<u4")
    pos, norm, uv = v[:, :3] * .01, unit(v[:, 3:6]), v[:, 6:8]
    a, b, c = tri.T
    e1, e2 = pos[b] - pos[a], pos[c] - pos[a]
    uv1, uv2 = uv[b] - uv[a], uv[c] - uv[a]
    det = uv1[:, 0] * uv2[:, 1] - uv1[:, 1] * uv2[:, 0]
    dpdu = unit((e1 * uv2[:, 1:] - e2 * uv1[:, 1:]) * np.sign(det[:, None]))
    tangent = np.zeros_like(pos)
    for vertex in tri.T:
        np.add.at(tangent, vertex, dpdu)
    tangent -= norm * (tangent * norm).sum(axis=1, keepdims=True)
    missing = np.linalg.norm(tangent, axis=1) < 1e-7
    fallback = np.eye(3)[np.abs(norm[missing]).argmin(axis=1)]
    tangent[missing] = np.cross(fallback, norm[missing])
    vertices = np.column_stack((pos, norm, unit(tangent), np.ones(len(v)), uv))
    area = np.linalg.norm(np.cross(e1, e2), axis=1)
    scale = np.sqrt(area.sum() / np.abs(det).sum())
    if not np.isfinite(vertices).all() or not 0 < scale < 10:
        raise ValueError(f"invalid mesh: {path}")
    return vertices.astype("<f4"), tri, scale


def curvature(vertices, tri, size):
    """Estimate inverse radii on welded geometry, then rasterize to UV space."""
    points, weld = np.unique(vertices[:, :3], axis=0, return_inverse=True)
    weld = weld.reshape(-1)
    faces = weld[tri]
    normals = np.zeros_like(points)
    np.add.at(normals, weld, vertices[:, 3:6])
    normals = unit(normals)
    i = faces.reshape(-1)
    j = np.roll(faces, 1, axis=1).reshape(-1)
    i, j = np.concatenate((i, j)), np.concatenate((j, i))
    distance = np.linalg.norm(points[i] - points[j], axis=1)
    change = np.linalg.norm(normals[i] - normals[j], axis=1)
    weights = np.bincount(i, distance)
    k = np.bincount(i, change) / np.maximum(weights, 1e-8)
    for _ in range(2):
        k = np.bincount(i, k[j] * distance) / np.maximum(weights, 1e-8)
    # sqrt encoding gives extra precision to the low curvature cheeks.
    values = np.rint(255 * np.sqrt(np.clip(k[faces].mean(axis=1) / 500, 0, 1)))
    atlas = np.zeros((1024, 1024), "uint8")
    coords = np.rint(vertices[:, 10:12] * 1024 - .5).astype("int32")
    for polygon, value in zip(coords[tri], values):
        cv2.fillConvexPoly(atlas, polygon, int(value))
    padded = cv2.dilate(atlas, np.ones((9, 9), "uint8"))
    atlas = cv2.GaussianBlur(np.where(atlas == 0, padded, atlas), (7, 7), 1.5)
    return cv2.resize(atlas, (size, size), interpolation=cv2.INTER_LINEAR)


def image(path):
    with Image.open(path) as img:
        return np.array(img.convert("RGBA"))


def linear(rgb):
    x = rgb.astype("f") / 255
    return np.where(x <= .04045, x / 12.92, ((x + .055) / 1.055) ** 2.4)


def srgb(x):
    return np.where(x <= .0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - .055)


def unorm(x):
    return np.rint(255 * x.clip(0, 1)).astype("uint8")


def mips(pixels, mode):
    yield pixels
    size = pixels.shape[0]
    while size > 1:
        size //= 2
        if mode == "srgb":
            # Convert and accumulate in rows to bound temporary memory on 4K maps.
            result = np.empty((size, size, 4), "uint8")
            for start in range(0, size, 64):
                block = pixels[2 * start:2 * (start + 64)]
                y = slice(start, start + len(block) // 2)
                rgb = cv2.resize(linear(block[:, :, :3]), (size, len(block)//2),
                                 interpolation=cv2.INTER_AREA)
                result[y, :, :3] = unorm(srgb(rgb))
                result[y, :, 3] = cv2.resize(block[:, :, 3], (size, len(block)//2),
                                             interpolation=cv2.INTER_AREA)
        else:
            result = cv2.resize(pixels, (size, size), interpolation=cv2.INTER_AREA)
            if mode == "normal":
                direction = unit(result[:, :, :3].astype("f") - 127.5)
                result[:, :, :3] = unorm(direction * .5 + .5)
        pixels = result
        yield pixels


def composite_eye(sclera, iris):
    """Static PBR control using the same default iris radius and pupil."""
    size = len(sclera)
    uv = (np.indices((size, size), dtype="f")[::-1].transpose(1, 2, 0) + .5) / size - .5
    radius = np.linalg.norm(uv, axis=2, keepdims=True)
    src = (1 - np.sqrt(np.maximum(0, 1 - radius / .230))) * .455
    coords = (uv * src / np.maximum(radius, 1e-6) + .5) * len(iris) - .5
    iris = cv2.remap(iris, coords, None, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE)
    a = np.clip((.230 - radius) * 30, 0, 1)
    a = a * a * (3 - 2 * a)
    return unorm(srgb(linear(sclera) * (1 - a) + linear(iris) * a))


class Package:
    def __init__(self, output):
        self.path = output
        self.path.mkdir(parents=True, exist_ok=True)
        self.meshes = {}
        self.maps = {}

    def texture(self, name, pixels, mode="srgb"):
        size = len(pixels)
        if pixels.shape != (size, size, 4) or size & (size - 1) or pixels.dtype != "uint8":
            raise ValueError(f"expected square power-of-two RGBA8 map: {name}")
        with (self.path / f"{name}.rgba").open("wb") as stream:
            for level in mips(pixels, mode):
                level.tofile(stream)
        self.maps[name] = dict(size=size, srgb=mode == "srgb")

    def mesh(self, name, path):
        vertices, tri, scale = geometry(path)
        pos = vertices[:, :3].astype("d")
        pivot = np.zeros(3)
        if name.startswith("eye"):
            # Fit the eyeball independently on each side, in head coordinates.
            matrix = np.column_stack((2 * pos, np.ones(len(pos))))
            pivot = np.linalg.lstsq(matrix, (pos * pos).sum(axis=1), rcond=None)[0][:3]
        with (self.path / f"{name}.mesh").open("wb") as stream:
            vertices.tofile(stream)
            tri.tofile(stream)
        self.meshes[name] = dict(vertices=len(pos), indices=tri.size, pivot=pivot.tolist(),
                                 metres_per_uv=float(scale))
        return vertices, tri

    def head(self, name, source, mesh, color, normal, deep, spec=None):
        vertices, tri = self.mesh(name, source / mesh)
        self.texture(name, image(source / color))
        detail = image(source / normal)
        detail[:, :, 3] = curvature(vertices, tri, len(detail))
        self.texture(name + "-normal", detail, "normal")
        transmission = image(source / deep)
        if spec:
            reflectance = linear(image(source / spec)[:, :, 0])
            transmission = cv2.resize(transmission, reflectance.shape)
            transmission[:, :, 3] = unorm(reflectance)
        else:
            transmission[:, :, 3] = round(255 * .05)
        self.texture(name + "-deep", transmission)
        return vertices, tri

    def build(self):
        ira, lee = Path("DigitalIra"), Path("LPSHead")
        head = self.head("ira", ira, "HumanHead.obj", "00_diffuse_albedo.bmp",
                  "00_specular_normal_tangent.bmp", "HumanHead_deepscatter.bmp",
                  "00_specular_albedo.bmp")
        self.head("lee", lee, "head.obj", "lambertian.jpg", "normal.bmp", "deepscatter.bmp")
        for side in ("L", "R"):
            self.mesh("eye" + side, ira / f"Eye{side}.obj")
            center = self.meshes["eye" + side]["pivot"]
            self.texture("contact" + side, lid_contact(head, center), "linear")
        self.texture("diffusion", diffusion_table(), "linear")
        for detail in ("brows", "lashes"):
            self.mesh(detail, ira / f"{detail.title()}.obj")
            self.texture(detail, image(ira / f"{detail}.dds"))
        sclera, iris = image(ira / "sclera_col.bmp"), image(ira / "iris.bmp")
        self.texture("sclera", sclera)
        self.texture("eye-normal", image(ira / "eyeballNormalMap.bmp"), "normal")
        self.texture("iris", iris)
        self.texture("eye", composite_eye(sclera, iris))
        metadata = dict(version=1, meshes=self.meshes, maps=self.maps, shots=list(conditions()))
        (self.path / "heads.json").write_text(json.dumps(metadata, indent=2), encoding="utf8")


if __name__ == "__main__":
    Package(Path(sys.argv[1])).build()
