"""Review or verify browser shaders against the native shader interfaces."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

from sample_assets import browser_owner, owners_for

ROOT = Path(__file__).resolve().parents[2]
COOK = ROOT / "tools/sashiko-asset-cook/shaders"
sys.path.insert(0, str(COOK))
from wgsl import CORE, STANDARD, MANIFEST, check_tools, generate, standard_programs, validate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--naga", default="naga")
    parser.add_argument("--slang", default="slangc")
    parser.add_argument("--jobs", type=int, default=min(6, os.cpu_count() or 1))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="regenerate and compare every module")
    mode.add_argument("--validate-packaged", action="store_true",
                      help="check source/output digests and validate WGSL with Naga alone")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    check_tools(args.naga, None if args.validate_packaged else args.slang)
    catalog = standard_programs()
    recipe = {Path(name).name: record for name, record in catalog["modules"].items()}
    owners = owners_for(ROOT)
    modules = [module for module in sorted(CORE.glob("*/generated/vulkan/*.spv")) if module.name != "composite.frag.spv"]
    native_paths = {}
    packaged_paths = {}
    for name, record in catalog["modules"].items():
        if record["group"] == "virtual_shadow" or record.get("native_only", False):
            continue
        module = STANDARD / (name + ".spv")
        modules.append(module)
        native_paths[module] = ROOT / owners[name] / "vulkan" / (name + ".spv")
        packaged_paths[module] = ROOT / browser_owner(owners[name]) / "webgpu" / (name + ".wgsl")
    reviewed = MANIFEST.with_name("standard-reviewed.json")
    inputs = [Path(__file__).resolve(), COOK / "wgsl.py", reviewed, COOK / "standard-programs.json",
              *modules, *(STANDARD / path for path in json.loads(reviewed.read_bytes())["sources"])]
    outputs = [
        module.with_suffix(".wgsl") if module in native_paths
        else module.parent.parent / "webgpu" / module.with_suffix(".wgsl").name
        for module in modules
    ]
    output_paths = {dest: packaged_paths.get(module, dest) for module, dest in zip(modules, outputs)}

    def process(module, dest):
        native = native_paths.get(module, module)
        source = output_paths[dest]
        if not native.is_file() or (args.validate_packaged and not source.is_file()):
            raise SystemExit(f"missing cooked shader for {dest.name}, run cargo xtask shaders cook --backend all")
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            if args.validate_packaged:
                return validate(native, source, work, args.naga)
            folder = STANDARD if module in native_paths else module.parent
            data = generate(native, work, args, recipe, source_folder=folder)
            validate(native, work / dest.name, work, args.naga)
            if args.check:
                if not source.is_file() or source.read_bytes().replace(b"\r\n", b"\n") != data:
                    raise SystemExit(f"stale WGSL: {source.relative_to(ROOT)}")
            else:
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_bytes(data)

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(process, modules, outputs))
    standard_digests = {
        module.relative_to(STANDARD).with_suffix("").as_posix():
            hashlib.sha256(source.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
        for module, source in packaged_paths.items()
    }
    manifest = {"input_sha256": digest(inputs, native_paths),
                "wgsl_sha256": digest(outputs, output_paths),
                "standard_modules": dict(sorted(standard_digests.items()))}
    if args.check or args.validate_packaged:
        if manifest != json.loads(MANIFEST.read_bytes()):
            raise SystemExit("stale WGSL package; run xtask/shaders/webgpu.py")
    else:
        MANIFEST.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"Validated {len(modules)} WGSL modules.")


def digest(files, paths=None):
    index = hashlib.sha256()
    for path in sorted(files, key=lambda p: p.as_posix()):
        data = (paths.get(path, path) if paths else path).read_bytes()
        if path.suffix != ".spv":
            data = data.replace(b"\r\n", b"\n")
        index.update(path.relative_to(ROOT).as_posix().encode() + b"\0" + hashlib.sha256(data).digest())
    return index.hexdigest()


if __name__ == "__main__":
    main()
