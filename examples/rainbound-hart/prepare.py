"""Rebuild Satoyama Valley without opening the artist's Terrain Lab workspace."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from urllib.request import urlopen


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LAB = ROOT / "verification/scenes/terrain"
sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook/shaders"))
import pack_agx


def run(*cmd):
    subprocess.run(cmd, cwd=ROOT, check=True)


def display(out, offline):
    source = out / "terrain/source/AgX_Base_sRGB.cube"
    override = os.environ.get("SASHIKO_AGX_CUBE")
    if override:
        data = Path(override).read_bytes()
    elif source.is_file():
        data = source.read_bytes()
    elif offline:
        raise ValueError(f"Missing cached input {source}. Set SASHIKO_AGX_CUBE to the pinned Blender 4.5 LUT.")
    else:
        with urlopen(pack_agx.SOURCE_URL, timeout=60) as response:
            data = response.read()
    out.mkdir(parents=True, exist_ok=True)
    lut = out / "agx-base.rgba16f"
    pack_agx.pack(data, lut)
    if override or not source.exists():
        source.parent.mkdir(parents=True, exist_ok=True)
        source.write_bytes(data)
    return lut


def agx_notice():
    return (
        "AgX Base sRGB, Blender 4.5.0\n"
        "Original AgX by Troy Sobotka. Blender configuration by Zijun Eary Zhou and contributors.\n"
        f"{pack_agx.SOURCE_URL}\nSHA-256 (LF) {pack_agx.SOURCE_SHA256}\n"
    )


def notices(player, lut):
    sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
    from desktop_package import notices as collect

    folder = player / "notices"
    collect(folder, HERE, "native")
    shutil.copyfile(ROOT / "crates/sashiko-ui/fonts/LICENSE_OFL.txt", folder / "NotoSansJP-OFL.txt")
    shutil.copyfile(ROOT / "LICENSE", folder / "Sashiko.txt")
    shutil.copyfile(lut, player / lut.name)
    (folder / "AgX.txt").write_text(agx_notice(), encoding="utf-8")
    shutil.copyfile(LAB / "sources.json", folder / "terrain-sources.json")
    shutil.copyfile(LAB / "crossing/timber.json", folder / "timber.json")
    shutil.copyfile(ROOT / "tools/sashiko-vegetation-studio/materials/generation.json",
                    folder / "vegetation-sources.json")
    guide = (HERE / "README.md").read_text(encoding="utf-8").split("## ソースから起動する")[0]
    (player / "README.md").write_text(guide.rstrip() + "\n", encoding="utf-8")
    manifest = player / "package.json"
    data = json.loads(manifest.read_bytes())
    data["files"].extend(["README.md", lut.name])
    data["files"].extend(sorted(f.relative_to(player).as_posix() for f in folder.rglob("*") if f.is_file()))
    manifest.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--offline", action="store_true", help="reuse this output's pinned source cache")
    args = parser.parse_args()
    out = args.output.resolve()
    valley = out / "valley"
    if valley.exists():
        parser.error("Use a new output directory. A published valley can be played directly with --assets.")
    terrain = out / "terrain"
    lut = display(out, args.offline)
    run(sys.executable, "-B", LAB / "prepare.py", terrain, *(["--offline"] if args.offline else []))
    run("cargo", "build", "--locked", "--release", "-p", "terrain-lab", "-p",
        "sashiko-vegetation-studio", "--features", "terrain-lab/native")
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    )
    release = Path(json.loads(metadata)["target_directory"]) / "release"
    run(sys.executable, "-B", LAB / "satoyama.py", "--assets", terrain / "game",
        "--bin", release, "--out", valley, "--valley", "--publish")
    notices(valley / "player", lut)


if __name__ == "__main__":
    main()
