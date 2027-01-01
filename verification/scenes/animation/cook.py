"""Prepare a catalog and the Lab's native shader variants for that catalog."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

LAB = Path(__file__).resolve().parent
ROOT = LAB.parents[2]
MODELS = ROOT / "verification/fixtures/characters"
sys.path.insert(0, str(ROOT / "tools/sashiko-cli/python"))
import desktop_package
import material_package


def cooker(*args):
    subprocess.run(["cargo", "run", "--locked", "--release", "-p", "sashiko-asset-cook",
                    "--", *args], cwd=ROOT, check=True)


def checked(folder, key):
    if len(key) != 64 or any(c not in "0123456789abcdef" for c in key):
        raise ValueError("invalid catalog digest")
    data = (folder / key).read_bytes()
    if hashlib.sha256(data).hexdigest() != key:
        raise ValueError(f"corrupt object {key}")
    return data


def materials(folder):
    """Feed the actual cooked material graphs to the ordinary shader cooker."""
    generation = (folder / "current").read_text("ascii").strip()
    catalog = json.loads(checked(folder / "catalogs", generation))
    graphs = {p["material"]["hash"] for asset in catalog["assets"].values()
              for p in asset["primitives"]}
    try:
        desktop_package.shared_shaders(folder)
    except (FileNotFoundError, ValueError):
        subprocess.run(["cargo", "xtask", "shaders", "cook"], cwd=ROOT, check=True)
        desktop_package.shared_shaders(folder)
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        args = []
        for key in sorted(graphs):
            path = Path(tmp) / (key + ".rmat")
            path.write_bytes(checked(folder / "objects", key))
            args.extend(["--material", path])
        for api in material_package.NATIVE:
            cooker("shader", "material", "--backend", api, "--profile", LAB / "materials.json",
                   *args, "--output", folder / "shaders")


def verify(folder):
    pins = dict(line.split() for line in (LAB / "materials.sha256").read_text("ascii").splitlines())
    for api in material_package.NATIVE:
        material_package.verify(folder / "shaders", api, pins[api])


def cook(folder):
    sources = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
               for pattern in ("*.glb", "*.glb.meta.json") for p in MODELS.glob(pattern)}
    cooker("cook", MODELS, folder, "--cache", folder.parent / "animation-cache")
    materials(folder)
    verify(folder)
    sources["current"] = (folder / "current").read_text("ascii").strip()
    (folder / "lab-inputs.json").write_text(json.dumps(sources), encoding="ascii")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--materials", action="store_true", help="use an existing catalog")
    parser.add_argument("--run", nargs=argparse.REMAINDER, help="start the Lab with these options")
    args = parser.parse_args()
    folder = args.folder.resolve()
    (materials if args.materials else cook)(folder)
    if args.run is not None:
        subprocess.run(["cargo", "sashiko", "--project", LAB, "run", "--", "--cooked", folder,
                        *args.run], cwd=ROOT, check=True)
