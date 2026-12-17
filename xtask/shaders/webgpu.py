"""Regenerate the checked-in browser shaders from the native shader build inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
COOK = ROOT / "tools/sashiko-asset-cook/shaders"
sys.path.insert(0, str(COOK))
from wgsl import (CORE, STANDARD, MANIFEST, generate, run, shader_interface, standard_programs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--naga", default="naga")
    parser.add_argument("--slang", default="slangc")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="regenerate and compare every module")
    mode.add_argument("--validate-packaged", action="store_true",
                      help="check source/output digests and validate WGSL with Naga alone")
    args = parser.parse_args()
    if run([args.naga, "--version"]) != "30.0.0":
        parser.error("naga-cli 30.0.0 required")
    if not args.validate_packaged and run([args.slang, "-version"]) != "2026.1-52-gc8ddf20bb":
        parser.error("slangc from Vulkan SDK 1.4.341.1 required")
    catalog = standard_programs()
    recipe = {Path(name).name: record for name, record in catalog["modules"].items()}
    owners = json.loads(Path(__file__).with_name("verification-assets.json").read_bytes())
    modules = [module for module in sorted(CORE.glob("*/generated/vulkan/*.spv")) if module.name != "composite.frag.spv"]
    native_paths = {}
    packaged_paths = {}
    for name, record in catalog["modules"].items():
        if record["group"] == "virtual_shadow" or record.get("native_only", False):
            continue
        module = STANDARD / (name + ".spv")
        modules.append(module)
        assets = ROOT / owners[name]
        native_paths[module] = assets / "vulkan" / (name + ".spv")
        packaged_paths[module] = assets / "webgpu" / (name + ".wgsl")
    reviewed = COOK / "standard-reviewed.json"
    inputs = [Path(__file__).resolve(), COOK / "wgsl.py", reviewed, COOK / "standard-programs.json",
              *modules, *(STANDARD / path for path in json.loads(reviewed.read_bytes())["sources"])]
    outputs = [
        module.with_suffix(".wgsl") if module in native_paths
        else module.parent.parent / "webgpu" / module.with_suffix(".wgsl").name
        for module in modules
    ]
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        output_paths = {}
        standard_digests = {}
        for module, dest in zip(modules, outputs):
            native = native_paths.get(module, module)
            external = module in native_paths
            packaged = packaged_paths.get(module, dest)
            if external and dest.exists():
                raise SystemExit(f"obsolete crate WGSL: {dest.relative_to(ROOT)}")
            if external and packaged.is_file():
                output_paths[dest] = packaged
            if not args.validate_packaged or (external and dest not in output_paths):
                data = generate(native, work, args, recipe, source_folder=STANDARD if external else module.parent)
                if dest in output_paths:
                    if packaged.read_bytes().replace(b"\r\n", b"\n") != data:
                        raise SystemExit(f"stale application shader: {packaged.relative_to(ROOT)}")
                elif external:
                    # An application cook emits WGSL only if a browser uses this module.
                    # Validate the reviewed translation without adding it to the crate.
                    output_paths[dest] = work / dest.name
                elif args.check:
                    if dest.read_bytes() != data:
                        raise SystemExit(f"stale WGSL: {dest.relative_to(ROOT)}")
                else:
                    dest.write_bytes(data)
            source = output_paths.get(dest, dest)
            compiled = work / "wgsl-validation.spv"
            run([args.naga, source, compiled])
            native_abi, browser_abi = shader_interface(native), shader_interface(compiled)
            if native_abi != browser_abi:
                raise SystemExit(f"{dest.name}: incompatible WGSL interface: {browser_abi} != {native_abi}")
            if dest.is_relative_to(STANDARD):
                name = dest.relative_to(STANDARD).with_suffix("").as_posix()
                standard_digests[name] = hashlib.sha256(source.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
        manifest = {"input_sha256": digest(inputs, native_paths),
                    "wgsl_sha256": digest(outputs, output_paths),
                    "standard_modules": dict(sorted(standard_digests.items()))}
    if args.check or args.validate_packaged:
        if manifest != json.loads(MANIFEST.read_bytes()):
            raise SystemExit("stale WGSL package; run xtask/shaders/webgpu.py")
    else:
        MANIFEST.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
    index = STANDARD.parent / "src/shader_assets/digests.json"
    data = runtime_index(json.loads(reviewed.read_bytes())["modules"], standard_digests)
    if args.check or args.validate_packaged:
        if index.read_bytes() != data:
            raise SystemExit("stale renderer shader digest index")
    else:
        index.parent.mkdir(exist_ok=True)
        index.write_bytes(data)
    print(f"Validated {len(modules)} packaged WGSL modules.")


def runtime_index(native, browser):
    records = {name: [record["spv"], record["dxil"], browser.get(name)]
               for name, record in native.items()}
    return (json.dumps(records, sort_keys=True, indent=2) + "\n").encode()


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
