"""Check the actual Vulkan DDGI Auto routes on a non-RT adapter or a masked Windows SDK."""

import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import struct
import subprocess
from tempfile import TemporaryDirectory


HIDDEN = ("VK_KHR_ray_query", "VK_KHR_acceleration_structure", "VK_KHR_ray_tracing_pipeline")


def simulated_environment(folder):
    # Per-child manifests avoid the loader warning for forcing an explicit
    # layer. Keep the validation DLL and all callback diagnostics unchanged.
    sdk = Path(os.environ["VULKAN_SDK"]) / "Bin"
    for name, kind in (("profiles", "implicit"), ("validation", "explicit")):
        source = sdk / f"VkLayer_khronos_{name}.json"
        manifest = json.loads(source.read_text(encoding="utf-8-sig"))
        layer = manifest["layer"]
        layer["library_path"] = str((sdk / layer["library_path"]).resolve(strict=True))
        if kind == "implicit":
            layer["enable_environment"] = {"SASHIKO_TEST_SDF_PROFILES": "1"}
            layer["disable_environment"] = {"SASHIKO_DISABLE_SDF_PROFILES": "1"}
        target = folder / kind
        target.mkdir()
        (target / source.name).write_text(json.dumps(manifest), encoding="utf-8")
    return dict(
        os.environ,
        VK_LAYER_PATH=str(folder / "explicit"),
        VK_ADD_IMPLICIT_LAYER_PATH=str(folder / "implicit"),
        SASHIKO_TEST_SDF_PROFILES="1",
        VK_KHRONOS_PROFILES_EXCLUDE_DEVICE_EXTENSIONS=",".join(HIDDEN),
    )


def check_frames(folder):
    hashes = []
    for index in (119, 299):
        data = (folder / f"raster-{index}.rgba16").read_bytes()
        if len(data) != 576 * 444 * 8:
            raise ValueError(f"{folder} frame {index} has the wrong size")
        lit = False
        for r, g, b, _ in struct.iter_unpack("<eeee", data):
            if not math.isfinite(r + g + b):
                raise ValueError(f"{folder} frame {index} contains non-finite pixels")
            lit |= max(r, g, b) > 0
        if not lit:
            raise ValueError(f"{folder} frame {index} is black")
        hashes.append(hashlib.sha256(data).hexdigest())
    return hashes


def verify(args, root):
    env = simulated_environment(root) if args.simulate else dict(os.environ)
    inventory = subprocess.check_output(["vulkaninfo"], env=env, encoding="utf-8", errors="replace")
    if not re.search(r"deviceName\s*=", inventory) or re.search(r"\bVK_KHR_ray_query\b", inventory):
        raise RuntimeError("need an enumerated GPU without exposed ray query support")
    if args.simulate and any(name in inventory for name in HIDDEN):
        raise RuntimeError("Profiles did not remove the requested device extensions")
    result = {"simulated": args.simulate, "devices": re.findall(r"deviceName\s*= (.*)", inventory)}
    if args.asset:
        shutil.copyfile(args.asset, root / "scene.sdf")
    else:
        subprocess.run([args.example, args.fixture, root, "--cook-sdf"], check=True)

    def run(name, mode, expected, with_sdf):
        folder = root / f"run-{name}"
        folder.mkdir()
        if with_sdf:
            shutil.copyfile(root / "scene.sdf", folder / "scene.sdf")
        cmd = [args.example, args.fixture, folder, "--raster", "--budget", "--regional-history",
               f"--trace={mode}"]
        process = subprocess.run(cmd, env=env, capture_output=True, encoding="utf-8", errors="replace")
        log = process.stderr
        (args.output / f"{name}.log").write_text(log, encoding="utf-8")
        if not expected:
            if not process.returncode or "hardware DDGI unavailable" not in log:
                raise RuntimeError(f"expected an explicit HWRT rejection, got {log}")
            return
        if process.returncode or f"DDGI {expected} (" not in log or "ray_query=false" not in log:
            raise RuntimeError(f"wrong {name} route or failed frame\n{log}")
        if args.validation and "Core/SyncVal clean" not in log:
            raise RuntimeError("build the example with development-validation")
        if re.search(r"frame \d+ allocations ", log):
            raise RuntimeError(f"{name} allocated after warm-up")
        with (folder / "raster.csv").open(newline="", encoding="utf-8") as stream:
            rows = list(csv.DictReader(stream))
        times = [float(row["offscreen_gpu_ms"]) for row in rows]
        if [int(row["frame"]) for row in rows] != list(range(300)) or not all(
            math.isfinite(t) and t > 0 for t in times
        ):
            raise RuntimeError(f"incomplete {name} timings")
        result[name] = {
            "path": expected, "frames": len(rows), "sha256": check_frames(folder),
            "median_gpu_ms_after_60": statistics.median(times[60:]),
            "memory": next(line for line in log.splitlines() if line.startswith("bytes gi_buffers=")),
        }
        print(name, result[name], flush=True)

    run("required", "hardware", None, True)
    run("missing", "auto", "SceneLighting", False)
    run("auto", "auto", "Sdf", True)
    run("explicit", "sdf", "Sdf", True)
    if result["auto"]["sha256"] != result["explicit"]["sha256"]:
        raise RuntimeError("the two SDF paths produced different images")
    (args.output / "result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("example", type=Path)
    cli.add_argument("fixture", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--asset", type=Path, help="reuse a cooked scene.sdf matching the fixture")
    cli.add_argument("--simulate", action="store_true", help="mask RT via the Windows Vulkan SDK")
    cli.add_argument("--validation", action="store_true", help="require effective Core/SyncVal")
    args = cli.parse_args()
    args.example = args.example.resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=args.output.resolve()) as temp:
        verify(args, Path(temp))


if __name__ == "__main__":
    main()
