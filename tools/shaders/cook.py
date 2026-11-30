"""Cook selected reviewed standard shaders into an application's asset directory."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace

import webgpu


ROOT = Path(__file__).resolve().parents[2] / "crates"
STANDARD = ROOT / "sashiko-renderer/shaders"
LOCK = ROOT / "sashiko-renderer-core/shaders/dxil-toolchain.json"
STAGES = {"vert": "vs_6_0", "frag": "ps_6_0", "comp": "cs_6_0"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sources(folder, manifest, recipe):
    files = {recipe["source"]: recipe["source_utf8_lf"], **manifest["includes"]}
    result = {}
    for name, expected in files.items():
        path = folder / name
        if not path.exists():
            path = STANDARD / name
        data = path.read_text(encoding="utf-8").encode()
        if digest(data) != expected:
            raise ValueError(f"reviewed source has changed: {path}")
        result[name] = data
    return result


def cook(module, backend, output, sdk, naga="naga"):
    relative = Path(module)
    if relative.parent not in (Path("."), Path("virtual_shadow"), Path("output")):
        raise ValueError(f"unknown standard shader folder: {module}")
    folder = STANDARD / relative.parent
    if relative.parent == Path("output"):
        manifest = json.loads((LOCK.parent / "dxil/manifest.json").read_bytes())
        reviewed = manifest["artifacts"]["../../sashiko-renderer/shaders/" + relative.as_posix()]
        recipe = dict(reviewed, source=relative.name.replace("_linear.frag", ".frag") + ".hlsl",
                      spv=reviewed["spirv"], defines=(
                          ["RENDERER_LINEAR_OUTPUT=1"] if relative.name.endswith("_linear.frag") else []))
        manifest["includes"] = {}
        manifest["spirv_arguments"] = ["-spirv", "-fspv-target-env=vulkan1.1"]
    else:
        manifest = json.loads((folder / "manifest.json").read_bytes())
        recipe = manifest["artifacts"][relative.name]
    inputs = sources(folder, manifest, recipe)
    lock_bytes = LOCK.read_bytes()
    lock = json.loads(lock_bytes)
    # The lock is hashed as LF text by the manifest generator.
    if digest(lock_bytes.replace(b"\r\n", b"\n")) != manifest["toolchain_sha256"]:
        raise ValueError("shader toolchain lock differs from reviewed manifest")
    extension = {"d3d12": "dxil", "vulkan": "spv", "webgpu": "wgsl"}[backend]
    if backend == "webgpu":
        inventory = json.loads(webgpu.MANIFEST.read_bytes())["standard_modules"]
        if relative.as_posix() not in inventory:
            raise ValueError(f"no reviewed WebGPU shader for {module}")
        expected = inventory[relative.as_posix()]
    else:
        expected = recipe[extension]
    destination = output / backend / relative.parent / (relative.name + "." + extension)
    if destination.is_file() and digest(destination.read_bytes()) == expected:
        return
    if backend == "webgpu":
        slang = sdk / "Bin/slangc.exe"
        if webgpu.run([naga, "--version"]) != "30.0.0":
            raise ValueError("naga-cli 30.0.0 required")
        if webgpu.run([slang, "-version"]) != "2026.1-52-gc8ddf20bb":
            raise ValueError("slangc from Vulkan SDK 1.4.341.1 required")
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
            work = Path(temp)
            cook(module, "vulkan", work, sdk)
            native = work / "vulkan" / relative.with_suffix(relative.suffix + ".spv")
            args = SimpleNamespace(naga=naga, slang=slang)
            data = webgpu.generate(native, work, args, {relative.name: recipe}, source_folder=folder)
            if digest(data) != expected:
                raise ValueError(f"compiled {module} differs from reviewed WGSL")
            result = work / (relative.name + ".wgsl")
            check = work / "validated.spv"
            webgpu.run([naga, result, check])
            if webgpu.shader_interface(check) != webgpu.shader_interface(native):
                raise ValueError(f"WebGPU interface mismatch for {module}")
            result.replace(destination)
        return
    compiler = sdk / "Bin/dxc.exe"
    for path in (compiler, compiler.with_name("dxcompiler.dll")):
        if digest(path.read_bytes()) != lock["files"][path.name]:
            raise ValueError(f"unexpected compiler: {path}")
    profile = recipe.get("profile", STAGES[relative.suffix[1:]])
    args = [compiler, *lock["dxc_arguments"], "-T", profile]
    for define in recipe["defines"]:
        args.extend(["-D", define])
    args.append(recipe["source"])
    if backend == "vulkan":
        args.extend(manifest["spirv_arguments"])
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
    parser.add_argument("--backend", choices=("d3d12", "vulkan", "webgpu"), required=True)
    parser.add_argument("--naga", default="naga")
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
        cook(module, args.backend, args.output, args.sdk, args.naga)


if __name__ == "__main__":
    main()
