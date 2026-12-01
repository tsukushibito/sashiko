"""Regenerate the two fixed daylight fits from the pinned pbrt-v4 reference sources."""
import argparse
import ctypes as ct
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import numpy as np

REVISION = "20e41fd83789f12550e2c31b2047898c9e20e46c"
HERE = Path(__file__).resolve().parent
DIRECTIONS = {"bistro": [0.519167, 0.4784949, -0.7081725],
              "sponza": [-0.27263095, 0.93599215, 0.22269052]}
TURBIDITY = 3.0
ALBEDO = 0.2


class State(ct.Structure):
    # Prefix of the public ArHosekSkyModelState in version 1.4a.
    _fields_ = [("configs", (ct.c_double * 9) * 11), ("radiances", ct.c_double * 11),
                ("turbidity", ct.c_double), ("solar_radius", ct.c_double)]


def observer(pbrt):
    source = (pbrt / "src/pbrt/util/spectrum.cpp").read_text()

    def samples(channel):
        data = re.search(rf"const Float CIE_{channel}\[nCIESamples\] = \{{([^}}]+)}}", source)[1]
        words = re.sub(r"//[^\n]*", "", data).split(",")
        return [float(word.strip().rstrip("f")) for word in words if word.strip()]

    wavelengths = np.arange(360., 721., 5.)
    weights = np.array([np.interp(wavelengths, samples("lambda"), samples(c)) for c in "XYZ"]).T
    weights[[0, -1]] *= 0.5
    return wavelengths, weights * 5.0


def fit(model, direction, wavelengths, weights):
    elevation = math.asin(direction[1] / np.linalg.norm(direction))
    xyz = model.arhosek_xyz_skymodelstate_alloc_init(TURBIDITY, ALBEDO, elevation)
    spectral = model.arhosekskymodelstate_alloc_init(elevation, TURBIDITY, ALBEDO)
    radius = spectral.contents.solar_radius
    # Sample the direct component only. Uniform limb cosine resolves limb darkening.
    disc = []
    for mu in np.linspace(0., 1., 65):
        gamma = math.asin(math.sin(radius) * math.sqrt(1. - mu * mu))
        args = (spectral, math.pi / 2 - elevation, gamma)
        direct = [model.arhosekskymodel_solar_radiance(*args, w) -
                  model.arhosekskymodel_radiance(*args, w) for w in wavelengths]
        disc.append((np.asarray(direct) @ weights).tolist())
    result = dict(direction=direction, coefficients=[list(row) for row in xyz.contents.configs[:3]],
                  radiances=list(xyz.contents.radiances[:3]), solar_radius=radius, solar_xyz=disc)
    model.arhosekskymodelstate_free(xyz)
    model.arhosekskymodelstate_free(spectral)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pbrt", type=Path)
    args = parser.parse_args()
    root = args.pbrt.resolve()
    revision = subprocess.check_output(["git", "-C", root, "rev-parse", "HEAD"], text=True).strip()
    if revision != REVISION:
        raise ValueError(f"expected pbrt-v4 {REVISION}")
    source = root / "src/ext/skymodel/ArHosekSkyModel.c"
    with tempfile.TemporaryDirectory() as work:
        library = Path(work) / ("daylight.dll" if sys.platform == "win32" else "daylight.so")
        names = ["arhosek_xyz_skymodelstate_alloc_init", "arhosekskymodelstate_alloc_init",
                 "arhosekskymodel_solar_radiance", "arhosekskymodel_radiance", "arhosekskymodelstate_free"]
        flags = [f"-Wl,/export:{n}" for n in names] if sys.platform == "win32" else ["-fPIC", "-lm"]
        subprocess.run(["clang", "-O2", "-shared", source, *flags, "-o", library], cwd=work, check=True)
        model = ct.CDLL(str(library))
        for name in names:
            fn = getattr(model, name)
            if "alloc_init" in name:
                fn.argtypes, fn.restype = [ct.c_double] * 3, ct.POINTER(State)
            elif name.endswith("_free"):
                fn.argtypes, fn.restype = [ct.POINTER(State)], None
            else:
                fn.argtypes, fn.restype = [ct.POINTER(State)] + [ct.c_double] * 3, ct.c_double
        wavelengths, weights = observer(root)
        scenes = {name: fit(model, sun, wavelengths, weights) for name, sun in DIRECTIONS.items()}
        if sys.platform == "win32":
            import _ctypes
            _ctypes.FreeLibrary(model._handle)
    output = dict(model="Hošek–Wilkie 1.4a", revision=REVISION, turbidity=TURBIDITY,
                  ground_albedo=ALBEDO, scenes=scenes)
    (HERE / "daylight-fit.json").write_text(json.dumps(output, indent=2, ensure_ascii=False) + "\n",
                                                    encoding="utf8")


if __name__ == "__main__":
    main()
