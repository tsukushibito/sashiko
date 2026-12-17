"""Rebuild the renderer's reviewed native shaders and retained ABI test inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parents[1]
COOK = ROOT / "tools/sashiko-asset-cook/shaders"
SHADERS = ROOT / "crates/sashiko-renderer/shaders"
FIXTURES = SHADERS.parent / "tests/fixtures/reflection"


def text_hash(path):
    return hashlib.sha256(path.read_text(encoding="utf-8").encode()).hexdigest()


def regenerate(sdk, verify):
    catalog_path = COOK / "standard-programs.json"
    catalog = json.loads(catalog_path.read_bytes())
    owners = json.loads((TOOLS / "verification-assets.json").read_bytes())
    reviewed_path = COOK / "standard-reviewed.json"
    inputs, records, publish = {}, {}, {}
    with TemporaryDirectory() as temp:
        for group, settings in catalog["groups"].items():
            stage = Path(temp) / group
            stage.mkdir()
            variants = {name: item for name, item in catalog["modules"].items() if item["group"] == group}
            sources = set(settings["includes"]) | {item["source"] for item in variants.values()}
            for source in sorted(sources):
                path = SHADERS / source
                target = stage / path.name
                if target.exists():
                    raise ValueError(f"duplicate source basename: {source}")
                shutil.copyfile(path, target)
                inputs[source] = text_hash(path)
            subprocess.run(["pwsh", "-NoProfile", "-File", str(TOOLS / "compile_hlsl.ps1"),
                            "-ShaderRoot", str(stage), "-StandardGroup", group, "-SdkRoot", sdk], check=True)
            result = json.loads((stage / "manifest.json").read_bytes())
            for name in variants:
                basename = Path(name).name
                record = result["artifacts"][basename]
                records[name] = {key: record[key] for key in ("spv", "dxil", "reflection.txt", "spirv-reflection.json")}
                for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12")):
                    source = stage if ext == "spv" else stage / "dxil"
                    publish[ROOT / owners[name] / backend / (name + "." + ext)] = source / (basename + "." + ext)
                for suffix in ("reflection.txt", "spirv-reflection.json"):
                    fixture = FIXTURES / (name + "." + suffix)
                    if fixture.is_file():
                        publish[fixture] = stage / "dxil" / (basename + "." + suffix)
        reviewed = {"toolchain_sha256": text_hash(COOK / "dxil-toolchain.json"),
                    "sources": dict(sorted(inputs.items())),
                    "modules": {name: records[name] for name in catalog["modules"]},
                    "licenses": {p.relative_to(SHADERS).as_posix(): text_hash(p)
                                 for p in sorted(SHADERS.rglob("licenses/*.txt"))},
                    "programs_sha256": text_hash(catalog_path)}
        result = Path(temp) / "reviewed.json"
        result.write_text(json.dumps(reviewed, indent=2) + "\n", encoding="utf-8", newline="\n")
        publish[reviewed_path] = result
        for dest, source in publish.items():
            if verify:
                if dest.read_bytes() != source.read_bytes():
                    raise ValueError(f"regenerated shader differs: {dest}")
            else:
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", default=os.environ.get("VULKAN_SDK"))
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    if not args.sdk:
        parser.error("select the pinned Vulkan SDK with --sdk or VULKAN_SDK")
    regenerate(args.sdk, args.verify)
