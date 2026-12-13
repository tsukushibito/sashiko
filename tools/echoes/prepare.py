"""Prepare the offline game directory. No build script or runtime network access."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from urllib.request import Request, urlopen

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
GAME = ROOT / "examples/echoes-of-the-valley"
sys.path.insert(0, str(ROOT / "tools"))
from bistro import ibl
from shaders import pack_agx


def fetch(cache, offline):
    cache.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in json.loads((GAME / "sources.json").read_text()).items():
        target = cache / name
        if target.exists() and hashlib.sha256(target.read_bytes()).hexdigest() == digest:
            continue
        if offline:
            raise ValueError(f"Missing or damaged cached asset {name}")
        print("Downloading", name, flush=True)
        request = Request(url, headers={"User-Agent": "Sashiko/Echoes (https://github.com/tsukushibito/sashiko)"})
        with urlopen(request, timeout=120) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Source has changed: {name}")
        target.write_bytes(data)


def primitive(cache, out, model, index, part, name):
    """Read only the pinned, tightly packed glTF streams used for this scene."""
    doc = json.loads((cache / (model + ".gltf")).read_bytes())
    data = (cache / (model + ".bin")).read_bytes()
    node = doc["nodes"][index]
    prim = doc["meshes"][node["mesh"]]["primitives"][part]

    def stream(i, width):
        a = doc["accessors"][i]
        view = doc["bufferViews"][a["bufferView"]]
        if "byteStride" in view or view["buffer"] != 0:
            raise ValueError("unexpected stream layout")
        fmt = {5126: "<f4", 5125: "<u4", 5123: "<u2"}[a["componentType"]]
        return np.frombuffer(data, fmt, a["count"] * width,
                             view.get("byteOffset", 0) + a.get("byteOffset", 0)).reshape(-1, width)

    fields = prim["attributes"]
    p = stream(fields["POSITION"], 3)
    n = stream(fields["NORMAL"], 3)
    uv = stream(fields["TEXCOORD_0"], 2)
    ids = stream(prim["indices"], 1)
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    rotation = np.eye(3) + 2 * (w * skew + skew @ skew)
    m = rotation @ np.diag(node.get("scale", [1, 1, 1]))
    p = p @ m.T
    n = n @ np.linalg.inv(m)
    with (out / (name + ".mesh")).open("wb") as f:
        f.write(struct.pack("<II", len(p), len(ids)))
        np.column_stack((p, n, uv)).astype("<f4").tofile(f)
        ids.astype("<u4").tofile(f)
    if name == "boulder":
        # The far silhouette uses a spatially clustered copy of the same scan.
        _, groups = np.unique(np.rint(p * 16), axis=0, return_inverse=True)
        groups = groups.reshape(-1)
        first = np.unique(groups, return_index=True)[1]
        faces = groups[ids.reshape(-1, 3)]
        valid = (faces != np.roll(faces, 1, axis=1)).all(axis=1)
        coarse = faces[valid]
        with (out / "ridge.mesh").open("wb") as f:
            f.write(struct.pack("<II", len(first), coarse.size))
            np.column_stack((p[first], n[first], uv[first])).astype("<f4").tofile(f)
            coarse.astype("<u4").tofile(f)
    print(name, len(ids) // 3, np.round(np.ptp(p, axis=0), 2))


def texture(out, name, image, mips=True):
    with (out / (name + ".rgba")).open("wb") as f:
        count = max(image.size).bit_length() if mips else 1
        f.write(struct.pack("<III", *image.size, count))
        for _ in range(count):
            f.write(image.tobytes())
            if count > 1:
                image = image.resize(tuple(max(1, v // 2) for v in image.size), Image.Resampling.BOX)


def environment(cache, out):
    hdr = cv2.imdecode(np.frombuffer((cache / "goegap.hdr").read_bytes(), np.uint8), cv2.IMREAD_UNCHANGED)
    pixels = np.clip(hdr[:, :, ::-1].astype(np.float64), 0, 4)
    for name, levels in [
        ("sky-light", [ibl.irradiance(pixels, 64, 32, 256)]),
        ("reflection", ibl.prefilter(pixels, 256, 128, 128)[:5]),
        ("brdf", [ibl.brdf_lut(128, 128, 128)]),
    ]:
        (out / (name + ".hdr16")).write_bytes(ibl.rgba16_bytes(levels))
    pack_agx.pack((cache / "agx.cube").read_bytes(), out / "agx-base.rgba16f")


def cook(cache, out):
    environment(cache, out)
    for model, index, part, name in [
        ("flower_gazania", 4, 0, "daisy"),
        ("flower_heliophila", 2, 0, "blue"),
        ("wild_rooibos_bush", 3, 0, "bush"),
        ("wild_rooibos_bush", 3, 1, "leaves"),
        ("wild_rooibos_bush", 3, 2, "tips"),
        ("namaqualand_boulder_02", 0, 0, "boulder"),
        ("quiver_tree_01", 0, 0, "trunk"),
        ("quiver_tree_01", 0, 1, "crown"),
    ]:
        primitive(cache, out, model, index, part, name)
    for source, name in [
        ("flower_gazania", "daisy"), ("flower_heliophila", "blue"),
        ("wild_rooibos_bush", "bush"), ("quiver_tree_01_trunk", "trunk"),
        ("quiver_tree_01_leaf", "crown"), ("namaqualand_boulder_02", "boulder"),
    ]:
        image = Image.open(cache / (source + "_diff_1k.jpg")).convert("RGBA")
        alpha = cache / (source + "-alpha.jpg")
        if alpha.exists():
            image.putalpha(Image.open(alpha).convert("L"))
        texture(out, name, image)
    for name in ["cliff_side", "cliff_side-normal", "gravelly_sand", "gravelly_sand-normal"]:
        texture(out, name, Image.open(cache / (name + ".jpg")).convert("RGBA"))
    texture(out, "sky", Image.open(cache / "goegap.jpg").resize((4096, 2048)).convert("RGBA"))


def vegetation(out):
    """Bake local XZ scatter positions, in two fixed-size layers per 100 m cell."""
    for i in range(25):
        rng = np.random.Generator(np.random.PCG64(1573 + i))
        uv = rng.integers(0, 65536, (65536, 2), dtype=np.uint16)
        x, z = (uv.T * (100.0 / 65536.0))
        x += i % 5 * 100 - 250
        z += i // 5 * 100 - 250
        trail = np.abs(np.abs(x) - (194 - z))
        field = np.cos(x * .08) + np.sin(z * .12)
        patches = np.sin(x * .17 + z * .14) + .55 * np.sin(z * .4)
        # Short grass on the path, long swathes of flowers along its margins.
        clear = (np.abs(x) > 2.5) & (trail > 1.2) & ((np.abs(x - 160) > 20) | (np.abs(z - 10) > 8))
        blades = uv[clear & (field > -.45)][:4800]
        flowers = uv[clear & ((trail < 14) | (patches > .83))][:400]
        if len(blades) != 4800 or len(flowers) != 400:
            raise ValueError(f"scatter exhausted in cell {i}")
        data = struct.pack("<4sI", b"VLY1", i) + np.vstack((blades, flowers)).astype("<u2").tobytes()
        (out / f"meadow-{i:02}.tile").write_bytes(data)


def letters(out):
    # Atlas of the exact dialogue and labels used by this game.
    alphabet = ''.join(sorted(set(''.join(p.read_text(encoding="utf8") for p in
                                          (GAME / "src").rglob("*.rs")) + ''.join(map(chr, range(32, 127)))) - set("\n\r\t")))
    fontdir = ROOT / "examples/renderer-scenes/assets/gui"
    font = ImageFont.truetype(str(fontdir / "NotoSansJP-Regular.otf"), 48)
    atlas = Image.new("RGBA", (2048, 2048))
    if len(alphabet) > 1024:
        raise ValueError("font atlas capacity")
    draw = ImageDraw.Draw(atlas)
    for i, c in enumerate(alphabet):
        draw.text((i % 32 * 64 + 32, i // 32 * 64 + 32), c, font=font, anchor="mm", fill="white")
    mask = atlas.getchannel("A")
    texture(out, "glyphs", Image.merge("RGBA", (mask,) * 4), False)
    (out / "alphabet.txt").write_text(alphabet, encoding="utf8")
    shutil.copy(fontdir / "LICENSE_OFL.txt", out)


def prepare(folder, offline, ui_only):
    cache = folder / "source"
    out = folder / "game"
    out.mkdir(parents=True, exist_ok=True)
    if not ui_only:
        fetch(cache, offline)
        cook(cache, out)
        vegetation(out)
    letters(out)
    for backend in ("d3d12", "vulkan"):
        renderer = ROOT / "crates/sashiko-renderer"
        dest = out / "shaders" / backend
        shutil.copytree(renderer / "standard-shaders" / backend, dest, dirs_exist_ok=True)
        for file in (renderer / "tests/fixtures/shaders" / backend).glob("canvas*.frag.*"):
            shutil.copy(file, dest)
    shutil.copy(GAME / "sources.json", out)
    shutil.copy(GAME / "CREDITS.txt", out)
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--ui-only", action="store_true", help="reuse existing cooked models and lighting")
    parser.add_argument("--run", action="store_true")
    args = parser.parse_args()
    out = prepare(args.folder.resolve(), args.offline, args.ui_only)
    if args.run:
        subprocess.run(["cargo", "run", "--locked", "--release", "-p", "echoes-of-the-valley",
                        "--features", "desktop", "--", "--assets", str(out)], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
