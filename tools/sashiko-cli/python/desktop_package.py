"""Common preparation and verified ZIP output for the Windows samples."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import zipfile

import package_game
import material_package as materials

ROOT = Path(__file__).resolve().parents[3]
# Standard Forward+ uses the shadow mask fragment program for world-space
# geometry and a camera-specific LOD mask for both model transform tiers.
CAMERA_DEPTH_SHADERS = (
    "depth.vert", "shadow.frag", "depth_transformed.vert",
    "depth_transformed_small.vert", "depth_transformed.frag",
)


def shader_files(assets, project="renderer"):
    for relative, _, _ in _shared_stages():
        yield f"shaders/{relative.as_posix()}"
    for api in materials.NATIVE:
        review, _, modules = materials.inventory(assets / "shaders", api, materials.pin(project, api))
        yield f"shaders/{review}"
        for name in modules:
            yield f"shaders/{api}/{name}.{materials.SUFFIX[api]}"


def _shared_stages():
    renderer = Path("crates/sashiko-renderer-pbr")
    sources = {renderer / "standard-shaders", renderer / "canvas-shaders"}
    layout = json.loads((ROOT / "tools/sashiko-asset-cook/shaders/sample-layout.json").read_bytes())
    review = json.loads((ROOT / renderer / "src/shader_assets/standard-reviewed.json").read_bytes())["modules"]
    # Resolve the same inventory as the checkout cook. An outdated local
    # directory may contain obsolete variants or be missing a new one.
    for name, owner in layout.items():
        if Path(owner) not in sources:
            continue
        if Path(name).anchor or ".." in Path(name).parts:
            raise ValueError(f"Invalid shader path: {name}")
        for backend, ext in (("d3d12", "dxil"), ("vulkan", "spv")):
            relative = Path(backend) / f"{name}.{ext}"
            yield relative, ROOT / owner / relative, review[name][ext]


def shared_shaders(assets):
    for relative, source, expected in _shared_stages():
        if not source.is_file():
            raise FileNotFoundError(f"Missing {source}. Run cargo xtask shaders cook first.")
        data = source.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Stale {source}. Run cargo xtask shaders cook first.")
        dest = assets / "shaders" / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)


def shaders(assets, project="renderer"):
    shared_shaders(assets)
    for api in materials.NATIVE:
        try:
            materials.verify(materials.PROJECTS[project][1], api, materials.pin(project, api),
                             assets / "shaders")
        except (OSError, ValueError) as error:
            raise ValueError(f"{error}. Run cargo xtask shaders materials --project {project}.") from error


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
