"""Cook the local shader inputs for samples, captures and renderer tests."""
import argparse
from functools import partial
import wgsl
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

from sample_assets import FIXTURES, REFLECTION, SAMPLES, browser_owner, owners_for
from verify_pipeline_manifest import COOK, verify_standard

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / COOK))
from cook import browser_programs, checked_tool, cook, digest, reviewed_programs


def reflect(module, backend, output, sdk):
    _, reviewed, lock = reviewed_programs()
    spirv = backend == "vulkan"
    suffix = "spirv-reflection.json" if spirv else "reflection.txt"
    expected = reviewed["modules"][module][suffix]
    dest = ROOT / FIXTURES / "reflection" / (module + "." + suffix)
    if dest.is_file() and digest(dest.read_bytes()) == expected:
        return
    if spirv:
        tool = checked_tool(sdk / "Bin/spirv-cross.exe", lock["files"]["spirv-cross.exe"])
        args = [tool, output / backend / (module + ".spv"), "--reflect"]
    else:
        tool = checked_tool(sdk / "Bin/dxc.exe", lock["files"]["dxc.exe"])
        checked_tool(tool.with_name("dxcompiler.dll"), lock["files"]["dxcompiler.dll"])
        args = [tool, "-dumpbin", output / backend / (module + ".dxil")]
    data = subprocess.check_output(args).replace(b"\r\n", b"\n")
    if not spirv:
        data = re.sub(rb"(?m)[ \t]+$", b"", data[:data.index(b"target datalayout = ")])
    if digest(data) != expected:
        raise ValueError(f"reflection differs from review: {module}.{suffix}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as temp:
        path = Path(temp) / dest.name
        path.write_bytes(data)
        path.replace(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backend", choices=("native", "vulkan", "d3d12", "webgpu", "all"), default="native")
    parser.add_argument("--jobs", type=int, default=min(6, os.cpu_count() or 1))
    parser.add_argument("--sdk", type=Path, default=os.environ.get("VULKAN_SDK"))
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    if not args.sdk:
        parser.error("select the pinned Vulkan SDK with --sdk or VULKAN_SDK")
    sdk = args.sdk.resolve()
    verify_standard(ROOT, sources_only=True)
    owners = owners_for(ROOT)
    if missing := REFLECTION - owners.keys():
        raise ValueError(f"unknown ABI fixture modules: {sorted(missing)}")
    native = ("vulkan", "d3d12")
    backends = {"native": native, "all": (*native, "webgpu")}.get(args.backend, (args.backend,))
    bridge = partial(wgsl.generate, wgsl.build()) if "webgpu" in backends else None
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for backend in backends:
            def prepare(name):
                output = ROOT / (browser_owner(owners[name]) if backend == "webgpu" else owners[name])
                cook(name, backend, output, sdk, bridge)
                if backend != "webgpu" and name in REFLECTION:
                    reflect(name, backend, output, sdk)

            modules = (list(browser_programs()) if backend == "webgpu" else
                       [name for name, owner in owners.items() if owner in SAMPLES])
            list(pool.map(prepare, modules))
            print(f"Prepared {len(modules)} reviewed {backend} modules.", flush=True)


if __name__ == "__main__":
    main()
