"""Build and validate embedded Vulkan DDGI kernels, and verify their reviewed inventory."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--update-manifest",
        action="store_true",
        help="write hashes after reviewing source and ABI changes",
    )
    args = parser.parse_args()
    tools = Path(__file__).resolve().parent
    shaders = tools.parents[1] / "crates/sashiko-renderer/shaders/ddgi"
    variants = {
        "trace": ["", "tracked", "variability", "adgi", "adgi-pilot"],
        "blend": ["", "tracked", "variability", "adgi", "adgi-pilot"],
        "prepare": [""],
        "relocate": ["", "tracked", "metrics", "tracked-metrics"],
        "commit-placement": ["", "tracked", "variability", "adgi"],
        "publish": [""],
        "sample": [""],
        "variability": [""],
        "adgi-schedule": [""],
    }
    files = {stage + ".comp" for stage in variants}
    files.update(
        {
            "frame.glsl",
            "gather.glsl",
            "grid.glsl",
            "panel.glsl",
            "rectangle.glsl",
            "placement.glsl",
            "adgi.glsl",
            "variability.glsl",
        }
    )
    for stage, prefixes in variants.items():
        target = (
            "vulkan1.1"
            if stage not in ("trace", "sample", "relocate")
            else "vulkan1.2"
        )
        for prefix in prefixes:
            defs = []
            if prefix and prefix != "metrics" and stage != "prepare":
                defs.append("-DTRACKED=1")
            if prefix.endswith("metrics"):
                defs.append("-DPLACEMENT_METRICS=1")
            if prefix in ("variability", "adgi", "adgi-pilot") and stage != "prepare":
                defs.append("-DVARIABILITY=1")
            if prefix.startswith("adgi"):
                defs.append("-DADGI=1")
            if prefix == "adgi-pilot":
                defs.append("-DPILOT=1")
            output = (prefix + "-" if prefix else "") + stage + ".spv"
            files.add(output)
            subprocess.run(
                [
                    "glslangValidator",
                    "-V",
                    "--target-env",
                    target,
                    *defs,
                    stage + ".comp",
                    "-o",
                    output,
                ],
                cwd=shaders,
                check=True,
            )
            subprocess.run(
                ["spirv-val", "--target-env", "vulkan1.3", output],
                cwd=shaders,
                check=True,
            )
    inventory = {}
    for name in sorted(files):
        path = shaders / name
        data = path.read_bytes()
        if path.suffix != ".spv":
            data = data.replace(b"\r\n", b"\n")
        inventory[path.name] = hashlib.sha256(data).hexdigest()
    manifest = tools / "ddgi-reviewed.json"
    if args.update_manifest:
        manifest.write_bytes((json.dumps(inventory, indent=2) + "\n").encode())
    elif inventory != json.loads(manifest.read_bytes()):
        raise SystemExit(
            "generated DDGI shader inventory differs from the reviewed hashes"
        )


if __name__ == "__main__":
    main()
