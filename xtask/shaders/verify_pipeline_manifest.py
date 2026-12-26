"""Verify source, embedded, and application-owned shader inventories without a compiler."""
import argparse
import hashlib
import json
from pathlib import Path

from build_material_programs import object_pairs
from sample_assets import FIXTURES, REFLECTION, REVIEWS, SAMPLES, owners_for

STANDARD = Path("crates/sashiko-renderer-pbr/shaders")
MATERIAL_TABLES = Path("../../sashiko-material/tables")
BAKE = Path("tools/crates/sashiko-lighting/shaders")
TOOLS = Path("xtask/shaders")
COOK = Path("tools/sashiko-asset-cook/shaders")


def load(path):
    return json.loads(path.read_bytes(), object_pairs_hook=object_pairs)


def check(path, expected):
    data = path.read_bytes()
    if path.suffix not in (".dxil", ".spv"):
        data = data.replace(b"\r\n", b"\n")
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"SHA-256 differs: {path}")


def inventory(folder, expected):
    actual = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
    if actual != expected:
        raise ValueError(f"{folder}: missing={sorted(expected - actual)}, unlisted={sorted(actual - expected)}")


def verify_standard(root, *, sources_only=False):
    tools = root / COOK
    shader_root = root / STANDARD
    catalog = load(tools / "standard-programs.json")
    reviewed = load(root / REVIEWS / "standard-reviewed.json")
    owners = owners_for(root)
    check(tools / "dxil-toolchain.json", reviewed["toolchain_sha256"])
    check(tools / "standard-programs.json", reviewed["programs_sha256"])
    sources = {r["source"] for r in catalog["modules"].values()}
    for group in catalog["groups"].values():
        sources.update(group["includes"])
    if sources != reviewed["sources"].keys():
        raise ValueError("standard source inventory differs")
    # The GLSL ray-query package is generated independently of standard HLSL/DXIL.
    ddgi = load(shader_root.parent / "src/shader_assets/ddgi-reviewed.json")
    inputs = reviewed["sources"] | reviewed["licenses"] | {"ddgi/" + name: digest for name, digest in ddgi.items()}
    tables = {name for name in sources if name.startswith(MATERIAL_TABLES.as_posix() + "/")}
    inventory(shader_root, set(inputs) - tables)
    inventory(shader_root / MATERIAL_TABLES, {Path(p).relative_to(MATERIAL_TABLES).as_posix() for p in tables})
    for name, digest in inputs.items():
        check(shader_root / name, digest)
    if catalog["modules"].keys() != reviewed["modules"].keys() or owners.keys() != catalog["modules"].keys():
        raise ValueError("standard module inventory differs")
    fixtures = root / FIXTURES / "reflection"
    for name, record in reviewed["modules"].items():
        directory = owners[name]
        if sources_only and directory in SAMPLES:
            continue
        for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12")):
            check(root / directory / backend / (name + "." + ext), record[ext])
        if name in REFLECTION:
            for suffix in ("spirv-reflection.json", "reflection.txt"):
                check(fixtures / (name + "." + suffix), record[suffix])


def verify_core(root):
    folder = root / TOOLS / "core"
    reviewed = load(folder / "reviewed.json")
    check(root / COOK / "dxil-toolchain.json", reviewed["toolchain_sha256"])
    check(root / "crates/sashiko-renderer-core/tests/fixtures/shaders/dxil-contracts.json", reviewed["contracts_sha256"])
    check(folder / "managed-abi.ps1", reviewed["managed_abi_verifier_utf8_lf_sha256"])
    programs = load(folder / "programs.json")
    if {p["source"] for p in programs} != reviewed["artifacts"].keys():
        raise ValueError("core module inventory differs")
    for program in programs:
        source = folder / program["source"]
        record = reviewed["artifacts"][program["source"]]
        check(source, record["source_utf8_lf"])
        check(folder / program["spirv"], record["spirv"])
        check(folder / program["destination"] / (source.name + ".dxil"), record["dxil"])
        for field, ext in (("hlsl", "hlsl"), ("reflection", "reflection.txt"),
                           ("spirv_reflection", "spirv-reflection.json")):
            if field in record:
                check(folder / program["reflection"] / (source.name + "." + ext), record[field])


def verify_bake(root, feature):
    folder = root / BAKE / feature
    manifest = load(folder / "manifest.json")
    check(root / COOK / "dxil-toolchain.json", manifest["toolchain_sha256"])
    files = dict(manifest["includes"])
    for name, record in manifest["artifacts"].items():
        source = record["source"]
        if files.setdefault(source, record["source_utf8_lf"]) != record["source_utf8_lf"]:
            raise ValueError(f"variants disagree on source hash: {source}")
        for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12"),
                             ("reflection.txt", "reflection"), ("spirv-reflection.json", "reflection")):
            files[f"generated/{backend}/{name}.{ext}"] = record[ext]
    inventory(folder, set(files) | {"manifest.json"})
    for name, digest in files.items():
        check(folder / name, digest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--sources-only", action="store_true",
                        help="verify sources and embedded shaders without locally cooked assets")
    args = parser.parse_args()
    verify_core(args.root)
    verify_standard(args.root, sources_only=args.sources_only)
    for feature in ("transport", "film"):
        verify_bake(args.root, feature)
    print("Verified sources and embedded shaders." if args.sources_only else
          "Verified sources, embedded shaders, cooked native shaders and ABI fixtures.")
