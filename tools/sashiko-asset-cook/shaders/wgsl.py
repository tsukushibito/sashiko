"""Translate reviewed native shader inputs and compare browser shader interfaces."""
from functools import cache
import json
from pathlib import Path
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[3]
CORE = ROOT / "crates/sashiko-renderer-core/shaders"
STANDARD = ROOT / "crates/sashiko-renderer/shaders"
REVIEWS = STANDARD.parent / "src/shader_assets"
MANIFEST = REVIEWS / "webgpu-manifest.json"


@cache
def standard_programs():
    return json.loads(Path(__file__).with_name("standard-programs.json").read_bytes())


def run(args):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            encoding="utf-8", errors="replace")
    if result.returncode:
        raise RuntimeError(f"{' '.join(map(str, args))}\n{result.stdout}")
    return result.stdout.strip()


@cache
def check_tools(naga, slang=None):
    if run([naga, "--version"]) != "30.0.0":
        raise ValueError("naga-cli 30.0.0 required")
    if slang is not None and run([slang, "-version"]) != "2026.1-52-gc8ddf20bb":
        raise ValueError("slangc from Vulkan SDK 1.4.341.1 required")


def validate(native, source, work, naga):
    compiled = work / "validated.spv"
    run([naga, source, compiled])
    native_abi, browser_abi = shader_interface(native), shader_interface(compiled)
    if native_abi != browser_abi:
        raise ValueError(f"{source.name}: incompatible WGSL interface: {browser_abi} != {native_abi}")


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
        Path(recipe[name]["source"]).name in ("pbr.frag.hlsl", "toon.frag.hlsl")
    ):
        shader = recipe[name]
        fragment(args.slang, STANDARD / shader["source"], includes, shader["defines"], out)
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
    return normalize(out)


def fragment(slang, source, includes, defines, out):
    # CPU columns are stored as consecutive HLSL rows, including matrix arrays.
    run([slang, source, *includes, "-entry", "main", "-stage", "fragment",
         "-target", "wgsl", "-matrix-layout-row-major", "-D__spirv__=1",
         *["-D" + d for d in defines], "-o", out])


def normalize(out):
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

def material(work, naga, slang, source, defines):
    """Same pinned translation and interface checks for a specialized stage."""
    check_tools(naga, slang)
    native = work / "module.spv"
    (work / "module").replace(native)
    out = work / "module.wgsl"
    if source == "pbr.frag.hlsl":
        fragment(slang, work / source, ["-I", work], defines, out)
    else:
        run([naga, native, out])
    normalize(out)
    validate(native, out, work, naga)


if __name__ == "__main__":
    import sys
    material(Path(sys.argv[1]), *sys.argv[2:5], sys.argv[5:])
