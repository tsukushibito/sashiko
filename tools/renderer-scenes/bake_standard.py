"""Validate lighting coverage and bake a prepared scene."""
import json
from pathlib import Path
import subprocess
import sys


def bake_scene(package, bake, work, cook):
    coverage = work / "coverage.json"
    with coverage.open("w", encoding="utf8") as report:
        subprocess.run([cook, "preview-lighting", package, bake], check=True, stdout=report)
    for entry in json.loads(coverage.read_bytes())["entries"]:
        if entry["method"] == "missing":
            raise ValueError(entry["issue"])
    subprocess.run([cook, "bake-lighting", package, bake], check=True)


if __name__ == "__main__":
    cook, base, recipe, output = map(Path, sys.argv[1:])
    package = output / "scene"
    base.rename(package)
    bake_scene(package, recipe, output, cook)
