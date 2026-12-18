"""Checkout destinations shared by cooking, review updates and verification."""
import json
from pathlib import Path

from build_material_programs import object_pairs

RENDERER = Path("crates/sashiko-renderer")
REVIEWS = RENDERER / "src/shader_assets"
FIXTURES = RENDERER / "tests/fixtures"
OWNERS = Path("tools/sashiko-asset-cook/shaders/sample-layout.json")
SAMPLES = {RENDERER / directory for directory in
           ("standard-shaders", "quality-shaders", "canvas-shaders", "tests/fixtures/shaders")}
EMBEDDED = {Path("crates/sashiko-ui-renderer/shaders"), Path("crates/sashiko/tests/fixtures/shaders")}
# These tests inspect compiler metadata in addition to the reviewed binary.
REFLECTION = {
    "character.vert",
    "character_forward_plus.frag",
    "character_small.vert",
    "deferred_lighting.frag",
    "deferred_local_lights.frag",
    "depth_transformed.vert",
    "forward_plus.comp",
    "frustum_visibility.comp",
    "gbuffer.frag",
    "gbuffer.vert",
    "gbuffer_transformed_small.vert",
    "output/sdr.frag",
    "output/sdr_fxaa.frag",
    "output/sdr_fxaa_linear.frag",
    "output/sdr_linear.frag",
    "output/tone_neutral.frag",
    "pbr.frag",
    "pbr.vert",
    "pbr_all_lights.frag",
    "pbr_forward_plus.frag",
    "pbr_forward_plus_transformed.frag",
    "pbr_transformed.vert",
    "pbr_transformed_small.vert",
    "shadow.frag",
    "shadow.vert",
    "shadow_transformed.vert",
}


def owners_for(root):
    owners = {}
    for name, directory in json.loads((root / OWNERS).read_bytes(), object_pairs_hook=object_pairs).items():
        owner = Path(directory)
        path = Path(name)
        if (owner not in SAMPLES | EMBEDDED or path.as_posix() != name or path.anchor
                or ".." in path.parts or "\\" in name or path.suffix not in (".vert", ".frag", ".comp")):
            raise ValueError(f"invalid shader destination: {directory}/{name}")
        owners[name] = owner
    return owners


def browser_owner(owner):
    # Only native shaders are embedded by UI and the skin comparison tests.
    return FIXTURES / "shaders" if owner in EMBEDDED else owner
