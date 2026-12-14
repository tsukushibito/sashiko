"""Regenerate the checked-in browser shaders from the native shader build inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CORE = ROOT / "crates/sashiko-renderer-core/shaders"
STANDARD = ROOT / "crates/sashiko-renderer/shaders"
MANIFEST = Path(__file__).with_name("webgpu-manifest.json")


def standard_programs():
    return json.loads(Path(__file__).with_name("standard-programs.json").read_bytes())


def run(args):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            encoding="utf-8", errors="replace")
    if result.returncode:
        raise RuntimeError(f"{' '.join(map(str, args))}\n{result.stdout}")
    return result.stdout.strip()


def generate(module, directory, args, recipe, *, source_folder=None):
    name = module.stem
    source_folder = module.parent if source_folder is None else source_folder
    out = directory / (name + ".wgsl")
    shader = recipe.get(name) if source_folder == STANDARD else None
    includes = []
    if shader:
        paths = standard_programs()["groups"][shader["group"]]["includes"]
        for folder in sorted({(STANDARD / path).parent for path in paths}):
            includes.extend(["-I", folder])
    # DXC lowers isfinite(float3) in the lighting include to a vector OpLogicalOr,
    # which Naga 30 rejects. Slang compiles those stages directly from the same HLSL.
    if name.endswith(".frag") and source_folder == STANDARD and (
        Path(recipe[name]["source"]).name in ("pbr.frag.hlsl", "gbuffer.frag.hlsl",
                                   "deferred_lighting.frag.hlsl", "toon.frag.hlsl")
    ):
        shader = recipe[name]
        # The CPU writes columns as consecutive HLSL rows. Set the default
        # explicitly for matrix arrays as well as individual row_major members.
        run([args.slang, STANDARD / shader["source"], *includes, "-entry", "main", "-stage", "fragment",
             "-target", "wgsl", "-matrix-layout-row-major", "-D__spirv__=1",
             *["-D" + d for d in shader["defines"]], "-o", out])
    elif name == "frustum_visibility.comp":
        run([args.slang, STANDARD / recipe[name]["source"], *includes, "-entry", "main",
             "-stage", "compute", "-target", "wgsl", "-matrix-layout-row-major", "-o", out])
    elif (source_folder.is_relative_to(CORE) and name.endswith(".comp")) or name == "skin.comp":
        # The storage buffer shader only writes. WebGPU exposes read_write
        # as the declaration and has no write-only storage buffer type.
        adjusted = directory / "storage.spv"
        data = module.read_bytes()
        words = struct.unpack(f"<{len(data) // 4}I", data)
        result = bytearray(data[:20])
        for opcode, operands, instruction in instructions(words):
            if ((opcode == 71 and operands[1] == 25)
                    or (opcode == 72 and operands[2] == 25)):  # NonReadable
                continue
            result.extend(data[4 * instruction.start:4 * instruction.stop])
        adjusted.write_bytes(result)
        run([args.naga, adjusted, out])
    else:
        run([args.naga, module, out])
    source = out.read_text(encoding="utf-8")
    # Slang 2026.1 emits a float texture for the Dref operand and a scalar
    # swizzle for its Load. WGSL requires a depth texture for this shadow map.
    if "textureSampleCompareLevel((shadow_image0_0)" in source:
        source = source.replace("var shadow_image0_0 : texture_2d<f32>",
                                "var shadow_image0_0 : texture_depth_2d")
        source = re.sub(r"(textureLoad\(\(shadow_image0_0\)[^;\n]*\))\.x\b", r"\1", source)
    # Inline words use a per-draw aligned uniform slice on WebGPU.
    source = source.replace("var<immediate>", "@group(0) @binding(255) var<uniform>")
    # This Slang revision prints its HLSL qualifier verbatim, but WGSL
    # has no precise qualifier. Keep each multiplication/addition explicit.
    source = source.replace("precise var ", "var ")
    # Slang can duplicate an interpolation qualifier onto a private helper
    # struct. Only the actual stage IO (with a location) has interpolation.
    source = re.sub(r"(?m)^( *)@interpolate\(flat\) +(?=\w+\s*:)", r"\1", source)
    source = "\n".join(line.rstrip() for line in source.splitlines()).rstrip() + "\n"
    out.write_text(source, encoding="utf-8", newline="\n")
    return out.read_bytes()


def instructions(words):
    position = 5  # little-endian module header
    while position < len(words):
        header = words[position]
        word_count, opcode = header >> 16, header & 0xffff
        if not word_count or position + word_count > len(words):
            raise ValueError("invalid SPIR-V instruction length")
        yield opcode, words[position + 1:position + word_count], slice(position, position + word_count)
        position += word_count


def shader_interface(module):
    """Read only the ABI instructions from a compiler-produced SPIR-V module."""
    data = module.read_bytes()
    words = struct.unpack(f"<{len(data) // 4}I", data)
    groups, bindings = {}, {}
    has_inline = False
    stage = local_size = None
    for opcode, operands, _ in instructions(words):
        if opcode == 15:  # OpEntryPoint, execution model
            stage = operands[0]
        elif opcode == 16 and operands[1] == 17:  # OpExecutionMode LocalSize
            local_size = operands[2:]
        elif opcode == 71 and operands[1] == 33:  # OpDecorate Binding
            bindings[operands[0]] = operands[2]
        elif opcode == 71 and operands[1] == 34:  # OpDecorate DescriptorSet
            groups[operands[0]] = operands[2]
        elif opcode == 59 and operands[2] == 9:  # OpVariable PushConstant
            has_inline = True
    slots = {(groups[id_], binding) for id_, binding in bindings.items()}
    if has_inline:
        slots.add((0, 255))
    return stage, local_size, slots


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
    reviewed = Path(__file__).with_name("standard-reviewed.json")
    inputs = [Path(__file__).resolve(), reviewed, Path(__file__).with_name("standard-programs.json"),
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
            raise SystemExit("stale WGSL package; run tools/shaders/webgpu.py")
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
