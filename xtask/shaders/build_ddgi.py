"""Build and validate embedded DDGI kernels, and verify their reviewed inventory."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile


def dxil(module, scratch, ray_query):
    # D3D12 root descriptors do not contain lengths. Replace SPIRV-Cross
    # ByteAddressBuffer.GetDimensions calls with the bound byte ranges.
    # Texture dimensions still come from the typed texture descriptor.
    model = "65" if ray_query else "60"
    source = subprocess.check_output([
        "spirv-cross", module, "--hlsl", "--shader-model", model,
    ], text=True)
    sizes = dict(re.findall(
        r"ByteAddressBuffer (\w+) : register\([tu](\d+), space0\)", source))
    for name, index in sizes.items():
        if int(index) >= 7:
            raise ValueError(f"{module}: buffer register exceeds dispatch ABI")
        source = re.sub(
            rf"\b{name}\.GetDimensions\((\w+)\);",
            rf"\1 = ddgiSize{index};", source)
    source = re.sub(r"cbuffer SPIRV_Cross_NumWorkgroups\s*\{[^}]+\};", "", source)
    source = re.sub(r"SPIRV_Cross_NumWorkgroups_\d+_count\.x", "ddgiGroupsX", source)
    if re.search(r"(?<!Tex)\.GetDimensions\(|SPIRV_Cross_NumWorkgroups", source):
        raise ValueError(f"{module}: unhandled resource query")
    source = ("cbuffer DispatchInfo : register(b15) { "
              + "".join(f"uint ddgiSize{i}; " for i in range(7))
              + "uint ddgiGroupsX; };\n" + source)
    hlsl = scratch / "kernel.hlsl"
    hlsl.write_text(source, encoding="utf-8")
    path = module.with_suffix(".dxil")
    subprocess.run(["dxc", "-T", "cs_6_" + model[1], "-E", "main", "-Ges",
                    "-Fo", path, hlsl], check=True)
    return path.name


def wgsl(stage, defs, module, scratch, naga):
    # WGSL has read_write storage, scalar atomics and no isinf/isnan.
    spv = scratch / "browser.spv"
    path = module.with_suffix(".wgsl")
    subprocess.run(["glslangValidator", "-V", "--target-env", "vulkan1.1",
                    *defs, "-DDDGI_WGSL=1", stage + ".comp", "-o", spv],
                   cwd=module.parent, check=True)
    subprocess.run(["spirv-val", spv], check=True)
    subprocess.run([naga, spv, path], check=True)
    # Preserve uniform workgroup builtins across Naga's private-variable
    # entry wrapper. Private copies remain for helpers without barriers.
    source = path.read_text(encoding="utf-8")
    head, separator, body = source.partition("fn main_1() {")
    if not separator:
        raise ValueError(f"{path}: unexpected Naga entry point")
    main, wrapper = body.split("@compute")
    builtins = [v for v in ("gl_WorkGroupID", "gl_NumWorkGroups")
                if v + "_1" in main]
    for v in builtins:
        main = main.replace(v + "_1", v + "Arg")
    params = ", ".join(v + "Arg: vec3<u32>" for v in builtins)
    wrapper = wrapper.replace("main_1();", f"main_1({', '.join(builtins)});")
    source = head + f"fn main_1({params}) {{" + main + "@compute" + wrapper
    if "fn ddgiUniform" in source:
        source, count = re.subn(
            r"workgroupBarrier\(\);\s*let (\w+) = ddgiDecision;\s*(\w+ = \1;)\s*workgroupBarrier\(\);",
            r"let \1 = workgroupUniformLoad(&ddgiDecision); \2", source)
        if count != 1:
            raise ValueError(f"{path}: missing workgroup decision")
    # Naga prints FLT_MAX rounded just above the WGSL literal range.
    source = source.replace("340282350000000000000000000000000000000f", "0x1.fffffep+127f")
    source = "\n".join(line.rstrip() for line in source.splitlines()) + "\n"
    path.write_text(source, encoding="utf-8", newline="\n")
    subprocess.run([naga, path], check=True)
    return path.name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--update-manifest",
        action="store_true",
        help="write hashes after reviewing source and ABI changes",
    )
    parser.add_argument("--naga", default="naga")
    args = parser.parse_args()
    if subprocess.check_output([args.naga, "--version"], text=True).strip() != "30.0.0":
        parser.error("naga-cli 30.0.0 required")
    tools = Path(__file__).resolve().parent
    shaders = tools.parents[1] / "crates/sashiko-renderer/shaders/ddgi"
    variants = {
        "as-surfaces": [""],
        "as-intersect": [""],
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
            "placement-search.glsl",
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
            traces = stage in ("as-intersect", "trace", "sample", "relocate", "paper-pilot", "paper-dynamic") or (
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
            if (stage.startswith(("paper-", "adgi-", "variability"))
                    or "metrics" in prefix or prefix.startswith(("adgi", "variability"))):
                continue
            with tempfile.TemporaryDirectory() as tmp:
                scratch = Path(tmp)
                files.add(dxil(shaders / output, scratch, traces))
                if not traces and stage != "as-surfaces" and (stage != "blend" or prefix.startswith("sdf")):
                    files.add(wgsl(stage, defs, shaders / output, scratch, args.naga))
    inventory = {}
    for name in sorted(files):
        path = shaders / name
        data = path.read_bytes()
        if path.suffix not in (".spv", ".dxil"):
            data = data.replace(b"\r\n", b"\n")
        inventory[path.name] = hashlib.sha256(data).hexdigest()
    manifest = shaders.parents[1] / "src/shader_assets/ddgi-reviewed.json"
    if args.update_manifest:
        manifest.write_bytes((json.dumps(inventory, indent=2) + "\n").encode())
    elif inventory != json.loads(manifest.read_bytes()):
        raise SystemExit(
            "generated DDGI shader inventory differs from the reviewed hashes"
        )


if __name__ == "__main__":
    main()
