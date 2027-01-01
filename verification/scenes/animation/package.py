"""Build a relocatable Motion Lab and run its contact checks on the packaged clips."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import os
import sys
from cook import LAB, MODELS, ROOT, cook, desktop_package
import package_game

TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")

HUMAN = ("idle", "walk", "run")
QUAD = ("survey", "prowl", "bound")
SELECTION = {
    "primary": HUMAN,
    "traveller": (*HUMAN, "resonate", "turn"),
    "fox": QUAD,
    "shepherd": QUAD,
}


def content(model):
    yield model["rig"] + ".srig"
    for clip in model["clips"].values():
        yield clip + ".sclip"


def prepare(assets):
    folder = assets / "characters"
    folder.mkdir(parents=True)
    for name, clips in SELECTION.items():
        filename = name + ".json"
        model = json.loads((MODELS / filename).read_bytes())
        model["clips"] = {key: model["clips"][key] for key in clips}
        (folder / filename).write_text(json.dumps(model) + "\n", encoding="utf-8")
        sidecar = name + ".glb.meta.json"
        shutil.copyfile(MODELS / sidecar, folder / sidecar)
        for key in content(model):
            path = package_game.safe_member(key)
            shutil.copyfile(MODELS / path, folder / path)
    shutil.copyfile(MODELS / "CREDITS.txt", folder / "CREDITS.txt")
    for filename in ("NotoSansJP-Regular.otf", "LICENSE_OFL.txt"):
        shutil.copyfile(ROOT / "crates/sashiko-ui/fonts" / filename, assets / filename)
    cook(assets / "models")
    recipe = assets / "package.json"
    recipe.write_text(json.dumps({
        "version": 1, "mount": "motion-lab",
        "files": ["characters/*", "NotoSansJP-Regular.otf", "LICENSE_OFL.txt",
                  "models/current", "models/catalogs/*", "models/objects/*",
                  "models/shaders/*.review", "models/shaders/**/*.spv", "models/shaders/**/*.dxil"],
    }), encoding="utf-8")
    return recipe


def check(reader, expected):
    prefix = "motion-lab/characters/"
    selected = set()
    for name, clips in SELECTION.items():
        model = json.loads(reader.read(prefix + name + ".json"))
        if set(model["clips"]) != set(clips):
            raise ValueError(f"unexpected selection for {name}")
        for key in content(model):
            if expected.get(prefix + key) != Path(key).stem:
                raise ValueError(f"missing or invalid character file {key}")
            if key.endswith(".sclip"):
                selected.add(prefix + key)
    if {n for n in expected if n.endswith(".sclip")} != selected:
        raise ValueError("unused animation in package")


def build(folder, offline):
    app = folder / "windows"
    archive = folder / "animation-lab-win64.zip"
    if app.exists() or archive.exists():
        raise FileExistsError("Specify a new output folder to keep existing builds intact")
    cmd = ["cargo", "build", "--locked", "--release", "--manifest-path", str(LAB / "Cargo.toml"),
           "--features", "capture", "--target-dir", str(TARGET)]
    if offline:
        cmd.append("--offline")
    subprocess.run(cmd, check=True, cwd=ROOT)
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder) as temporary:
        stage = Path(temporary) / "windows"
        recipe = prepare(Path(temporary) / "assets")
        exe = TARGET / "release/animation-lab.exe"
        package_game.package(recipe, exe, stage)
        subprocess.run([stage / exe.name, "--check"], check=True, cwd=stage)
        subprocess.run([stage / exe.name, "--check-models"], check=True, cwd=stage)
        desktop_package.bundle(stage, archive, LAB, "capture", check)
        stage.rename(app)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--offline", action="store_true")
    options = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Run with Windows x64 Python and a native x64 Rust toolchain")
    build(options.folder.resolve(), options.offline)
