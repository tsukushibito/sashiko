"""Package the native vegetation editor, CLI and editable source material for Windows."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

STUDIO = Path(__file__).resolve().parent
ROOT = STUDIO.parents[1]
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
import desktop_package
import package_game


def prepare(assets):
    assets.mkdir()
    materials = STUDIO / "materials"
    shutil.copytree(materials, assets / "materials")
    shutil.copytree(ROOT / "tools/crates/sashiko-vegetation-cook/presets", assets / "presets")
    for name in ("NotoSansJP-Regular.otf", "LICENSE_OFL.txt"):
        shutil.copy2(ROOT / "crates/sashiko-ui/fonts" / name, assets)
    desktop_package.shaders(assets, "vegetation")
    recipe = assets / "package.json"
    recipe.write_text(json.dumps({
        "version": 1, "mount": "vegetation",
        "files": ["materials/*.png", "materials/SHA256SUMS", "materials/generation.json",
                  "presets/*.json", "NotoSansJP-Regular.otf", "LICENSE_OFL.txt",
                  *desktop_package.shader_files(assets, "vegetation")],
    }), encoding="utf-8")
    return recipe


def check(reader, expected):
    hashes = reader.read("vegetation/materials/SHA256SUMS").decode("utf-8").splitlines()
    for line in hashes:
        digest, name = line.split()
        if expected.get("vegetation/materials/" + name) != digest:
            raise ValueError(f"wrong vegetation input: {name}")
    for name in ("sugi", "keyaki", "akamatsu"):
        preset = json.loads(reader.read(f"vegetation/presets/{name}.json"))
        if preset["species"]["material"] != name:
            raise ValueError(f"wrong preset material: {name}")
        for kind in ("bark", "twigs"):
            if f"vegetation/materials/{name}_{kind}.png" not in expected:
                raise ValueError(f"missing {name} {kind}")
    for api, suffix in (("vulkan", "spv"), ("d3d12", "dxil")):
        for program in ("canvas.frag", "canvas_fill.frag", *desktop_package.CAMERA_DEPTH_SHADERS):
            if f"vegetation/shaders/{api}/{program}.{suffix}" not in expected:
                raise ValueError(f"missing {api} {program}")


def build(folder, offline):
    app = folder / "windows"
    archive = folder / "vegetation-win64.zip"
    if app.exists() or archive.exists():
        raise FileExistsError("Use a new output folder to preserve prior exports")
    cmd = ["cargo", "build", "--locked", "--release", "-p", "sashiko-vegetation-studio",
           "--features", "capture", "--target-dir", str(TARGET)]
    if offline:
        cmd.append("--offline")
    subprocess.run(cmd, check=True, cwd=ROOT)
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder) as temporary:
        root = Path(temporary)
        stage = root / "windows"
        exe = TARGET / "release/vegetation.exe"
        package_game.package(prepare(root / "assets"), exe, stage)
        # Resolve presets and material originals without a checkout-relative cwd.
        subprocess.run([stage / exe.name, "generate", "--preset", "vegetation/presets/keyaki.json",
                        "--out", root / "test-export"], check=True, cwd=stage)
        subprocess.run([stage / exe.name, "generate", "--preset", "vegetation/presets/fern.json",
                        "--patch", "--out", root / "test-herb"], check=True, cwd=stage)
        desktop_package.bundle(stage, archive, STUDIO, "capture", check)
        stage.rename(app)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    options = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Run with Windows x64 Python and a native x64 Rust toolchain")
    build(options.folder.resolve(), options.offline)
