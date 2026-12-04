"""Run one Sponza capture. Frame numbering and GPU timestamps follow the scheduling evidence."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile

from build import ARCHIVE, DEFAULT, ROOT


def capture(out, fixture, world, view, seed, scenario, frames, validate=False):
    with zipfile.ZipFile(ARCHIVE) as z:
        hashes = json.loads(z.read("manifest.json"))["fixture_hashes"]
    for key, path in [
        ("tri.bin", fixture / "tri.bin"),
        ("scene.json", fixture / "scene/scene.json"),
        ("world.bin", world),
    ]:
        if hashlib.sha256(path.read_bytes()).hexdigest() != hashes[key]:
            raise ValueError(f"Fixture mismatch: {path}")
    dest = out / f"{view}-{seed}-{scenario}-{frames}{'-validation' if validate else ''}"
    dest.mkdir(exist_ok=True)
    exe = out / ("paper.exe" if os.name == "nt" else "paper")
    binary_hash = hashlib.sha256(exe.read_bytes()).hexdigest()
    if (dest / "done").exists() and (dest / "done").read_text() == binary_hash:
        return dest
    env = dict(os.environ, BENCH_RAW=str(out / "raw-shaders"))
    env.pop("BENCH_DIRECT", None)
    env.pop("BENCH_PERF", None)
    if scenario == "perf":
        env["BENCH_PERF"] = "1"
    if validate:
        env.update(
            VK_INSTANCE_LAYERS="VK_LAYER_KHRONOS_validation", VK_LAYER_VALIDATE_SYNC="1",
            VK_LOADER_DEBUG="layer",
        )
    args = [
        str(exe),
        str(fixture),
        view,
        str(world),
        str(dest),
        "base",
        "shaded",
        str(seed),
        "2992",
        scenario,
        "128" if view == "renderer" else "0",
        str(frames),
    ]
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(args, env=env, stdout=log, stderr=subprocess.STDOUT)
    report = (dest / "run.log").read_text(errors="replace")
    if (
        result.returncode
        or "Validation Error" in report
        or "Validation Warning" in report
    ):
        raise RuntimeError(report[-4000:])
    if validate and "VK_LAYER_KHRONOS_validation" not in report:
        raise RuntimeError("The Vulkan loader did not report the requested validation layer")
    (dest / "done").write_text(binary_hash)
    return dest


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, default=DEFAULT)
    p.add_argument(
        "--fixture", type=Path, default=ROOT / "build/tasks/sashiko-q0nd/fixture"
    )
    p.add_argument(
        "--world", type=Path, default=ROOT / "build/tasks/sashiko-0nbb/pbr/world.bin"
    )
    p.add_argument("--view", choices=["gallery", "renderer"], default="gallery")
    p.add_argument("--seed", type=int, default=73)
    p.add_argument(
        "--scenario",
        choices=["static", "silentplate", "silentsham", "perf"],
        default="static",
    )
    p.add_argument("--frames", type=int, default=4096)
    p.add_argument("--validate", action="store_true")
    a = p.parse_args()
    if a.frames <= 0:
        p.error("--frames must be positive")
    print(
        capture(
            a.out.resolve(),
            a.fixture.resolve(),
            a.world.resolve(),
            a.view,
            a.seed,
            a.scenario,
            a.frames,
            a.validate,
        )
    )
