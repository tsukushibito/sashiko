"""Compile a private Forward receiver which exposes its eight actual gather taps."""

import json
import hashlib
from pathlib import Path
import shutil
import subprocess

from build import replace
from flicker_study import BASE, ROOT

RECEIVER = BASE / "receiver"


def compile_forward(receiver, registry, patch):
    renderer = ROOT / "crates/sashiko-renderer"
    dest = receiver / "crates/sashiko-renderer/standard-shaders/vulkan"
    shutil.copytree(renderer / "standard-shaders/vulkan", dest, dirs_exist_ok=True)
    tools = ROOT / "tools/shaders"
    catalog = json.loads((tools / "standard-programs.json").read_bytes())
    flags = json.loads((tools / "dxil-toolchain.json").read_bytes())["dxc_arguments"]
    stage = receiver / "hlsl"
    stage.mkdir(exist_ok=True)
    digests = json.loads(registry.read_bytes())
    for name, item in catalog["modules"].items():
        if (
            item["source"] != "forward/pbr.frag.hlsl"
            or not (dest / (name + ".spv")).exists()
        ):
            continue
        group = catalog["groups"][item["group"]]
        for source in [*group["includes"], item["source"]]:
            shutil.copyfile(renderer / "shaders" / source, stage / Path(source).name)
        patch(stage)
        frag = stage / "pbr.frag.hlsl"
        defines = [a for define in item["defines"] for a in ("-D", define)]
        output = dest / (name + ".spv")
        subprocess.run(
            [
                "dxc",
                *flags,
                "-T",
                "ps_6_0",
                *defines,
                str(frag),
                *group["spirv_arguments"],
                "-Fo",
                str(output),
            ],
            check=True,
        )
        subprocess.run(["spirv-val", "--target-env", "vulkan1.3", output], check=True)
        digests[name][0] = hashlib.sha256(output.read_bytes()).hexdigest()
    return digests


def build(base=BASE, *, geometry=False):
    receiver = base / ("receiver-geometry" if geometry else "receiver")
    registry = base / "src/crates/sashiko-renderer/src/shader_assets/digests.json"
    original = registry.read_bytes()

    def patch(stage):
        shader = stage / "probe_volume.hlsli"
        replace(
            shader,
            "    float norm = 0;",
            """    float norm = 0;
    uint code = 0u;
    float4 selected = 0;""",
        )
        replace(
            shader,
            "        norm+=w;",
            """        // Inactive tiles are empty. Read the private channel from
        // the first contributing irradiance tile of this receiver.
        if (norm == 0.) code = (uint)irradiance_image.Load(int3(lightTile,0)).w;
        norm+=w;
        if (i == (code % 8u)) {
            if(code / 8u == 0u) selected=float4(id % 256u, id / 256u, w, visibility);
            else if(code / 8u == 1u) selected=float4(m,dist,1);
            else if(code / 8u == 2u) selected=float4(pow(max(light,0),2.5),1);
            else selected=float4(n,1);
        }""",
        )
        replace(
            shader,
            "    return norm>0 ? float4(2*mean*mean,1) : 0;",
            "    if(code/8u==0u) selected.z/=max(norm,1e-20);\n    return selected;",
        )
        if geometry:
            replace(shader, "        norm+=w;", """        if(code>=32u && code<=35u) {
            float3 endpoint=(code%2u==0u)?p:(biased+origin);
            float3 cell32=floor(endpoint*32.);
            return float4(code<34u ? cell32/32. : (endpoint*32.-cell32)/32.,1);
        }
        norm+=w;""")
            replace(shader, "else selected=float4(n,1);",
                    "else if(code/8u==5u) selected=float4(probeLocal+origin,1); else selected=float4(n,1);")
        frag = stage / "pbr.frag.hlsl"
        replace(
            frag,
            "    BrdfInputs brdf = make_brdf_inputs(input.world_position, surface);",
            """    uint2 dims; irradiance_image.GetDimensions(dims.x,dims.y);
    uint3 grid=(uint3)clamp(probe_load(0u,dims).xyz,2,256);
    if (camera.shadow_bias.w == 16.0) {
        // This experiment publishes a single, fixed level, without radiance.
        uint3 rows = ddgi_rows(grid.x * grid.y * grid.z, 16u);
        rows.z = 0u;
        float edge;
        float4 radiance;
        float4 tap = ddgi_level(input.world_position,surface.normal,surface.geometric_normal,
            dims,0u,grid,environment_sampler,float2(0,0),rows,16u,0u,edge,radiance);
#ifdef POST_SURFACE
        return shaded_pixel(tap, surface);
#else
        return tap;
#endif
    }
    BrdfInputs brdf = make_brdf_inputs(input.world_position, surface);""",
        )

    digests = compile_forward(receiver, registry, patch)
    # Import only these exact compiled modules in the private receiver executable.
    try:
        registry.write_text(json.dumps(digests), encoding="ascii")
        subprocess.run(
            [
                "cargo",
                "build",
                "--offline",
                "--release",
                "--features",
                "counters",
                "--manifest-path",
                base / "src/capture/Cargo.toml",
                "--target-dir",
                ROOT / "target",
            ],
            check=True,
        )
        shutil.copyfile(
            ROOT / "target/release/ddgi-capture.exe", receiver / "capture.exe"
        )
    finally:
        registry.write_bytes(original)


if __name__ == "__main__":
    import argparse
    from sun_hybrid_gpu import BASE as HYBRID
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sun-geometry", action="store_true", help="build gallery world-position taps")
    if parser.parse_args().sun_geometry:
        build(HYBRID, geometry=True)
    else:
        build()
