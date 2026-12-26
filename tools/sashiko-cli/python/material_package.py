"""Stage only material modules authorized by a separate, reviewed profile pin."""
import hashlib
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
RENDERER = ROOT / "crates/sashiko-renderer-pbr"
VALLEY = ROOT / "examples/echoes-of-the-valley"
STUDIO = ROOT / "tools/sashiko-vegetation-studio"
FRAME = ROOT / "verification/scenes/frame"
TERRAIN = ROOT / "verification/scenes/terrain"
PROJECTS = {
    "frame": (FRAME / "materials.json", FRAME / "material-shaders"),
    "terrain": (TERRAIN / "materials.json", TERRAIN / "material-shaders"),
    "renderer": (RENDERER / "tests/material_graph/procedural.json", RENDERER / "standard-shaders"),
    "valley": (VALLEY / "pipeline/materials.json", VALLEY / "material-shaders"),
    "vegetation": (STUDIO / "materials.json", STUDIO / "material-shaders"),
}
NATIVE = ("vulkan", "d3d12")
SUFFIX = {"vulkan": "spv", "d3d12": "dxil", "webgpu": "wgsl"}


def inventory(root, backend, expected):
    path = root / f"materials-{backend}.review"
    data = path.read_bytes()
    actual = hashlib.sha256(data).hexdigest()
    if expected != actual:
        raise ValueError(f"Unapproved inventory {path}, SHA-256 {actual}, expected {expected}")
    header, *entries = data.decode("ascii").splitlines()
    if header != "SASHIKO_MATERIAL_SHADERS_1" or not entries:
        raise ValueError(f"Invalid material inventory {path}")
    modules = {}
    for entry in entries:
        api, name, digest = entry.split()
        if (api != backend or name in modules or not re.fullmatch(r"[0-9a-f]{64}", digest)
                or not re.fullmatch(r"materials/(?:[a-z0-9_-]+/)+[a-z0-9_]+[.](vert|frag|comp)", name)):
            raise ValueError(f"Invalid material stage in {path}: {entry}")
        modules[name] = digest
    return path.name, data, modules


def verify(root, backend, expected, destination=None):
    """Verify before copying each file. Publish the inventory last."""
    review, data, modules = inventory(root, backend, expected)
    for module, digest in modules.items():
        relative = Path(backend) / f"{module}.{SUFFIX[backend]}"
        content = (root / relative).read_bytes()
        if hashlib.sha256(content).hexdigest() != digest:
            raise ValueError(f"Material stage digest mismatch: {root / relative}")
        if destination is not None:
            dest = destination / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(content)
    if destination is not None:
        (destination / review).write_bytes(data)
    return modules.keys()


def pin(project, backend):
    path = PROJECTS[project][0].with_suffix(".sha256")
    pins = dict(line.split() for line in path.read_text(encoding="ascii").splitlines())
    return pins[backend]
