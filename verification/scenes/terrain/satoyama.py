"""Rebuild the meadow or the connected valley from terrain inputs and Studio recipes."""
import argparse
import filecmp
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MATERIALS = ROOT / "tools/sashiko-vegetation-studio/materials"
GRASS = {"chigaya-may": HERE / "early-summer.json"}


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def plants(scene, studio, models, assets):
    """Models are authoring data. Only the runtime files go in the package."""
    dst = assets / "plants"
    dst.mkdir()
    pine = models / scene["grove"]["asset"]
    run(studio, "game", "--materials", MATERIALS, "--preset", HERE / "satoyama-pine.json", "--out", pine)
    for ext in ("tree", "bark"):
        shutil.copyfile(pine / f"model.{ext}", dst / (scene["grove"]["asset"] + "." + ext))

    banks = scene["woodland"]
    for key in sorted(set(banks.values())):
        variants = sorted(p for p, bank in banks.items() if bank == key)
        if variants != [f"{key}-{42+i}" for i in range(3)]:
            raise ValueError(f"Missing Studio recipe for {key}: {variants}")
        run(studio, "batch", "--materials", MATERIALS, "--preset", key, "--seed", "42",
            "--count", "3", "--habitats", "--out", models)
        for name in variants:
            src = models / name
            shutil.copyfile(src / "model.tree", dst / f"{name}.tree")
            bank = dst / f"{key}.foliage"
            if name == variants[0]:
                shutil.copyfile(src / "model.foliage", bank)
            elif not filecmp.cmp(src / "model.foliage", bank, shallow=False):
                raise ValueError(f"{name} does not use the shared {key} material")

    for name in sorted(set(scene["meadow"]["stands"])):
        stand = models / name
        run(studio, "stand", "--materials", MATERIALS, "--preset", GRASS.get(name, name),
            "--out", stand)
        for ext in ("grass", "0.gmap", "1.gmap", "2.gmap"):
            shutil.copyfile(stand / f"stand.{ext}", dst / f"{name}.{ext}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True, help="release binary directory")
    parser.add_argument("--assets", type=Path, required=True, help="prepared Terrain Lab game folder")
    parser.add_argument("--out", type=Path, required=True, help="new directory in task-runs")
    parser.add_argument("--publish", action="store_true", help="also publish the Terrain Walk world")
    parser.add_argument("--valley", action="store_true", help="include the river valley and hamlet")
    args = parser.parse_args()
    lab = args.bin.resolve() / "terrain-lab.exe"
    studio = args.bin.resolve() / "vegetation.exe"
    source = args.assets.resolve()
    out = args.out.resolve()
    if out.is_relative_to(source) or not source.is_dir():
        parser.error("Pass a separate prepared terrain directory")
    for executable in (lab, studio):
        if not executable.is_file():
            parser.error(f"Missing {executable}")
    out.mkdir(parents=True)
    doc = out / "Satoyama.json"
    assets = out / "assets"
    sectors = out / "Sectors"
    run(lab, "satoyama-source", *(["--valley"] if args.valley else []), doc)
    shutil.copytree(source, assets, ignore=shutil.ignore_patterns("plants", "shaders"))
    sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
    from desktop_package import shaders

    shaders(assets, "terrain")
    if args.valley:
        kit = HERE / "crossing"
        manifest = json.loads((kit / "timber.json").read_bytes())
        timber = (kit / "timber.mesh").read_bytes()
        if hashlib.sha256(timber).hexdigest() != manifest["sha256"]:
            raise ValueError("Satoyama timber.mesh differs from crossing/timber.json")
        (assets / "timber.mesh").write_bytes(timber)
    plants(json.loads(doc.read_bytes())["scene"], studio, out / "Models", assets)
    run(lab, "--source", doc, "landscape-sectors", sectors)
    run(lab, "--source", doc, "satoyama-inspect", sectors)
    if args.publish:
        sys.path.insert(0, str(ROOT / "tools/sashiko-asset-cook/python"))
        from terrain_project import emit

        case = out / "case"
        run(lab, "--source", doc, "--workspace", case, "review", "publish", "--maps", assets)
        emit(case / "world", assets, out / "player")


if __name__ == "__main__":
    main()
