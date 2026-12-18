"""Prepare the offline game directory. No runtime network access."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from urllib.request import Request, urlopen

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

import quiver
import sound

ROOT = Path(__file__).resolve().parents[3]
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
GAME = ROOT / "examples/echoes-of-the-valley"
# The repository owns this allowlist. The Rust contract test checks it against
# the cooker. Never derive filenames to publish from a prepared directory.
TREES = json.loads((ROOT / "crates/sashiko-vegetation/catalog.json").read_bytes())
TREE_GROUPS = [
    f"{s}-{h}" for s in TREES["species"] for h in TREES["habitats"]
] + TREES["stands"]
TREE_KEYS = [f"{name}-{i}" for name in TREE_GROUPS for i in range(len(TREES["seeds"]))]
CANOPIES = [f"{key}.canopy" for key in [*TREE_KEYS, "quiver"]]
# SCN2 stores two RGBA8 mip chains and 171 unpacked vertices.
CANOPY_BYTES = 24 + 8 * sum((384 >> mip)**2 for mip in range(5)) + 8 + 171*56 + 256*12


def valid_canopy(path):
    try:
        with path.open("rb") as file:
            return path.stat().st_size == CANOPY_BYTES and file.read(4) == b"SCN2"
    except OSError:
        return False


TREE_TEXTURES = [f"{s}-{m}" for s in TREES["species"] for m in TREES["maps"]]
TREE_MESHES = [
    f"{key}-{level}-{part}" for key in TREE_KEYS
    for level in range(len(TREES["triangles"])) for part in TREES["parts"]
] + [f"{key}-shadow" for key in TREE_KEYS]
HERBS = json.loads((ROOT / "crates/sashiko-vegetation/herbs.json").read_bytes())
HERB_KEYS = [
    (f"herb-{name}-{i}", seed, limits) for name, limits in HERBS["species"]
    for i, seed in enumerate(HERBS["seeds"])
]
HERB_MESHES = [f"{key}-{level}" for key, _, limits in HERB_KEYS
               for level, limit in enumerate(limits) if limit]
MOTION = ROOT / "tools/sashiko-asset-cook/python/motion"
sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook/python"))
import ibl_filter as ibl
sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook"))
from shaders import pack_agx
import desktop_package


# Reusing a prepared game directory must not pick up private or obsolete files.
WORLD_TEXTURES = [
    "bush", "trunk", "crown", "boulder", "cliff_side", "cliff_side-normal",
    "gravelly_sand", "gravelly_sand-normal", "ground", "ground-normal", "glyphs", "valley-fx", "mannequin",
    *TREE_TEXTURES, *HERBS["maps"],
]
WORLD_MESHES = [
    "bush", "leaves", "tips", "boulder", "ridge",
    *quiver.MESHES,
    *TREE_MESHES, *HERB_MESHES,
]

REGION_TILES = {
    "light": (b"VLI1", 365576),
    "ambient": (b"VAM1", 96008),
}


def generation(read):
    """Validate and list only the active files in a directory or package."""
    revision = read("current").decode("ascii").strip()
    if not re.fullmatch("[a-f0-9]{64}", revision):
        raise ValueError("invalid world revision")
    index = revision + "/index.json"
    raw = read(index)
    if hashlib.sha256(raw).hexdigest() != revision:
        raise ValueError("damaged world index")
    manifest = json.loads(raw)
    if manifest["version"] != 2:
        raise ValueError("unsupported world version")
    files = ["current", index]
    for chunk in manifest["chunks"]:
        x, z = chunk["cell"]
        layer = chunk["layer"]
        if (layer not in ("terrain", "placements", "biomes", "scatter")
                or not all(type(v) is int and 0 <= v <= 65535 for v in (x, z))):
            raise ValueError("invalid chunk address")
        name = f"{revision}/{x}-{z}-{layer}.bin"
        data = read(name)
        if (name in files or not data or len(data) != chunk["bytes"]
                or hashlib.sha256(data).hexdigest() != chunk["hash"]):
            raise ValueError(f"invalid world chunk {name}")
        files.append(name)
    if manifest.get("pages"):
        prefix = revision + "/surface/"
        directory = prefix + "pages.json"
        raw = read(directory)
        if hashlib.sha256(raw).hexdigest() != manifest["pages"]:
            raise ValueError("damaged virtual surface directory")
        files.append(directory)
        pages = json.loads(raw)
        if (pages["version"], pages["tiles"], pages["side"], pages["gutter"], pages["planes"]) != (
                1, manifest["grid"]["dimensions"], 128, 2, 2):
            raise ValueError("illegal virtual surface layout")
        width, height = pages["tiles"]
        hashes = iter(pages["hashes"])
        for mip in range((max(width, height) - 1).bit_length() + 1):
            for z in range(height):
                for x in range(width):
                    name = f"{prefix}{mip}-{x}-{z}.page"
                    data = read(name)
                    if len(data) != 128 * 128 * 8 or hashlib.sha256(data).hexdigest() != next(hashes, None):
                        raise ValueError(f"invalid virtual surface page {name}")
                    files.append(name)
            width, height = (width + 1) // 2, (height + 1) // 2
        if list(hashes):
            raise ValueError("unexpected virtual surface page")
    return revision, files


def fetch(cache, offline, only=None):
    cache.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in json.loads((GAME / "sources.json").read_text()).items():
        if only is not None and name not in only:
            continue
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


def write_mesh(out, name, vertices, indices):
    with (out / (name + ".mesh")).open("wb") as f:
        f.write(struct.pack("<II", len(vertices), indices.size))
        vertices.tofile(f)
        indices.astype("<u4").tofile(f)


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
    vertices = np.column_stack((p, n, uv)).astype("<f4")
    if model == "quiver_tree_01":
        for key, reduced, faces in quiver.levels(vertices, ids, name):
            write_mesh(out, key, reduced, faces)
            print(key, faces.size // 3, "triangles")
        return
    write_mesh(out, name, vertices, ids)
    if name == "boulder":
        # The far silhouette uses a spatially clustered copy of the same scan.
        _, groups = np.unique(np.rint(p * 16), axis=0, return_inverse=True)
        groups = groups.reshape(-1)
        first = np.unique(groups, return_index=True)[1]
        faces = groups[ids.reshape(-1, 3)]
        valid = (faces != np.roll(faces, 1, axis=1)).all(axis=1)
        coarse = faces[valid]
        write_mesh(out, "ridge", vertices[first], coarse)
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
        ("wild_rooibos_bush", 3, 0, "bush"),
        ("wild_rooibos_bush", 3, 1, "leaves"),
        ("wild_rooibos_bush", 3, 2, "tips"),
        ("namaqualand_boulder_02", 0, 0, "boulder"),
    ]:
        primitive(cache, out, model, index, part, name)
    for source, name in [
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
    terrain_palette(cache, out)


def valid_catalog(doc):
    """Match the typed Rust import checks before reusing cooked files."""
    if (not isinstance(doc, dict) or type(doc.get("version")) is not int
            or doc["version"] != TREES["version"]):
        return False
    rows = doc.get("prototypes")
    if not isinstance(rows, list) or len(rows) != len(TREE_KEYS):
        return False
    seeds, limits = TREES["seeds"], TREES["triangles"]
    minimum, maximum = TREES["radius_m"]
    for i, (key, row) in enumerate(zip(TREE_KEYS, rows)):
        if not isinstance(row, dict) or row.get("key") != key:
            return False
        seed, radius, counts = row.get("seed"), row.get("radius"), row.get("triangles")
        shadow = row.get("shadow_triangles")
        if type(shadow) is not int or not 1 <= shadow <= TREES["shadow_triangles"]:
            return False
        if type(seed) is not int or seed != seeds[i % len(seeds)]:
            return False
        if type(radius) not in (int, float) or not minimum <= radius <= maximum:
            return False
        if not isinstance(counts, list) or len(counts) != len(limits):
            return False
        for count, limit in zip(counts, limits):
            if type(count) is not int or not len(TREES["parts"]) <= count <= limit:
                return False
    return True


def valid_herbs(doc):
    if (not isinstance(doc, dict) or set(doc) != {"version", "prototypes"}
            or type(doc["version"]) is not int or doc["version"] != HERBS["version"]):
        return False
    rows = doc["prototypes"]
    if not isinstance(rows, list) or len(rows) != len(HERB_KEYS):
        return False
    minimum, maximum = HERBS["radius_m"]
    for row, (key, seed, limits) in zip(rows, HERB_KEYS):
        if (not isinstance(row, dict) or set(row) != {"key", "seed", "radius", "sizes"}
                or row["key"] != key or type(row["seed"]) is not int or row["seed"] != seed
                or type(row["radius"]) not in (int, float) or not minimum <= row["radius"] <= maximum):
            return False
        sizes = row["sizes"]
        if not isinstance(sizes, list) or len(sizes) != len(limits):
            return False
        for size, limit in zip(sizes, limits):
            if (not isinstance(size, list) or len(size) != 2
                    or any(type(n) is not int or not (3 if limit else 0) <= n <= limit * 3 for n in size)
                    or size[1] % 3):
                return False
    return True


def herbs_ready(out):
    try:
        doc = json.loads((out / "herbs.json").read_bytes())
    except (OSError, ValueError):
        return False
    return (valid_herbs(doc)
            and all((out / f"{m}.mesh").is_file() for m in HERB_MESHES)
            and all((out / f"{t}.rgba").is_file() for t in HERBS["maps"]))


def trees_ready(out):
    try:
        catalog = json.loads((out / "trees.json").read_bytes())
    except (OSError, ValueError):
        return False
    return (valid_catalog(catalog)
            and all(valid_canopy(out / key) for key in CANOPIES)
            and all((out / f"{m}.mesh").is_file() for m in TREE_MESHES)
            and all((out / f"{t}.rgba").is_file() for t in TREE_TEXTURES))


def trees(out, offline):
    """Reuse one baked catalog in the game and both review versions."""
    command = ["cargo", "run", "--quiet", "--locked", "--release", "--target-dir",
               str(TARGET), "-p", "sashiko-vegetation-studio", "--bin", "vegetation"]
    if offline:
        command.append("--offline")
    subprocess.run([*command, "--", "valley", "--out", str(out.resolve())],
                   cwd=ROOT, check=True)


def terrain_palette(cache, out):
    """Independent mips and wrapped borders for a 4x2 terrain atlas."""
    names = ["gravelly_sand", "cliff_side", "forrest_ground_03", "aerial_grass_rock", "snow_01"]
    # Match the old valley's sand and stone tints. Scale albedo in linear light.
    tints = [(0.86, 0.72, 0.54), (0.95, 0.74, 0.58), (0.91, 1, 0.83),
             (0.47, 1.06, 0.56), (0.91, 0.97, 1)]
    def load(name, normal):
        if normal:
            rgb = Image.open(cache / (name + "-normal.jpg")).convert("RGBA")
            rough = cache / (name + "-rough.jpg")
            rgb.putalpha(Image.open(rough).convert("L") if rough.exists() else 214)
            return rgb
        src = np.asarray(Image.open(cache / (name + ".jpg")).convert("RGB"), np.float32)
        tinted = src * np.power(tints[names.index(name)], 1 / 2.2)
        return Image.fromarray(np.rint(tinted).clip(0,255).astype(np.uint8)).convert("RGBA")
    for normal, output in [(False, "ground"), (True, "ground-normal")]:
        sources = [load(name, normal) for name in names]
        with (out / (output + ".rgba")).open("wb") as stream:
            stream.write(struct.pack("<III", 2048, 1024, 5))
            for side in [512, 256, 128, 64, 32]:
                gutter = side // 32
                inner = side - 2 * gutter
                atlas = np.zeros((side * 2, side * 4, 4), np.uint8)
                for i, source in enumerate(sources):
                    data = source.resize((inner, inner), Image.Resampling.BOX)
                    x, y = i % 4 * side, i // 4 * side
                    atlas[y:y+side, x:x+side] = np.pad(
                        np.asarray(data), ((gutter, gutter), (gutter, gutter), (0, 0)), mode="wrap")
                stream.write(atlas.tobytes())


def region_assets(out):
    """Bake local lighting."""
    probes = [np.fromfile(out / (name + ".hdr16"), dtype="<f2").reshape(-1, 4)
              for name in ("sky-light", "reflection")]
    for i in range(25):
        # Warmer dust at the western ruins, cool skylight towards the river.
        west = np.exp(-((i % 5 - .4) ** 2 + (i // 5 - 2.4) ** 2) / 1.4)
        east = np.exp(-((i % 5 - 3.6) ** 2 + (i // 5 - 2.1) ** 2) / 1.4)
        tint = [1. + .06 * (west - east), 1., 1. + .07 * (east - west), 1.]
        data = struct.pack("<4sI", b"VLI1", i)
        for pixels in probes:
            data += (pixels * tint).astype("<f2").tobytes()
        (out / f"light-{i:02}.tile").write_bytes(data)


def region_air(out):
    """Short circular room tones, no identifiable calls on a four-second loop."""
    bins = np.fft.rfftfreq(48000, 1/12000)
    for i in range(25):
        rng = np.random.default_rng(7206 + i)
        # Low wind through the canyon, leaf hiss along the western route.
        centre = (520, 930, 370, 235, 170)[i % 5]
        width = .56 + .1*(i//5)
        shape = np.exp(-.5*(np.log(np.maximum(bins, 1)/centre)/width)**2)
        samples = np.fft.irfft(shape*np.exp(2j*np.pi*rng.random(len(bins))))
        samples *= .0032 / samples.std()
        data = struct.pack("<4sI", b"VAM1", i) + (samples * 32767).astype("<i2").tobytes()
        (out / f"ambient-{i:02}.tile").write_bytes(data)


def effects(out):
    """Linear alpha sprites with straight white RGB for tinting by the emitter."""
    y, x = (np.indices((64, 64)) + 0.5) / 32 - 1
    r = x*x + y*y
    spark = np.exp(-r*6) * .48 + np.exp(-r*40) * .52
    noise = np.random.default_rng(487).random((9, 9))
    dust = np.maximum(0, 1-r)**2 * (.35 + .65 * cv2.resize(noise, (64, 64)))
    toe = (x/.33)**2 + ((y+.33)/.52)**2
    heel = (x/.27)**2 + ((y-.52)/.29)**2
    sole = np.clip((1-np.minimum(toe, heel))*3, 0, 1) * (.78+.22*np.cos(y*52))
    ribbon = np.maximum(0, 1-y*y)**2
    alpha = np.hstack((spark, dust, sole, ribbon))
    rgba = np.full((*alpha.shape, 4), 255, dtype=np.uint8)
    rgba[:, :, 3] = np.rint(alpha*255)
    texture(out, "valley-fx", Image.fromarray(rgba), False)
    shutil.copy(GAME / "vfx.json", out)
    shutil.copy(GAME / "postprocess.json", out)


def letters(out):
    # Atlas of the exact dialogue and labels used by this game.
    alphabet = ''.join(sorted(set(''.join(p.read_text(encoding="utf8") for p in
                                          (GAME / "src").rglob("*.rs")) + ''.join(map(chr, range(32, 127)))) - set("\n\r\t")))
    fontdir = ROOT / "crates/sashiko-ui/fonts"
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


def write_recipe(assets):
    """Share the active input list between local profiling and the Windows package."""
    recipe = assets / "package.json"
    revision, world_files = generation(lambda path: (assets / "world" / path).read_bytes())
    recipe.write_text(json.dumps({
        "version": 1, "mount": "valley",
        "files": ["boulder.rmat", "trees.json", "herbs.json", f"{revision}.forest", *CANOPIES, *sound.files(lambda name: (assets / name).read_bytes()),
                  *[f"{name}.mesh" for name in WORLD_MESHES],
                  *[f"{name}.rgba" for name in WORLD_TEXTURES],
                  "brdf.hdr16", "reflection.hdr16", "sky-light.hdr16", "agx-base.rgba16f", "alphabet.txt",
                  *[f"{kind}-{i:02}.tile" for kind in REGION_TILES for i in range(25)],
                  "LICENSE_OFL.txt", "sources.json", "CREDITS.txt", "vfx.json", "postprocess.json",
                  *desktop_package.shader_files(assets, "valley"), *["world/" + name for name in world_files]]
    }), encoding="utf-8")


def prepare(folder, offline, ui_only, mixamo_fbx=None):
    cache = folder / "source"
    out = folder / "game"
    out.mkdir(parents=True, exist_ok=True)
    desktop_package.shaders(out, "valley")
    if not ui_only:
        fetch(cache, offline)
        cook(cache, out)
        region_assets(out)
    if not ui_only or any(not (out / f"{key}.mesh").is_file() for key in quiver.MESHES):
        if ui_only:
            # Migrate old single-level directories from the verified local scan.
            fetch(cache, True, {"quiver_tree_01.gltf", "quiver_tree_01.bin"})
        for index, part in enumerate(quiver.TARGETS):
            primitive(cache, out, "quiver_tree_01", 0, index, part)
    if not ui_only or not trees_ready(out) or not herbs_ready(out):
        trees(out, offline)
    letters(out)
    effects(out)
    region_air(out)
    sound.prepare(GAME / "sound/banks", out)
    # The bundled model uses a flat palette. Mip filtering would mix unrelated swatches.
    with Image.open(GAME / "characters/valley.png") as image:
        texture(out, "mannequin", image.convert("RGBA"), mips=False)
    if mixamo_fbx is not None:
        subprocess.run([
            sys.executable, str(MOTION / "prepare_traveller.py"), "--assets", str(out),
            "--mixamo-fbx", str(mixamo_fbx), "--inputs", str(cache),
            *(["--offline"] if offline else []),
        ], check=True)
    # Measure the mip chains that the game actually uploads, including on
    # a partial refresh so material edits cannot leave a stale distant level.
    subprocess.run([
        "cargo", "run", "--locked", "--quiet", "--target-dir", str(TARGET),
        "-p", "sashiko-asset-cook", *(["--offline"] if offline else []),
        "--", "material", str(GAME / "materials/boulder.material.json"),
        str(out.resolve()), str(out.resolve() / "boulder.rmat"),
    ], cwd=ROOT, check=True)
    shutil.copy(GAME / "sources.json", out)
    shutil.copy(GAME / "CREDITS.txt", out)
    command = ["cargo", "run", "--locked", "--quiet", "--target-dir", str(TARGET),
               "-p", GAME.name, "--features", "review-cli", "--bin", "valley-review"]
    if offline:
        command.append("--offline")
    subprocess.run([*command, "--", "prepare", "--assets", str(out.resolve())], cwd=ROOT, check=True)
    write_recipe(out)
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--ui-only", action="store_true", help="reuse existing cooked models and lighting")
    parser.add_argument("--run", action="store_true")
    parser.add_argument("--mixamo-fbx", type=Path, help="optional local Erika Archer comparison")
    args = parser.parse_args()
    out = prepare(args.folder.resolve(), args.offline, args.ui_only, args.mixamo_fbx)
    if args.run:
        subprocess.run(["cargo", "run", "--locked", "--release", "-p", "echoes-of-the-valley",
                        "--features", "desktop", "--", "--assets", str(out),
                        *(["--local-traveller"] if args.mixamo_fbx else [])], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
