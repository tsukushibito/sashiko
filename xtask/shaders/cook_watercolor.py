"""Supply the same offline bridge as the sample cook, only on a WGSL cache miss."""
from functools import cache
from pathlib import Path
import sys

import wgsl

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/sashiko-asset-cook/shaders"))
import watercolor

tool = cache(wgsl.build)


def translate(native, result, work, validator):
    wgsl.generate(tool(), native, result, work, validator)


if __name__ == "__main__":
    watercolor.main(translate)
