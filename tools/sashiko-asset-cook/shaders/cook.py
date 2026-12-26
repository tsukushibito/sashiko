"""Cook selected reviewed standard shaders into an application's asset directory."""

import argparse
from functools import cache
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[3]
STANDARD = ROOT / "crates/sashiko-renderer-pbr/shaders"
REVIEWS = STANDARD.parent / "src/shader_assets"
MANIFEST = REVIEWS / "webgpu-manifest.json"
LOCK = Path(__file__).with_name("dxil-toolchain.json")
STAGES = {"vert": "vs_6_0", "frag": "ps_6_0", "comp": "cs_6_0"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


@cache
def checked_tool(path, expected):
    if digest(path.read_bytes()) != expected:
        raise ValueError(f"unexpected shader tool: {path}")
    return path


@cache
def reviewed_programs():
    catalog_path = Path(__file__).with_name("standard-programs.json")
    catalog_bytes = catalog_path.read_text(encoding="utf-8").encode()
    catalog = json.loads(catalog_bytes)
    reviewed = json.loads((REVIEWS / "standard-reviewed.json").read_bytes())
    if digest(catalog_bytes) != reviewed["programs_sha256"]:
        raise ValueError("standard shader recipes differ from review")
    lock_bytes = LOCK.read_bytes()
    lock = json.loads(lock_bytes)
    # The lock is hashed as LF text by the manifest generator.
    if digest(lock_bytes.replace(b"\r\n", b"\n")) != reviewed["toolchain_sha256"]:
        raise ValueError("shader toolchain lock differs from reviewed manifest")
    return catalog, reviewed, lock


@cache
def browser_programs():
    return json.loads(MANIFEST.read_bytes())["standard_modules"]


def cook(module, backend, output, sdk, bridge=None):
    catalog, reviewed, lock = reviewed_programs()
    if module not in catalog["modules"]:
        raise ValueError(f"unknown standard shader: {module}")
    relative = Path(module)
    recipe = catalog["modules"][module]
    group = catalog["groups"][recipe["group"]]
    inputs = {}
    for name in [recipe["source"], *group["includes"]]:
        path = STANDARD / name
        data = path.read_text(encoding="utf-8").encode()
        if digest(data) != reviewed["sources"][name]:
            raise ValueError(f"reviewed source has changed: {path}")
        if path.name in inputs:
            raise ValueError(f"duplicate shader include name: {path.name}")
        inputs[path.name] = data
    extension = {"d3d12": "dxil", "vulkan": "spv", "webgpu": "wgsl"}[backend]
    if backend == "webgpu":
        inventory = browser_programs()
        if relative.as_posix() not in inventory:
            raise ValueError(f"no reviewed WebGPU shader for {module}")
        expected = inventory[relative.as_posix()]
    else:
        expected = reviewed["modules"][module][extension]
    destination = output / backend / relative.parent / (relative.name + "." + extension)
    if destination.is_file() and digest(destination.read_bytes()) == expected:
        return
    if backend == "webgpu":
        if bridge is None:
            raise ValueError("WebGPU cook requires the workspace WGSL bridge")
        validator = checked_tool(sdk / "Bin/spirv-val.exe", lock["files"]["spirv-val.exe"])
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
            work = Path(temp)
            native_path = Path("vulkan") / (module + ".spv")
            native = output / native_path
            if not native.is_file() or digest(native.read_bytes()) != reviewed["modules"][module]["spv"]:
                cook(module, "vulkan", work, sdk)
                native = work / native_path
            result = work / (relative.name + ".wgsl")
            bridge(native, result, work, validator)
            if digest(result.read_bytes()) != expected:
                raise ValueError(f"compiled {module} differs from reviewed WGSL")
            result.replace(destination)
        return
    compiler = sdk / "Bin/dxc.exe"
    for path in (compiler, compiler.with_name("dxcompiler.dll")):
        checked_tool(path, lock["files"][path.name])
    profile = recipe.get("profile", STAGES[relative.suffix[1:]])
    args = [compiler, *lock["dxc_arguments"], "-T", profile]
    for define in recipe["defines"]:
        args.extend(["-D", define])
    args.append(Path(recipe["source"]).name)
    if backend == "vulkan":
        args.extend(group["spirv_arguments"])
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        work = Path(temp)
        for name, data in inputs.items():
            (work / name).write_bytes(data)
        artifact = work / "module"
        subprocess.run([*args, "-Fo", "module"], cwd=work, check=True)
        if digest(artifact.read_bytes()) != expected:
            raise ValueError(f"compiled {module} differs from reviewed {backend} artifact")
        artifact.replace(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backend", choices=("d3d12", "vulkan"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--sdk", type=Path, default=os.environ.get("VULKAN_SDK"))
    parser.add_argument("--plan", type=Path, help="JSON module map emitted by sashiko-asset-cook shader plan")
    parser.add_argument("modules", nargs="*")
    args = parser.parse_args()
    if args.sdk is None:
        parser.error("set VULKAN_SDK or pass --sdk")
    if bool(args.plan) == bool(args.modules):
        parser.error("provide either --plan or one or more module names")
    modules = args.modules
    if args.plan:
        plan = json.loads(args.plan.read_text(encoding="utf-8-sig"))
        extension = {"d3d12": "dxil", "vulkan": "spv", "webgpu": "wgsl"}[args.backend]
        if not isinstance(plan, dict) or not plan or any(
            path != f"{module}.{extension}" for module, path in plan.items()
        ):
            parser.error(f"invalid shader plan for {args.backend}")
        modules = list(plan)
    for module in dict.fromkeys(modules):
        cook(module, args.backend, args.output, args.sdk)


if __name__ == "__main__":
    main()
