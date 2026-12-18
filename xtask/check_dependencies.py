"""Check the engine source boundary and game access to implementation backends."""

import json
from pathlib import Path
import re
import subprocess


BACKENDS = {
    "glam", "nalgebra",
    "rapier2d", "rapier2d-f64", "rapier3d", "rapier3d-f64",
    "parry2d", "parry2d-f64", "parry3d", "parry3d-f64",
}


# Build scripts and embedded inputs can bypass Cargo's dependency graph.
EXTERNAL = {"tools", "xtask", "examples", "verification", "ci", "hosts"}
PATH = re.compile(r'"(/?(?:\.\./)+(?:' + "|".join(sorted(EXTERNAL)) + r')/[^"]*)"')


def engine_sources(root, manifest):
    package = manifest.parent
    for source in [package / "build.rs", *(package / "src").rglob("*.rs")]:
        if not source.is_file():
            continue
        for number, line in enumerate(source.read_text(encoding="utf-8").splitlines(), 1):
            if line.lstrip().startswith("//"):
                continue
            # Cargo evaluates build scripts relative to the package. Embedded
            # paths are source-relative unless joined to CARGO_MANIFEST_DIR.
            literals = PATH.findall(re.sub(r"\\+", "/", line))
            for literal in literals:
                embedded = "#[path" in line or "include" in line
                base = source.parent if embedded and "CARGO_MANIFEST_DIR" not in line else package
                path = (base / literal.lstrip("/")).resolve()
                if any(path.is_relative_to(root / folder) for folder in EXTERNAL):
                    yield f"{source}:{number}: external engine input {literal}"


def violations(metadata):
    root = Path(metadata["workspace_root"])
    for package in metadata["packages"]:
        manifest = Path(package["manifest_path"])
        dependencies = {dep["name"] for dep in package["dependencies"]}
        if manifest.is_relative_to(root / "crates"):
            yield from engine_sources(root, manifest)
            for dep in package["dependencies"]:
                if dep["kind"] == "dev" or not dep.get("path"):
                    continue
                path = Path(dep["path"])
                if not any(path.is_relative_to(root / folder) for folder in ("crates", "compat")):
                    yield f"{manifest}: engine depends on {dep['name']} at {path}"
        if manifest.is_relative_to(root / "examples") or "sashiko" in dependencies:
            # Cargo reports the original name even for renamed dependencies.
            for backend in sorted(dependencies & BACKENDS):
                yield f"{manifest}: use sashiko::math or sashiko::physics instead of {backend}"


def main():
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1", "--offline",
    ]))
    problems = list(violations(metadata))
    if problems:
        raise SystemExit("\n".join(problems))


if __name__ == "__main__":
    main()
