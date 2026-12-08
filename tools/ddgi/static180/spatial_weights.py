"""Build the same private spatial weighting law into the receiver and probe feedback."""

import json

from build import replace
from flicker_receiver import compile_forward


def configure_weights(out, renderer, screen, feedback):
    # Keep the cell boundary, midpoint, symmetry and the existing per-axis floor.
    def flatten(axis, strength):
        return f"{axis} + {strength} * {axis} * (1.0 - {axis}) * (1.0 - 2.0 * {axis})"

    if feedback:
        replace(renderer / "shaders/ddgi/gather.glsl",
                "vec3 trilinear = max(vec3(0.001), mix(1. - f, f, vec3(offset)));",
                f"vec3 axis = mix(1. - f, f, vec3(offset));\n"
                f"        vec3 trilinear = max(vec3(0.001), {flatten('axis', feedback)});")
    if not screen:
        return

    def patch(stage):
        replace(stage / "probe_volume.hlsli",
                "float3 trilinear=max(0.001,lerp(1-f,f,float3(offset)));",
                f"float3 axis=lerp(1-f,f,float3(offset));\n"
                f"        float3 trilinear=max(0.001, {flatten('axis', screen)});")

    registry = renderer / "src/shader_assets/digests.json"
    updated = compile_forward(out, registry, patch)
    if updated == json.loads(registry.read_bytes()):
        raise ValueError("no Forward shader changed")
    registry.write_text(json.dumps(updated), encoding="ascii")
