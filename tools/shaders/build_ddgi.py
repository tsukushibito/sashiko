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
        "trace": ["", "tracked", "variability", "metrics", "tracked-metrics", "variability-metrics", "regional", "regional-metrics"],
        "blend": ["", "tracked", "variability", "regional", "regional-radiance"],
        "regional-select": [""],
        "prepare": ["", "regional"],
        "relocate": ["", "tracked", "metrics", "tracked-metrics"],
        "commit-placement": ["", "tracked", "variability", "adgi", "regional"],
        "publish": ["", "radiance"],
        "sample": [""],
        "variability": [""],
        "paper-pilot": ["", "metrics"],
        "paper-guide": ["x", "y", "z"],
        "paper-proxy": [""],
        "paper-walk": ["", "metrics", "dynamic"],
        "paper-dynamic": ["", "metrics"],
        "paper-resolve": [""],
        "adgi-cache-check": [""],
    }
    for stage, prefixes in {
        "prepare": ["regional"],
        "regional-select": [""],
        "commit-placement": ["regional"],
        "trace": ["", "metrics", "tracked", "tracked-metrics", "regional", "regional-metrics"],
        "sample": [""],
        "relocate": ["", "metrics", "tracked", "tracked-metrics"],
        "blend": ["", "tracked", "regional", "regional-radiance"],
    }.items():
        variants[stage] += [f"sdf-{v}" if v else "sdf" for v in prefixes]
    files = {stage + ".comp" for stage in variants}
    files.update(
        {
            "frame.glsl",
            "gather.glsl",
            "grid.glsl",
            "layout.glsl",
            "sdf.glsl",
            "sdf-placement.glsl",
            "regional-state.glsl",
            "regional-guide.glsl",
            "regional-history.glsl",
            "panel.glsl",
            "rectangle.glsl",
            "placement.glsl",
            "hit.glsl",
            "ray-metrics.glsl",
            "adgi-layout.glsl",
            "adgi-domain.glsl",
            "adgi-pass.glsl",
            "adgi-cache.glsl",
            "adgi-accumulate.glsl",
            "variability.glsl",
        }
    )
    for stage, prefixes in variants.items():
        for prefix in prefixes:
            defs = []
            traces = stage in ("trace", "sample", "relocate", "paper-pilot", "paper-dynamic") or (
                stage == "paper-walk" and prefix != "dynamic"
            )
            name = prefix
            if prefix.startswith("sdf"):
                defs.append("-DSDF=1")
                traces = False
                name = prefix.removeprefix("sdf").lstrip("-")
            target = "vulkan1.2" if traces else "vulkan1.1"
            if stage == "paper-guide":
                defs.append(f"-DAXIS={'xyz'.index(prefix)}")
            elif prefix == "dynamic":
                defs.append("-DDYNAMIC_WALK=1")
            elif name and name != "metrics" and stage not in ("prepare", "publish"):
                defs.append("-DTRACKED=1")
            if prefix.endswith("radiance"):
                defs.append("-DRADIANCE=1")
            if prefix.endswith("metrics"):
                defs.append("-DPLACEMENT_METRICS=1" if stage == "relocate" else "-DDDGI_METRICS=1")
            if prefix.startswith("variability") or prefix == "adgi":
                defs.append("-DVARIABILITY=1")
            if name.startswith("regional"):
                defs.append("-DREGIONAL=1")
            if prefix.startswith("adgi"):
                defs.append("-DADGI=1")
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
