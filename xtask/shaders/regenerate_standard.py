"""Rebuild the renderer's reviewed native shaders and retained ABI test inputs."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from sample_assets import FIXTURES, REFLECTION, REVIEWS, SAMPLES, owners_for

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parents[1]
COOK = ROOT / "tools/sashiko-asset-cook/shaders"
SHADERS = ROOT / "crates/sashiko-renderer-pbr/shaders"


def text_hash(path):
    return hashlib.sha256(path.read_text(encoding="utf-8").encode()).hexdigest()


def compile_batch(stage, group, modules, sdk):
    subprocess.run(["pwsh", "-NoProfile", "-File", str(TOOLS / "compile_hlsl.ps1"),
                    "-ShaderRoot", str(stage), "-StandardGroup", group,
                    "-StandardModules", ",".join(modules), "-SdkRoot", sdk], check=True)
    return json.loads((stage / "manifest.json").read_bytes())["artifacts"]


def regenerate(sdk, verify, jobs):
    catalog_path = COOK / "standard-programs.json"
    catalog = json.loads(catalog_path.read_bytes())
    owners = owners_for(ROOT)
    reviewed_path = ROOT / REVIEWS / "standard-reviewed.json"
    inputs, records, publish = {}, {}, {}
    with TemporaryDirectory() as temp, ThreadPoolExecutor(max_workers=jobs) as pool:
        batches = []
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
            # Distribute related variants across processes. Each compiler runs
            # in its own directory with the same flattened source filenames.
            names = list(variants)
            count = min(jobs, (len(names) + 23) // 24)
            for index in range(count):
                modules = names[index::count]
                folder = stage.with_name(f"{group}-{index}")
                shutil.copytree(stage, folder)
                batches.append((folder, modules, pool.submit(compile_batch, folder, group, modules, sdk)))
        for stage, modules, batch in batches:
            artifacts = batch.result()
            for name in modules:
                basename = Path(name).name
                record = artifacts[basename]
                records[name] = {key: record[key] for key in ("spv", "dxil", "reflection.txt", "spirv-reflection.json")}
                for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12")):
                    source = stage if ext == "spv" else stage / "dxil"
                    if verify and owners[name] in SAMPLES:
                        continue
                    publish[ROOT / owners[name] / backend / (name + "." + ext)] = source / (basename + "." + ext)
                for suffix in ("reflection.txt", "spirv-reflection.json"):
                    if not verify and name in REFLECTION:
                        fixture = ROOT / FIXTURES / "reflection" / (name + "." + suffix)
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
    parser.add_argument("--jobs", type=int, default=min(6, os.cpu_count() or 1))
    args = parser.parse_args()
    if not args.sdk:
        parser.error("select the pinned Vulkan SDK with --sdk or VULKAN_SDK")
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    regenerate(args.sdk, args.verify, args.jobs)
