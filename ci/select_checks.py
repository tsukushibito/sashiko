"""Select existing CI configurations from both sides of a Git change."""

import argparse
import json
import os
import re
import subprocess
from pathlib import Path, PurePosixPath


LINUX = "ubuntu-24.04"
WINDOWS = "windows-2022"
CONFIGS = {
    LINUX: ["cpu", "vulkan"],
    WINDOWS: ["cpu", "vulkan", "presentation", "vulkan,presentation",
              "d3d12,presentation", "vulkan,d3d12,presentation", "d3d12", "vulkan,d3d12"],
}
DUAL = "vulkan,d3d12"
DIAGNOSTICS = "development-validation,graph-diagnostics"
SUITES = [
    (DUAL + ",presentation", "diagnostics", ""),
    ("vulkan", "tracy", f"vulkan,tracy vulkan,tracy,{DIAGNOSTICS}"),
    (DUAL, "tracy-shipping", DUAL + ",tracy"),
    (DUAL, "tracy-development", f"{DUAL},tracy,{DIAGNOSTICS}"),
]
ALL = {"docs", "rust", "asset", "webgpu", "workers", "dependencies",
       "cpu", "vulkan", "d3d12", "presentation", "full"}
# A portable source file can acquire a platform-specific branch in the same
# change. Check both blobs; deleted code matters as much as newly added code.
CONDITIONAL = re.compile(rb"\b(?:target_\w+|unix|windows|wasm32)\b|"
                         rb"\bfeature\s*=|#\s*\[\s*path\b|\binclude(?:_str|_bytes)?!")


def is_prose(p):
    """These paths are documentation only, never Cargo inputs or fixtures."""
    return (p.as_posix() in {"AGENTS.md", "README.md", "docs/README.md",
                             ".beads/README.md", ".beads/PRIME.md", "verification/README.md",
                             "verification/scenes/physics/README.md", "verification/scenes/animation/README.md"}
            or (p.suffix == ".md" and p.parts[:-1] in {
                ("examples", "echoes-of-the-valley", "docs"),
                ("verification", "scenes", "renderer", "docs"),
            })
            or (p.suffix == ".md" and p.parts[:-1] == ("docs", "verification"))
            or (len(p.parts) == 4 and p.parts[:2] == (".agents", "skills") and p.name == "SKILL.md")
            or (p.suffix == ".md" and p.parts[:2] in {
                ("docs", "design"), ("docs", "guides"), ("docs", "development"),
            }))


def impact(path):
    p = PurePosixPath(path)
    if is_prose(p) or (p.suffix == ".pdf" and p.parts[:2] == ("docs", "design")):
        return {"docs"}
    if path.startswith(("xtask/docs/", "docs/theme/")) or path in {"docs/book.toml", "docs/SUMMARY.md"}:
        return {"docs"}
    if p.name in {"Cargo.toml", "Cargo.lock", "build.rs"}:
        return ALL
    core = "crates/sashiko-renderer-core/src/"
    for api in ("vulkan", "d3d12", "presentation", "webgpu"):
        for root in (core + api, core + "backends/" + api):
            if path == root + ".rs" or path.startswith(root + "/"):
                return {"rust", api}
    if path.startswith(("verification/scenes/renderer/pipeline/bistro/", "verification/scenes/renderer/pipeline/bistro-validator/")):
        return {"asset"}
    if path.startswith("verification/scenes/renderer/"):
        return {"rust", "asset", "vulkan", "d3d12", "presentation"}
    if path.startswith("verification/scenes/effects/src/"):
        return {"rust", "effects"}
    if path.startswith("verification/scenes/frame/"):
        # CPU recipe tests. Native host lint embeds shaders in the manual job.
        return {"rust", "cpu", "asset"}
    if path.startswith(("xtask/shaders/", "crates/sashiko-renderer-pbr/shaders/",
                        "tools/crates/sashiko-lighting/shaders/")):
        return {"rust", "asset", "vulkan", "d3d12", "presentation", "webgpu"}
    if path.startswith(("crates/sashiko-asset/", "crates/sashiko-asset-renderer/",
                        "tools/sashiko-asset-cook/", "tools/crates/sashiko-wgsl/",
                        "tools/crates/sashiko-lighting/")):
        return {"rust", "asset", "cpu", "vulkan", "d3d12", "presentation", "workers", "webgpu"}
    if path.startswith("tools/sashiko-profile/cpu_profile/"):
        # Frame capture and Tracy also share CPU identity and process policy.
        return {"rust", "cpu", "asset"}
    if path.startswith("tools/sashiko-profile/") or (
            path.startswith("tools/sashiko-qa/") and p.suffix == ".py"):
        return {"asset"}
    if path == "crates/sashiko-physics/src/batch/gpu.rs" or path.startswith((
        "crates/sashiko-physics/shaders/",
        "crates/sashiko-physics/src/batch/gpu/",
    )):
        return {"rust", "vulkan", "d3d12"}
    if path.startswith(("crates/sashiko-physics/examples/", "crates/sashiko-physics/fixtures/")):
        return {"rust", "webgpu", "workers"}
    if path.startswith(("verification/hosts/jobs-web/", "crates/sashiko-animation/")):
        return {"rust", "workers", "cpu"}
    if path.startswith(("examples/echoes-of-the-valley/inspect/", "tools/sashiko-editor/", "verification/hosts/",
                        "crates/sashiko-inspect/")):
        return {"rust", "cpu"}
    if path == "xtask/verify/webgpu.py":
        return {"webgpu"}
    if path.startswith(("crates/sashiko-math/", "crates/sashiko-physics/",
                        "crates/sashiko-animation-character/")):
        return {"rust"}
    # Includes workspace patches under compat/, shared renderer/Graph, heap/jobs,
    # CI selectors, toolchains and fixtures consumed by executable checks.
    return ALL


def select(areas):
    # Both effects binaries require Vulkan; D3D12 is an additional Windows option.
    effects = {(LINUX, "vulkan"), (WINDOWS, DUAL)} if "effects" in areas else set()
    configs = [{"os": os_name, "backend": backend}
               for os_name, backends in CONFIGS.items() for backend in backends
               if (os_name, backend) in effects or areas.intersection(backend.split(","))
               or (os_name == LINUX and backend == "vulkan" and "presentation" in areas)]
    # Share the checkout, compiler and release dependencies between modes.
    # Dual presentation already runs both in windows-workspace-tests.
    for lane in configs:
        if lane["os"] == WINDOWS and lane["backend"] not in {"cpu", "presentation", DUAL + ",presentation"}:
            lane["native_modes"] = "shipping development"
            # Read the existing dual-API or windowed dependency cache. A
            # partial run without its producer can build missing crates locally.
            if lane["backend"] in {"vulkan", "d3d12"}:
                lane["cache_backend"] = DUAL
            elif lane["backend"] == "d3d12,presentation":
                lane["cache_backend"] = "vulkan,presentation"
    suites = [{"backend": backend, "suite": suite, "configs": tracy}
              for backend, suite, tracy in SUITES if areas.intersection(backend.split(","))]
    for lane in suites:
        if lane["suite"] in {"tracy", "tracy-shipping"}:
            lane.update(cache_backend=DUAL, cache_suite="tracy-development")
        if lane["suite"] == "tracy-shipping":
            lane["diagnostics"] = "vulkan-diagnostics d3d12-diagnostics"
        elif lane["suite"] == "tracy-development":
            lane["diagnostics"] = "graph-diagnostics development-validation"
    return {
        "docs": "docs" in areas, "asset": "asset" in areas, "workers": "workers" in areas,
        "webgpu": "webgpu" in areas, "dependencies": "dependencies" in areas,
        "rust": "rust" in areas, "lint": "rust" in areas and not configs,
        "cpu_release": "cpu" in areas, "linux_release": "vulkan" in areas,
        "check": bool(configs), "backend": bool(suites),
        "check_matrix": {"include": configs}, "backend_matrix": {"include": suites},
    }


def git(*args):
    return subprocess.check_output(["git", *args])


def changed(base):
    if not base or not base.strip("0"):
        return ALL, ["Comparison base unavailable"]
    try:
        if subprocess.run(["git", "cat-file", "-e", f"{base}^{{commit}}"]).returncode:
            git("fetch", "--no-tags", "--depth=1", "origin", base)
        # Deletions and additions both count, including cross-domain renames.
        names = git("diff", "--no-renames", "--name-only", "-z", base, "HEAD").split(b"\0")
        paths = [os.fsdecode(name) for name in names if name]
        areas = set()
        reasons = []
        for path in paths:
            group = impact(path)
            if group == {"rust"} and path.endswith(".rs"):
                # Detect existing as well as removed platform/feature-specific
                # code even when the edit is outside the cfg attribute itself.
                versions = ("HEAD", base)
                for rev in versions:
                    blob = subprocess.run(["git", "show", f"{rev}:{path}"],
                                          capture_output=True, check=False)
                    if blob.returncode == 0 and CONDITIONAL.search(blob.stdout):
                        group = ALL
                        break
            areas.update(group)
            reasons.append(f"{path!r} -> {', '.join(sorted(group))}")
        return (areas or ALL), reasons
    except (OSError, subprocess.CalledProcessError) as exc:
        return ALL, [f"Cannot inspect diff: {exc}"]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="")
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    areas, reasons = (ALL, ["Manual full verification"]) if args.full else changed(args.base)
    result = select(areas)
    print("\n".join(reasons))
    if "GITHUB_OUTPUT" in os.environ:
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as out:
            for key, value in result.items():
                print(f"{key}={json.dumps(value, separators=(',', ':'))}", file=out)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as out:
            print("Selected areas: " + ", ".join(sorted(areas)), file=out)


if __name__ == "__main__":
    main()
