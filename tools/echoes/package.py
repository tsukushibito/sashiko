"""Build and verify the self-contained Windows x64 sample. Never uploads it."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

from prepare import GAME, ROOT, prepare
import package_game
from world_review.cook import generation


def notices(destination):
    """Capture the release dependency closure and the notices shipped with those crates."""
    target = "x86_64-pc-windows-msvc"
    flags = ["--locked", "--offline", "--features", "desktop",
             "--manifest-path", str(GAME / "Cargo.toml")]
    tree = subprocess.check_output(
        ["cargo", "tree", *flags, "--target", target, "-p", GAME.name, "--edges", "normal",
         "--prefix", "none", "--format", "{p}"], cwd=ROOT, encoding="utf-8")
    included = {tuple(line.split()[:2]) for line in tree.splitlines()}
    info = json.loads(subprocess.check_output(
        ["cargo", "metadata", *flags, "--filter-platform", target, "--format-version", "1"],
        cwd=ROOT))
    destination.mkdir()
    index = []
    for package in info["packages"]:
        name, version = package["name"], package["version"]
        if not package["source"] or (name, "v" + version) not in included:
            continue
        index.append({k: package[k] for k in ("name", "version", "license", "authors", "repository")})
        crate = Path(package["manifest_path"]).parent
        for path in crate.iterdir():
            if path.is_file() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")):
                folder = destination / f"{name}-{version}"
                folder.mkdir(exist_ok=True)
                shutil.copyfile(path, folder / path.name)
        if name == "vk-mem":
            header = crate / "vendor/VulkanMemoryAllocator/include/vk_mem_alloc.h"
            lines = []
            for line in header.read_text(encoding="utf-8").splitlines():
                if not line.startswith("//"):
                    break
                lines.append(line[2:].lstrip())
            text = "\n".join(lines)
            if "THE SOFTWARE IS PROVIDED" not in text or "Copyright" not in text:
                raise ValueError("Unexpected Vulkan Memory Allocator header")
            (destination / "VulkanMemoryAllocator.txt").write_text(text + "\n", encoding="utf-8")
    (destination / "dependencies.json").write_text(json.dumps(index, indent=2), encoding="utf-8")


def verify(archive):
    """Check the bytes in the actual ZIP, including executable, shaders and notices."""
    with zipfile.ZipFile(archive) as reader:
        manifest = json.loads(reader.read("sashiko-package.json"))
        expected = manifest["sha256"]
        if (manifest["executable"] not in expected or len(reader.namelist()) != len(expected) + 1
                or set(reader.namelist()) != set(expected) | {"sashiko-package.json"}):
            raise ValueError("incomplete archive")
        if "balanced" not in json.loads(reader.read("valley/postprocess.json")):
            raise ValueError("missing post-processing profile")
        prefix = "valley/world/"
        _, files = generation(lambda path: reader.read(prefix + path))
        if {prefix + f for f in files} != {f for f in expected if f.startswith(prefix)}:
            raise ValueError("package must contain exactly the active world")
        effects = json.loads(reader.read("valley/vfx.json"))
        if effects.get("atlas") != "valley-fx" or "valley/valley-fx.rgba" not in expected:
            raise ValueError("missing VFX atlas")
        for i in range(25):
            for kind, magic, size in [("meadow", b"VLY1", 20808), ("material", b"VMT1", 349536),
                                      ("light", b"VLI1", 365576), ("ambient", b"VAM1", 96008)]:
                name = f"valley/{kind}-{i:02}.tile"
                if name not in expected or reader.getinfo(name).file_size != size:
                    raise ValueError(f"missing or incomplete region asset {name}")
                with reader.open(name) as file:
                    if file.read(8) != magic + i.to_bytes(4, "little"):
                        raise ValueError(f"invalid region address {name}")
        for api, suffix in [("d3d12", "dxil"), ("vulkan", "spv")]:
            for shader in ("output/tone_neutral.frag", "output/sdr.frag", "output/sdr_fxaa.frag",
                           "canvas.frag", "temporal_motion.comp", "temporal_resolve.comp",
                           "object_motion.vert", "object_motion.frag",
                           "post_blur.comp", "post_defocus.comp", "post_focus.comp", "post_flare.comp",
                           "post_trace.comp", "post_zpair.comp", "post_zreduce.comp", "post_reflect.comp",
                           "post_horizon.comp", "post_occlude.comp", "post_sharpen.comp", "post_lens.comp",
                           "post_extract.comp", "post_down.comp", "post_up.comp", "post_finish.comp", "post_grade.comp",
                           "exposure_meter.comp", "exposure_adapt.frag", "display_agx.frag",
                           "world_init.comp", "world_patch.comp", "world_reset.comp", "world_cull.comp",
                           "world_occlusion.comp", "world_z.comp", "world_reduce.comp", "world.vert", "world.frag",
                           "vfx_reset.comp", "vfx_sim.comp", "vfx.vert", "vfx.frag", "vfx_overlay.frag"):
                name = f"valley/shaders/{api}/{shader}.{suffix}"
                if name not in expected:
                    raise ValueError(f"missing shader {name}")
        for name, digest in expected.items():
            package_game.safe_member(name)
            with reader.open(name) as file:
                if hashlib.file_digest(file, "sha256").hexdigest() != digest:
                    raise ValueError(f"corrupt archive member {name}")


def build(folder, offline, with_editor=False):
    app = folder / "windows"
    archive = folder / "echoes-of-the-valley-win64.zip"
    if app.exists() or archive.exists():
        raise FileExistsError("Specify a new output folder to keep existing builds intact")
    assets = prepare(folder, offline, False)
    cmd = ["cargo", "build", "--locked", "--release", "-p", GAME.name, "--features", "desktop",
           "--target-dir", str(ROOT / "target")]
    if offline:
        cmd.append("--offline")
    subprocess.run(cmd, check=True, cwd=ROOT)
    recipe = assets / "package.json"
    _, world_files = generation(lambda path: (assets / "world" / path).read_bytes())
    recipe.write_text(json.dumps({
        "version": 1, "mount": "valley",
        "files": ["*.mesh", "*.tile", "*.rgba", "*.hdr16", "agx-base.rgba16f", "alphabet.txt",
                  "LICENSE_OFL.txt", "sources.json", "CREDITS.txt", "vfx.json", "postprocess.json",
                  "shaders/d3d12/*.dxil", "shaders/vulkan/*.spv",
                  "shaders/d3d12/output/*.dxil", "shaders/vulkan/output/*.spv",
                  *["world/" + name for name in world_files]]
    }), encoding="utf-8")
    with tempfile.TemporaryDirectory(dir=folder) as temporary:
        stage = Path(temporary) / "windows"
        exe = ROOT / "target/release/echoes-of-the-valley.exe"
        package_game.package(recipe, exe, stage)
        if with_editor:
            # Editor enables only the desktop dependency set. Stage the ordinary
            # executable first because Cargo writes both variants to the same path.
            editor_cmd = cmd.copy()
            editor_cmd[editor_cmd.index("--features") + 1] = "editor"
            subprocess.run(editor_cmd, check=True, cwd=ROOT)
            shutil.copyfile(exe, stage / "valley-editor.exe")
        shutil.copyfile(GAME / "README.txt", stage / "README.txt")
        notices(stage / "notices")
        index = stage / "sashiko-package.json"
        manifest = json.loads(index.read_bytes())
        paths = sorted(f for f in stage.rglob("*") if f.is_file() and f != index)
        manifest["sha256"] = {p.relative_to(stage).as_posix(): package_game.digest(p) for p in paths}
        index.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        output = Path(temporary) / archive.name
        with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED, compresslevel=6) as writer:
            for p in [index, *paths]:
                writer.write(p, p.relative_to(stage))
        verify(output)
        output.rename(archive)
        stage.rename(app)
    print(archive, archive.stat().st_size, "bytes", package_game.digest(archive))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--with-editor", action="store_true", help="include a separate placement editor")
    options = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Run with Windows x64 Python and a native x64 Rust toolchain")
    build(options.folder.resolve(), options.offline, options.with_editor)
