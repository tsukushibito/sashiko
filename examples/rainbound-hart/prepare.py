"""Rebuild Satoyama Valley without opening the artist's Terrain Lab workspace."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LAB = ROOT / "verification/scenes/terrain"


def run(*cmd):
    subprocess.run(cmd, cwd=ROOT, check=True)


def notices(player):
    sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
    from desktop_package import notices as collect

    folder = player / "notices"
    collect(folder, HERE, "native")
    shutil.copyfile(ROOT / "crates/sashiko-ui/fonts/LICENSE_OFL.txt", folder / "NotoSansJP-OFL.txt")
    shutil.copyfile(ROOT / "LICENSE", folder / "Sashiko.txt")
    shutil.copyfile(LAB / "sources.json", folder / "terrain-sources.json")
    shutil.copyfile(ROOT / "tools/sashiko-vegetation-studio/materials/generation.json",
                    folder / "vegetation-sources.json")
    guide = (HERE / "README.md").read_text(encoding="utf-8").split("## ソースから起動する")[0]
    (player / "README.md").write_text(guide.rstrip() + "\n", encoding="utf-8")
    manifest = player / "package.json"
    data = json.loads(manifest.read_bytes())
    data["files"].append("README.md")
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
    run(sys.executable, "-B", LAB / "prepare.py", terrain, *(["--offline"] if args.offline else []))
    run("cargo", "build", "--locked", "--release", "-p", "terrain-lab", "-p",
        "sashiko-vegetation-studio", "--features", "terrain-lab/native")
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    )
    release = Path(json.loads(metadata)["target_directory"]) / "release"
    run(sys.executable, "-B", LAB / "satoyama.py", "--assets", terrain / "game",
        "--bin", release, "--out", valley, "--valley", "--publish")
    notices(valley / "player")


if __name__ == "__main__":
    main()
