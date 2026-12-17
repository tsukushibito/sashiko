"""Rebuild and verify the two reviewed, built-in physics kernels."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
SHADERS = HERE.parents[1] / "crates/sashiko-physics/shaders"
LAYOUT = {
    "independent": [("boxes", 64), ("result", 32)],
    "rays": [("scene", 4), ("rays", 32), ("results", 32)],
}


def run(*command):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def verify(name, spv, dxil):
    entry, = spv["entryPoints"]
    if (entry["name"], entry["mode"], entry["workgroup_size"]) != ("main", "comp", [64, 1, 1]):
        raise ValueError(f"{name}: unexpected entry point {entry}")
    if "NumThreads=(64,1,1)" not in dxil:
        raise ValueError(f"{name}: DXIL thread count")
    expected = LAYOUT[name]
    bindings = sorted(spv["ssbos"], key=lambda slot: slot["binding"])
    if any(spv.get(k) for k in ("ubos", "push_constants", "images", "textures", "separate_images", "separate_samplers")):
        raise ValueError(f"{name}: unexpected binding type")
    for index, (slot, (label, stride)) in enumerate(zip(bindings, expected, strict=True)):
        output = index == len(expected) - 1
        access = "writeonly" if output else "readonly"
        member, = spv["types"][slot["type"]]["members"]
        if (slot["name"], slot["set"], slot["binding"], member["array_stride"], slot[access]) != (label, 0, index, stride, True):
            raise ValueError(f"{name}: SPIR-V binding {slot}")
        register = ("u" if output else "t") + str(index)
        if not re.search(rf"^; {label}\s+.*\s{register}\s+1\s*$", dxil, re.MULTILINE):
            raise ValueError(f"{name}: missing DXIL {label} at {register}")
    strides = re.findall(r"\$Element;[^\n]*Size:\s+(\d+)", dxil)
    if list(map(int, strides)) != [size for _, size in expected if size != 4]:
        raise ValueError(f"{name}: unexpected DXIL record sizes {strides}")


def check_package(write=False):
    digest = {
        path.name: hashlib.sha256(path.read_bytes()).hexdigest()
        for kernel in LAYOUT
        for ext in ("hlsl", "spv", "dxil")
        for path in [SHADERS / f"{kernel}.comp.{ext}"]
    }
    manifest = SHADERS / "checksums.json"
    if write:
        manifest.write_text(json.dumps(digest, indent=2, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    if json.loads(manifest.read_text(encoding="utf-8")) != digest:
        raise ValueError("Physics shader source/binary mismatch. Rebuild with the pinned SDK and review the result.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=os.environ.get("VULKAN_SDK"))
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--write", action="store_true", help="replace artifacts after review")
    action.add_argument("--check-package", action="store_true", help="check committed hashes without an SDK")
    args = parser.parse_args()
    if args.check_package:
        check_package()
        return
    if not args.sdk:
        parser.error("set VULKAN_SDK or use --sdk")
    lock = json.loads((HERE.parents[1] / "tools/sashiko-asset-cook/shaders/dxil-toolchain.json").read_text(encoding="utf-8"))
    tools = args.sdk / "Bin"
    for tool in ("dxc.exe", "dxcompiler.dll", "spirv-val.exe", "spirv-cross.exe"):
        if hashlib.sha256((tools / tool).read_bytes()).hexdigest() != lock["files"][tool]:
            raise ValueError(f"unexpected {tool}")
    dxc = tools / "dxc.exe"
    artifacts = {}
    with tempfile.TemporaryDirectory() as tmp:
        for name in LAYOUT:
            stem = f"{name}.comp"
            source = SHADERS / (stem + ".hlsl")
            flags = [*lock["dxc_arguments"], "-T", "cs_6_0"]
            spv = Path(tmp) / (stem + ".spv")
            dxil = Path(tmp) / (stem + ".dxil")
            run(dxc, *flags, "-spirv", "-fspv-target-env=vulkan1.1", "-fvk-stage-io-order=decl", source, "-Fo", spv)
            run(dxc, *flags, source, "-Fo", dxil)
            run(tools / "spirv-val.exe", "--target-env", "vulkan1.3", spv)
            layout = json.loads(run(tools / "spirv-cross.exe", spv, "--reflect"))
            verify(name, layout, run(dxc, "-dumpbin", dxil))
            for path in (spv, dxil):
                artifacts[SHADERS / path.name] = path.read_bytes()
    for path, data in artifacts.items():
        if args.write:
            path.write_bytes(data)
        elif data != path.read_bytes():
            raise ValueError(f"{path.name} differs from reviewed binary")
        print(path.name, hashlib.sha256(data).hexdigest())
    check_package(write=args.write)


if __name__ == "__main__":
    main()
