"""Compile the watercolor stages. Never approve new binaries during cook."""

import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile

from cook import LOCK, ROOT, STAGES, browser_programs, checked_tool, cook, digest, reviewed_programs

CRATE = ROOT / "crates/sashiko-renderer-watercolor"
REVIEW = CRATE / "shaders.sha256"
NATIVE = ("vulkan", "d3d12")
EXT = {"vulkan": "spv", "d3d12": "dxil", "webgpu": "wgsl"}
SPIRV = ["-spirv", "-fspv-target-env=vulkan1.1", "-fvk-stage-io-order=decl"]
SDR = ("output/sdr.frag", "output/sdr_linear.frag", "output/sdr_fxaa.frag", "output/sdr_fxaa_linear.frag")
WEBGPU_LAB = (*SDR, "skin.comp")
# Native registers match set zero. Inline data uses b7 in DXIL and
# PushConstant in SPIR-V. See also programs.rs.
ABI = {
    "shadow.vert": ("cb7",),
    "near.vert": ("cb7", "cb9"),
    "detail.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4", "t10"),
    "detailMirror.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4", "cb5", "t10"),
    "cast.vert": ("cb7", "cb9"),
    "batch.vert": ("cb0", "cb7", "cb9", "t1", "s2"),
    "batch.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4"),
    "reflected.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4", "cb5"),
    "wash.vert": ("cb0", "cb7", "t1", "s2"),
    "wash.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4"),
    "points.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4"),
    "mirror.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4", "cb5"),
    "water.frag": ("cb0", "cb7", "t1", "s2", "t3", "s4", "cb5", "t6", "s8"),
    "finish.frag": ("cb0", "t1", "s2"),
    "contact.frag": ("cb0", "t1", "t2", "t3", "s4", "t5"),
    "reduce.frag": ("cb0", "t1", "t2", "t3", "s4"),
    "horizontal.frag": ("cb0", "t1", "t2", "t3", "s4"),
    "vertical.frag": ("cb0", "t1", "t2", "t3", "s4"),
    "paper.frag": ("cb0", "t1", "t2", "t3", "t4", "t5", "s6", "s7", "t8"),
}


ABI["contactPaper.frag"] = ABI["paper.frag"]
ABI["inspect.frag"] = ABI["detail.frag"]
DITHER = {"dither.vert": "batch.vert", "dither.frag": "batch.frag",
          "ditherDetail.frag": "detail.frag", "ditherInspect.frag": "inspect.frag"}
for stage, base in DITHER.items():
    ABI[stage] = ABI[base]


def sources():
    files = sorted((CRATE / "shaders").glob("*.hlsl*"))
    inputs = {p.name: p.read_text(encoding="utf-8").encode() for p in files}
    if {n.removesuffix(".hlsl") for n in inputs if n.endswith(".hlsl")} != ABI.keys():
        raise ValueError("watercolor shader inventory mismatch")
    return inputs


def manifest(inputs):
    review = {name: digest(data) for name, data in inputs.items()}
    for path in [LOCK, Path(__file__)]:
        review[path.name] = digest(path.read_text(encoding="utf-8").encode())
    return review


def pinned():
    records = {}
    for line in REVIEW.read_text(encoding="utf-8").splitlines():
        sha, name = line.split()
        if name in records:
            raise ValueError(f"duplicate entry: {name}")
        records[name] = sha
    return records


def validate_sources(inputs):
    records = pinned()
    expected = manifest(inputs)
    for name, sha in expected.items():
        if records.get(name) != sha:
            raise ValueError(f"watercolor source differs from review: {name}")
    artifacts = {f"{n}.{e}" for n in ABI for e in EXT.values()}
    if records.keys() != artifacts | expected.keys():
        raise ValueError("incomplete or unexpected watercolor review inventory")
    return records


def compile_stage(sdk, name, backend, work, report):
    lock = json.loads(LOCK.read_bytes())

    def tool(exe):
        return checked_tool(sdk / "Bin" / exe, lock["files"][exe])

    compiler = tool("dxc.exe")
    tool("dxcompiler.dll")
    profile = STAGES[name.split(".")[-1]]
    args = [compiler, *lock["dxc_arguments"], "-T", profile, f"{name}.hlsl"]
    if backend == "vulkan":
        args.extend(SPIRV)
    subprocess.run([*args, "-Fo", "module"], cwd=work, check=True)
    binary = work / "module"
    if backend == "vulkan":
        subprocess.run([tool("spirv-val.exe"), "--target-env", "vulkan1.3", binary], check=True)
        reflection = subprocess.check_output([tool("spirv-cross.exe"), binary, "--reflect"])
    else:
        reflection = subprocess.check_output([compiler, "-dumpbin", binary])
    if report:
        (report / f"{name}.{EXT[backend]}.txt").write_bytes(reflection)
    check_layout(name, backend, reflection.decode().replace("\r\n", "\n"))
    return binary


def check_layout(name, backend, text):
    expected = sorted(ABI[name])
    dither = name in DITHER
    name = DITHER.get(name, name)
    extended_paper = name == "contactPaper.frag"
    name = "paper.frag" if extended_paper else name
    name = {"inspect.frag": "detail.frag"}.get(name, name)
    name = {"near.vert": "cast.vert", "detail.frag": "batch.frag",
            "detailMirror.frag": "reflected.frag"}.get(name, name)
    batched = name in ("cast.vert", "batch.vert", "batch.frag", "reflected.frag")
    name = {"cast.vert": "shadow.vert", "batch.vert": "wash.vert",
            "batch.frag": "points.frag", "reflected.frag": "mirror.frag"}.get(name, name)
    push = 64 if name == "shadow.vert" else 128
    planar = name in ("mirror.frag", "water.frag")
    points = name == "points.frag" or planar or extended_paper
    sizes = {"cb0": 1024 if points else 256, "cb5": 1744, "cb7": push, "cb9": 12288}
    mesh = ("vec3", "vec3", "vec4", "vec2")
    brush = ("vec3", "vec3", "vec2", "vec2")
    if batched:
        brush += ("vec4",)
    if dither:
        brush += ("float",)
    inputs = {"shadow.vert": mesh[:1], "wash.vert": mesh, "wash.frag": brush, "points.frag": brush,
              "mirror.frag": brush, "water.frag": brush}.get(name, ())
    if name.endswith(".vert"):
        outputs = () if name == "shadow.vert" else brush
    else:
        outputs = ("vec4",) * (1 if name in ("finish.frag", "contact.frag", "paper.frag", "mirror.frag") else 2)
    if backend == "vulkan":
        report = json.loads(text)
        registers = []
        for key, prefix in [("ubos", "cb"), ("separate_images", "t"), ("separate_samplers", "s")]:
            for slot in report.get(key, []):
                if slot["set"] or "array" in slot:
                    raise ValueError(f"unexpected set or descriptor array in {name}")
                registers.append(prefix + str(slot["binding"]))
        for pc in report.get("push_constants", []):
            registers.append("cb7")
        for key, length in [("ubos", 256), ("push_constants", push)]:
            for block in report.get(key, []):
                members = report["types"][block["type"]]["members"]
                fields = [(e["type"], e["offset"]) for e in members]
                if key == "ubos" and block["binding"] == 9:
                    if (block.get("block_size") != sizes["cb9"] or fields != [("vec4", 0)]
                            or members[0].get("array") != [768] or members[0].get("array_stride") != 16):
                        raise ValueError(f"{name}: unexpected instance layout")
                    continue
                if key == "ubos" and block["binding"] == 5:
                    if (not planar or block.get("block_size") != sizes["cb5"]
                            or fields != [("vec4", i) for i in (0, 16, 32, 48, 64, 80, 208)]):
                        raise ValueError(f"{name}: unexpected plane layout")
                    for member, count in zip(members[5:], (8, 96), strict=True):
                        if (member.get("array") != [count] or member.get("array_stride") != 16
                                or member.get("array_size_is_literal") != [True]):
                            raise ValueError(f"{name}: unexpected plane array")
                    continue
                if key == "ubos" and points:
                    suffix = members[-1]
                    if (block.get("block_size") != sizes["cb0"]
                            or fields[-1] != ("vec4", length)
                            or suffix.get("array") != [48] or suffix.get("array_stride") != 16
                            or suffix.get("array_size_is_literal") != [True]):
                        raise ValueError(f"{name}: unexpected point light layout")
                    fields.pop()
                if fields != [("vec4", i) for i in range(0, length, 16)]:
                    raise ValueError(f"{name}: unexpected {key} layout")
        for key, interface in [("inputs", inputs), ("outputs", outputs)]:
            actual = sorted((e["location"], e["type"]) for e in report.get(key, []))
            if actual != list(enumerate(interface)):
                raise ValueError(f"{name}: unexpected {key}")
        if report.keys() - {"entryPoints", "types", "inputs", "outputs", "separate_images",
                            "separate_samplers", "ubos", "push_constants"}:
            raise ValueError(f"{name}: unexpected resource")
    else:
        rows = re.findall(r"^; \S+\s+(?:cbuffer|texture|sampler)\s+.*?\s+(\S+)\s+(\d+) *$", text, re.M)
        registers = [reg for reg, count in rows if count == "1"]
        if sorted(map(int, re.findall(r"Size:\s+(\d+)", text))) != sorted(
            sizes[r] for r in expected if r in sizes
        ):
            raise ValueError(f"{name}: unexpected constant sizes")
        if points and not re.search(r"float4 points\[48\];\s*; Offset:\s+256\b", text):
            raise ValueError(f"{name}: unexpected point light layout")
        if planar:
            for array, count, offset in (("waves", 8, 80), ("rings", 96, 208)):
                if not re.search(rf"float4 {array}\[{count}\];\s*; Offset:\s+{offset}\b", text):
                    raise ValueError(f"{name}: unexpected plane layout")
        head = text.split("; shader hash:", 1)[0]
        for section, interface in zip(head.split("; Output signature:"), (inputs, outputs), strict=True):
            slots = re.findall(r"^; (?:TEXCOORD|SV_Target)\s+(\d+)\s+([xyzw]+)\s+", section, re.M)
            if [(int(i), "float" if len(mask) == 1 else f"vec{len(mask)}") for i, mask in slots] != list(enumerate(interface)):
                raise ValueError(f"{name}: unexpected DXIL interface")
    if sorted(registers) != expected:
        raise ValueError(f"{name}: unexpected {backend} bindings: {registers}")


def browser_stage(sdk, name, work, output, review, bridge):
    # Never rewrite the Vulkan artifact. A WebGPU-only cook can start from
    # source and discard its private SPIR-V after validating both interfaces.
    artifact = name + ".spv"
    native = output / "vulkan" / artifact
    if not native.is_file() or digest(native.read_bytes()) != review[artifact]:
        native = compile_stage(sdk, name, "vulkan", work, None)
        if digest(native.read_bytes()) != review[artifact]:
            raise ValueError(f"unreviewed WGSL input: {artifact}")
    lock = json.loads(LOCK.read_bytes())
    validator = checked_tool(sdk / "Bin/spirv-val.exe", lock["files"]["spirv-val.exe"])
    result = work / (name + ".wgsl")
    bridge(native, result, work, validator)
    return result


def main(bridge):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backend", choices=(*EXT, "native", "all"), default="native")
    parser.add_argument("--output", type=Path, default=CRATE / "cooked")
    parser.add_argument("--sdk", type=Path, default=os.environ.get("VULKAN_SDK"))
    parser.add_argument("--with-output", action="store_true",
                        help="include the Lab's shared SDR encoders and WebGPU skinning kernel")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--candidate", type=Path, help="build all formats and reflection in a scratch directory")
    mode.add_argument("--verify", action="store_true", help="check reviewed files without the SDK")
    mode.add_argument("--sources-only", action="store_true", help="check source hashes without local assets")
    args = parser.parse_args()
    inputs = sources()
    if args.candidate:
        # Linked worktrees share the main checkout's issue directory.
        checkout = ROOT
        if (ROOT / ".git").is_file():
            common = subprocess.check_output(
                ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
                cwd=ROOT, text=True,
            )
            checkout = Path(common.strip()).parent
        if args.backend not in ("native", "all") or not args.candidate.resolve().is_relative_to(checkout / "task-runs"):
            parser.error("use --candidate task-runs/<issue>/... for all backends")
        args.backend = "all"
        review = manifest(inputs)
    else:
        review = validate_sources(inputs)
    if args.sources_only:
        print("watercolor shader sources verified")
        return
    if not args.sdk and not args.verify:
        parser.error("set VULKAN_SDK or pass --sdk")
    output = args.candidate or args.output
    backends = {"native": NATIVE, "all": tuple(EXT)}.get(args.backend, (args.backend,))
    for backend in backends:
        for name in ABI:
            artifact = f"{name}.{EXT[backend]}"
            dst = output / backend / artifact
            if not args.candidate and dst.is_file() and digest(dst.read_bytes()) == review[artifact]:
                continue
            if args.verify:
                raise ValueError(f"missing or unreviewed watercolor file: {dst}")
            dst.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=dst.parent) as temp:
                work = Path(temp)
                for path, data in inputs.items():
                    (work / path).write_bytes(data)
                if backend == "webgpu":
                    binary = browser_stage(args.sdk.resolve(), name, work, output, review, bridge)
                else:
                    binary = compile_stage(args.sdk.resolve(), name, backend, work, args.candidate)
                sha = digest(binary.read_bytes())
                if args.candidate:
                    review[artifact] = sha
                elif sha != review[artifact]:
                    raise ValueError(f"unreviewed compiler output: {artifact}")
                binary.replace(dst)
        if args.with_output:
            for module in (WEBGPU_LAB if backend == "webgpu" else SDR):
                if args.verify:
                    ext = EXT[backend]
                    expected = (browser_programs()[module] if backend == "webgpu"
                                else reviewed_programs()[1]["modules"][module][ext])
                    if digest((output / backend / f"{module}.{ext}").read_bytes()) != expected:
                        raise ValueError(f"unreviewed shared shader: {module}")
                else:
                    cook(module, backend, output, args.sdk, bridge)
        print(f"{backend}: {len(ABI)} watercolor stages checked")
    if args.candidate:
        (output / REVIEW.name).write_text(
            "".join(f"{sha}  {name}\n" for name, sha in sorted(review.items())),
            encoding="utf-8", newline="\n",
        )
