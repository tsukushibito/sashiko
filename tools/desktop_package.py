"""Common preparation and verified ZIP output for the Windows samples."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import zipfile

import package_game

ROOT = Path(__file__).resolve().parents[1]
# Standard Forward+ uses the shadow mask fragment program for world-space
# geometry and a camera-specific LOD mask for both model transform tiers.
CAMERA_DEPTH_SHADERS = (
    "depth.vert", "shadow.frag", "depth_transformed.vert",
    "depth_transformed_small.vert", "depth_transformed.frag",
)
SHADERS = [
    f"shaders/{api}/{sub}*.{suffix}"
    for api, suffix in (("d3d12", "dxil"), ("vulkan", "spv"))
    for sub in ("", "output/")
]


def shaders(assets):
    renderer = ROOT / "crates/sashiko-renderer"
    for backend in ("d3d12", "vulkan"):
        dest = assets / "shaders" / backend
        shutil.copytree(renderer / "standard-shaders" / backend, dest, dirs_exist_ok=True)
        for file in (renderer / "tests/fixtures/shaders" / backend).glob("canvas*.frag.*"):
            shutil.copy(file, dest)


def notices(destination, game, features):
    """Capture the release dependency closure and the notices shipped with those crates."""
    target = "x86_64-pc-windows-msvc"
    flags = ["--locked", "--offline", "--features", features,
             "--manifest-path", str(game / "Cargo.toml")]
    tree = subprocess.check_output(
        # --manifest-path already selects the package. Its Cargo name can
        # differ from the directory containing the manifest.
        ["cargo", "tree", *flags, "--target", target, "--edges", "normal",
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


def verify(archive, check):
    """Check the bytes in the actual ZIP, including executable, shaders and notices."""
    with zipfile.ZipFile(archive) as reader:
        manifest = json.loads(reader.read("sashiko-package.json"))
        expected = manifest["sha256"]
        if (manifest["executable"] not in expected or len(reader.namelist()) != len(expected) + 1
                or set(reader.namelist()) != set(expected) | {"sashiko-package.json"}):
            raise ValueError("incomplete archive")
        check(reader, expected)
        for name, digest in expected.items():
            package_game.safe_member(name)
            with reader.open(name) as file:
                if hashlib.file_digest(file, "sha256").hexdigest() != digest:
                    raise ValueError(f"corrupt archive member {name}")


def bundle(stage, archive, game, features, check):
    """Build beside a fresh stage and move the ZIP into place only after verification."""
    shutil.copyfile(game / "README.txt", stage / "README.txt")
    shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
    notices(stage / "notices", game, features)
    index = stage / "sashiko-package.json"
    manifest = json.loads(index.read_bytes())
    paths = sorted(f for f in stage.rglob("*") if f.is_file() and f != index)
    manifest["sha256"] = {p.relative_to(stage).as_posix(): package_game.digest(p) for p in paths}
    index.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    output = stage.parent / archive.name
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED, compresslevel=6) as writer:
        for p in [index, *paths]:
            writer.write(p, p.relative_to(stage))
    verify(output, check)
    output.rename(archive)
    print(archive, archive.stat().st_size, "bytes", package_game.digest(archive))
