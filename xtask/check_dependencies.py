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
            # A literal can sit on its own line in include_*!, #[path] or
            # concat!(env!("CARGO_MANIFEST_DIR"), ...). Check both Rust's
            # source-relative and Cargo's package-relative origins.
            for literal in PATH.findall(re.sub(r"\\+", "/", line)):
                candidates = {(base / literal.lstrip("/")).resolve()
                              for base in (package, source.parent)}
                if any(path.is_relative_to(root / folder)
                       for path in candidates for folder in EXTERNAL):
                    yield f"{source}:{number}: external engine input {literal}"


def production_features(package):
    """Follow local Cargo feature aliases, including strong dependency forwarding."""
    features = package.get("features", {})
    settings = (package.get("metadata") or {}).get("sashiko", {})
    development = set(settings.get("development-features", ()))
    pending = list((features.keys() - development) | {"default"})
    seen = set()
    while pending:
        feature = pending.pop()
        if feature in seen:
            continue
        seen.add(feature)
        for entry in features.get(feature, []):
            if entry.startswith("dep:"):
                yield entry[4:]
            elif "/" in entry:
                dependency, _, _ = entry.partition("/")
                if not dependency.endswith("?"):
                    yield dependency
            else:
                pending.append(entry)


def local_dependencies(root, package, manifest):
    engine = manifest.is_relative_to(root / "crates")
    tool = manifest.is_relative_to(root / "tools")
    game = manifest.is_relative_to(root / "examples")
    if not (engine or tool or game):
        return
    enabled = set(production_features(package)) if game else set()
    for dep in package["dependencies"]:
        if not dep.get("path") or dep["kind"] == "dev":
            continue
        path = Path(dep["path"])
        if any(path.is_relative_to(root / folder) for folder in ("crates", "compat")):
            continue
        if tool and path.is_relative_to(root / "tools/crates"):
            continue
        if game and path.is_relative_to(root / "tools"):
            name = dep.get("rename") or dep["name"]
            if dep["kind"] is None and dep.get("optional") and name not in enabled:
                continue
        yield f"{manifest}: forbidden {dep['kind'] or 'normal'} dependency on {dep['name']} at {path}"


def rendering_dependencies(root, packages):
    """The render adapters must stay outside the portable data and query crates."""
    edges = {
        Path(pkg["manifest_path"]).parent: [
            Path(dep["path"]) for dep in pkg["dependencies"]
            if dep.get("path") and dep["kind"] != "dev"
        ] for pkg in packages
    }
    crates = root / "crates"
    core = crates / "sashiko-renderer-core"
    shared = crates / "sashiko-renderer"
    pbr = crates / "sashiko-renderer-pbr"
    watercolor = crates / "sashiko-renderer-watercolor"
    renderers = {core, shared, pbr, watercolor}
    if core in edges.get(watercolor, ()):
        yield "Watercolor must use the shared renderer's core API"
    if core in edges.get(pbr, ()):
        yield "Standard renderer must use the shared renderer's core API"
    rules = [
        (crates / f"sashiko-{name}", renderers, "CPU library depends on rendering")
        for name in ("asset", "material", "terrain", "streaming", "environment", "ui")
    ]
    rules.extend([
        (core, {shared, pbr, watercolor}, "Renderer core depends on a higher layer"),
        (shared, {pbr, watercolor, crates / "sashiko-material"}, "Shared renderer depends on a material model"),
        (watercolor, {pbr, crates / "sashiko-material"}, "Watercolor depends on standard materials"),
        (pbr, {watercolor}, "Standard renderer depends on watercolor"),
        (crates / "sashiko-ui-renderer", {pbr, watercolor}, "UI depends on standard scene rendering"),
    ])
    # Cargo builds the root's dev-dependencies when running independent_toon,
    # but not those of transitive dependencies (core has shared test fixtures).
    example_helpers = {
        Path(pkg["manifest_path"]).parent: [
            Path(dep["path"]) for dep in pkg["dependencies"]
            if dep.get("kind") == "dev" and dep.get("path")
        ] for pkg in packages if Path(pkg["manifest_path"]).parent in {shared, watercolor}
    }
    for start, forbidden, reason in rules:
        pending = [(start,)]
        if start in {shared, watercolor}:
            pending.extend((start, helper) for helper in example_helpers.get(start, ()))
        seen = set()
        while pending:
            route = pending.pop()
            last = route[-1]
            if last in seen:
                continue
            seen.add(last)
            if last in forbidden:
                yield reason + ": " + " -> ".join(p.name for p in route)
                continue
            pending.extend((*route, dep) for dep in edges.get(last, ()))


def violations(metadata):
    root = Path(metadata["workspace_root"])
    yield from rendering_dependencies(root, metadata["packages"])
    for package in metadata["packages"]:
        manifest = Path(package["manifest_path"])
        dependencies = {dep["name"] for dep in package["dependencies"]}
        if manifest.is_relative_to(root / "crates"):
            yield from engine_sources(root, manifest)
        yield from local_dependencies(root, package, manifest)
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
