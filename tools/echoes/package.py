"""Build and verify the playable Windows x64 sample. Never uploads it."""
import argparse
from hashlib import sha256
import re
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

from prepare import (
    GAME, ROOT, TARGET, CANOPIES, CANOPY_BYTES, TREES, TREE_KEYS, TREE_MESHES, TREE_TEXTURES,
    HERBS, HERB_MESHES, prepare, valid_catalog, valid_herbs,
)
import desktop_package
import package_game
import quiver
import sound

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
    if sha256(raw).hexdigest() != revision:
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
                or sha256(data).hexdigest() != chunk["hash"]):
            raise ValueError(f"invalid world chunk {name}")
        files.append(name)
    if manifest.get("pages"):
        prefix = revision + "/surface/"
        directory = prefix + "pages.json"
        raw = read(directory)
        if sha256(raw).hexdigest() != manifest["pages"]:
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
                    if len(data) != 128 * 128 * 8 or sha256(data).hexdigest() != next(hashes, None):
                        raise ValueError(f"invalid virtual surface page {name}")
                    files.append(name)
            width, height = (width + 1) // 2, (height + 1) // 2
        if list(hashes):
            raise ValueError("unexpected virtual surface page")
    return revision, files


def check_herbs(reader):
    doc = json.loads(reader.read("valley/herbs.json"))
    if not valid_herbs(doc):
        raise ValueError("unexpected ground cover catalog")
    for row in doc["prototypes"]:
        for level, (vertices, indices) in enumerate(row["sizes"]):
            if not vertices:
                continue
            name = f"valley/{row['key']}-{level}.mesh"
            with reader.open(name) as mesh:
                header = mesh.read(8)
            if (header != struct.pack("<II", vertices, indices)
                    or reader.getinfo(name).file_size != 8 + vertices * HERBS["stride"] + indices * 4):
                raise ValueError(f"invalid ground cover mesh {name}")
    for key in HERBS["maps"]:
        name = f"valley/{key}.rgba"
        side = 512 if key.endswith("-detail") else 1024
        with reader.open(name) as image:
            header = image.read(12)
        if (header != struct.pack("<III", side, side, side.bit_length())
                or reader.getinfo(name).file_size != 12 + 4 * (4 * side * side - 1) // 3):
            raise ValueError(f"invalid ground cover texture {name}")


def tree_triangles(reader, name, stride):
    with reader.open(name) as mesh:
        vertices, indices = struct.unpack("<II", mesh.read(8))
    size = 8 + vertices * stride + indices * 4
    if not vertices or not indices or indices % 3 or reader.getinfo(name).file_size != size:
        raise ValueError(f"invalid tree mesh {name}")
    return indices // 3


def check_tree_meshes(reader, prototypes):
    declared = {p["key"]: p for p in prototypes}
    # Cooked procedural vertices carry an encoded tangent frame. The scan
    # keeps the same full float position / normal / UV streams as the rocks.
    for key in [*TREE_KEYS, "quiver"]:
        totals = []
        parts, stride = (quiver.TARGETS, 32) if key == "quiver" else (TREES["parts"], TREES["stride"])
        for level, limit in enumerate(TREES["triangles"]):
            triangles = 0
            for part in parts:
                name = f"valley/{key}-{level}-{part}.mesh"
                triangles += tree_triangles(reader, name, stride)
            if triangles > limit:
                raise ValueError(f"{key} LOD{level} exceeds {limit} triangles")
            totals.append(triangles)
        if key == "quiver":
            continue
        shadow = tree_triangles(reader, f"valley/{key}-shadow.mesh", stride)
        if (shadow > TREES["shadow_triangles"] or shadow != declared[key]["shadow_triangles"]
                or totals != declared[key]["triangles"]):
            raise ValueError(f"tree catalog triangle counts do not match {key}")


def check_forest(reader, revision):
    # The archive directory pins both the active world and the exact atlas
    # bytes. Verify every lazy page while building the distribution.
    data = reader.read(f"valley/{revision}.forest")
    if len(data) < 40 or data[:4] != b"SFR1":
        raise ValueError("invalid forest archive")
    offset = 40 + int.from_bytes(data[4:8], "little")
    if offset > len(data) or sha256(data[40:offset]).digest() != data[8:40]:
        raise ValueError("damaged forest directory")
    directory = json.loads(data[40:offset])
    required = directory.get("required")
    if (directory["revision"] != revision or not directory["nodes"]
            or len(directory["prototypes"]) != len(CANOPIES)
            or not isinstance(required, list) or len(required) != len(CANOPIES)
            or any(type(flag) is not bool for flag in required)):
        raise ValueError("forest generation mismatch")
    for key, prototype in zip(CANOPIES, directory["prototypes"]):
        if sha256(reader.read("valley/" + key)).hexdigest() != prototype["digest"]:
            raise ValueError(f"forest prototype changed: {key}")
    for node in directory["nodes"]:
        page = node["page"]
        end = offset + page["size"]
        if (page["size"] < 0 or page["size"] % 48 or end > len(data)
                or sha256(data[offset:end]).hexdigest() != page["hash"]):
            raise ValueError("corrupt forest page")
        population = 0
        for start in range(offset, end, 48):
            prototype = int.from_bytes(data[start + 12:start + 16], "little")
            members = int.from_bytes(data[start + 44:start + 48], "little")
            if prototype >= len(required) or not required[prototype] or not members:
                raise ValueError("invalid forest placement")
            population += members
        if population != node["population"]:
            raise ValueError("invalid forest population")
        offset = end
    if offset != len(data):
        raise ValueError("trailing forest bytes")


def check(reader, expected):
    audio = sound.files(lambda key: reader.read("valley/" + key))
    if {"valley/"+name for name in audio} != {p for p in expected if p.startswith("valley/audio/")}:
        raise ValueError("unexpected audio clips")
    prefix = "valley/world/"
    revision, files = generation(lambda path: reader.read(prefix + path))
    if {p for p in expected if p.endswith(".forest")} != {f"valley/{revision}.forest"}:
        raise ValueError("package must contain exactly the active forest")
    check_forest(reader, revision)
    if {prefix + f for f in files} != {f for f in expected if f.startswith(prefix)}:
        raise ValueError("package must contain exactly the active world")
    if "balanced" not in json.loads(reader.read("valley/postprocess.json")):
        raise ValueError("missing post-processing profile")
    effects = json.loads(reader.read("valley/vfx.json"))
    if effects.get("atlas") != "valley-fx" or "valley/valley-fx.rgba" not in expected:
        raise ValueError("missing VFX atlas")
    if (any(p.startswith(("valley/traveller", "traveller-tools/")) or p.lower().endswith(
            (".fbx", ".sclip", ".srig", ".smesh")) for p in expected)
            or "valley/CREDITS.txt" not in expected):
        raise ValueError("local traveller data in package or missing credits")
    trees = json.loads(reader.read("valley/trees.json"))
    if not valid_catalog(trees):
        raise ValueError("unexpected tree catalog")
    for suffix, names in (("mesh", WORLD_MESHES), ("rgba", WORLD_TEXTURES)):
        if {p for p in expected if p.endswith("." + suffix)} != {
                f"valley/{name}.{suffix}" for name in names}:
            raise ValueError(f"unexpected set of world {suffix} files")
    if {p for p in expected if p.endswith(".canopy")} != {"valley/" + k for k in CANOPIES}:
        raise ValueError("unexpected forest canopy set")
    for file in CANOPIES:
        path = "valley/" + file
        with reader.open(path) as stream:
            if stream.read(4) != b"SCN2" or reader.getinfo(path).file_size != CANOPY_BYTES:
                raise ValueError(f"invalid tree canopy {file}")
    check_tree_meshes(reader, trees["prototypes"])
    check_herbs(reader)
    for i in range(25):
        for kind, (magic, size) in REGION_TILES.items():
            name = f"valley/{kind}-{i:02}.tile"
            if name not in expected or reader.getinfo(name).file_size != size:
                raise ValueError(f"missing or incomplete region asset {name}")
            with reader.open(name) as file:
                if file.read(8) != magic + i.to_bytes(4, "little"):
                    raise ValueError(f"invalid region address {name}")
    for api, suffix in [("d3d12", "dxil"), ("vulkan", "spv")]:
        for shader in ("output/tone_neutral.frag", "output/sdr.frag", "output/sdr_fxaa.frag",
                       *desktop_package.CAMERA_DEPTH_SHADERS,
                       "canvas.frag", "temporal_clouds.comp", "temporal_motion.comp", "temporal_resolve.comp",
                       "froxel_depth.comp", "froxel_inject.comp", "froxel_integrate.comp",
                       "froxel_composite.comp", "froxel_demand.comp", "froxel_budget.comp",
                       "froxel_pbr.frag", "froxel_pbr_transformed.frag",
                       "froxel_pbr_all_lights.frag", "froxel_pbr_all_lights_transformed.frag",
                       "froxel_pbr_forward_plus.frag", "froxel_pbr_forward_plus_transformed.frag",
                       "froxel_vfx.frag", "froxel_vfx_additive.frag",
                       "object_motion.vert", "object_motion.frag", "bloom_downsample.comp",
                       "post_blur.comp", "post_defocus.comp", "post_focus.comp", "post_flare.comp",
                       "post_trace.comp", "post_zpair.comp", "post_zreduce.comp", "post_reflect.comp",
                       "post_horizon.comp", "post_occlude.comp", "post_sharpen.comp", "post_lens.comp",
                       "post_extract.comp", "post_down.comp", "post_up.comp", "post_finish.comp", "post_grade.comp",
                       "exposure_meter.comp", "exposure_adapt.frag", "display_agx.frag",
                       "world_init.comp", "world_patch.comp", "world_reset.comp", "world_cull.comp",
                       "world_occlusion.comp", "world_z.comp", "world_reduce.comp", "world.vert", "world.frag",
                       "world_motion.vert", "world_motion.frag",
                       "vfx_reset.comp", "vfx_sim.comp", "vfx.vert", "vfx.frag", "vfx_overlay.frag"):
            name = f"valley/shaders/{api}/{shader}.{suffix}"
            if name not in expected:
                raise ValueError(f"missing shader {name}")


def build(folder, offline, with_editor=False):
    app = folder / "windows"
    archive = folder / "echoes-of-the-valley-win64.zip"
    if app.exists() or archive.exists():
        raise FileExistsError("Specify a new output folder to keep existing builds intact")
    assets = prepare(folder, offline, False)
    cmd = ["cargo", "build", "--locked", "--release", "-p", GAME.name, "--features", "desktop",
           "--target-dir", str(TARGET)]
    if offline:
        cmd.append("--offline")
    subprocess.run(cmd, check=True, cwd=ROOT)
    recipe = assets / "package.json"
    revision, world_files = generation(lambda path: (assets / "world" / path).read_bytes())
    recipe.write_text(json.dumps({
        "version": 1, "mount": "valley",
        "files": ["trees.json", "herbs.json", f"{revision}.forest", *CANOPIES, *sound.files(lambda name: (assets / name).read_bytes()),
                  *[f"{name}.mesh" for name in WORLD_MESHES],
                  *[f"{name}.rgba" for name in WORLD_TEXTURES],
                  "brdf.hdr16", "reflection.hdr16", "sky-light.hdr16", "agx-base.rgba16f", "alphabet.txt",
                  *[f"{kind}-{i:02}.tile" for kind in REGION_TILES for i in range(25)],
                  "LICENSE_OFL.txt", "sources.json", "CREDITS.txt", "vfx.json", "postprocess.json",
                  *desktop_package.SHADERS, *["world/" + name for name in world_files]]
    }), encoding="utf-8")
    with tempfile.TemporaryDirectory(dir=folder) as temporary:
        stage = Path(temporary) / "windows"
        exe = TARGET / "release/echoes-of-the-valley.exe"
        package_game.package(recipe, exe, stage)
        if with_editor:
            # Editor enables only the desktop dependency set. Stage the ordinary
            # executable first because Cargo writes both variants to the same path.
            editor_cmd = cmd.copy()
            editor_cmd[editor_cmd.index("--features") + 1] = "editor"
            subprocess.run(editor_cmd, check=True, cwd=ROOT)
            shutil.copyfile(exe, stage / "valley-editor.exe")
        desktop_package.bundle(stage, archive, GAME, "desktop", check)
        stage.rename(app)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--with-editor", action="store_true", help="include a separate placement editor")
    options = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Run with Windows x64 Python and a native x64 Rust toolchain")
    build(options.folder.resolve(), options.offline, options.with_editor)
