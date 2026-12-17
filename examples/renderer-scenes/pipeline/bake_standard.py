"""Bake and attach the budgeted lightmap and probe products for a prepared scene."""
import os
import tempfile
from pathlib import Path
import subprocess
import sys


def bake_scene(package, bake, work, cook):
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        atlas = Path(scratch) / "atlas"
        subprocess.run([cook, "bake-budget", package, bake, atlas], check=True)
        subprocess.run([cook, "attach-budget", package, atlas],
                       env={**os.environ, "PYTHON": sys.executable}, check=True)


if __name__ == "__main__":
    cook, base, recipe, output = map(Path, sys.argv[1:])
    package = output / "scene"
    base.rename(package)
    bake_scene(package, recipe, output, cook)
