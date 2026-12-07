"""Build the paper ADGI Sponza experiment against the archived fixed comparison fixture."""

import argparse
import io
import os
from pathlib import Path
import subprocess
import zipfile

import numpy as np

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ARCHIVE = ROOT / "docs/verification/lighting/ddgi/sponza-probe-scheduling-evidence.zip"
DEFAULT = ROOT / "build/tasks/sashiko-gm2f"
N = 11968
# std430 arrays in state.glsl, including alignment before the vec4 caches.
STATE_BYTES = (
    (N * (16 + 8 * (16 + 16 + 8 + 4 + 4) + 64 * 4) + 576 * (8 * 4 + 4) + 5120 * 4 + 15)
    // 16
) * 16 + 2 * N * 64 * 16
PASSES = [
    ("pilot", 1496, "trace"),
    ("smooth-x", 1496, "simple"),
    ("smooth-y", 1496, "simple"),
    ("guide", 1496, "simple"),
    ("proxy", 72, "simple"),
    ("walk", 80, "simple"),
    ("cache", N, "trace"),
    ("resolve", N, "project"),
]


def replace(s, old, new):
    if s.count(old) != 1:
        raise ValueError(f"Archived fixture changed at {old!r}")
    return s.replace(old, new)


def build(out, deps):
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(ARCHIVE) as z:
        for name in z.namelist():
            if name.startswith(("source/", "raw-shaders/")):
                z.extract(name, out)
        with np.load(io.BytesIO(z.read("images.npz"))) as images:
            for view in ("gallery", "renderer"):
                images[view + "-mask"].astype("u1").tofile(out / (view + ".mask"))
    src = out / "source"
    shaders = src / "shaders/ddgi"
    pre = "#version 460\n#extension GL_GOOGLE_include_directive : require\n"
    frame = '#define TRACKED\n#include "grid.glsl"\n#include "frame.glsl"\n'
    state = '#include "state.glsl"\n'
    trace = (shaders / "trial-trace.comp").read_text()
    blend = (shaders / "trial-blend.comp").read_text()
    helpers = trace[trace.index("int intersect(") : trace.index("void main()")]
    # Identical material/visibility/receiver functions for both arms.
    (shaders / "state.glsl").write_bytes((HERE / "state.glsl").read_bytes())
    (shaders / "ray.glsl").write_bytes((HERE / "ray.glsl").read_bytes())
    (shaders / "trace-header.glsl").write_text(
        frame
        + """
layout(local_size_x=64) in;
layout(std430,binding=0) readonly buffer World {vec4 scene[];};
layout(std430,binding=2) readonly buffer History {Texel atlas[];};
#include "gather.glsl"
#include "panel.glsl"
#define STATE_BINDING 3
"""
        + state
        + helpers.replace("rand(", "uniform01(")
        + '#include "ray.glsl"\n'
    )
    (shaders / "simple-header.glsl").write_text(
        "#define DDGI_FRAME_BINDING 0\n"
        + frame
        + "layout(local_size_x=64) in;\n#define STATE_BINDING 1\n"
        + state
    )
    project = (
        blend[
            blend.index("struct BlendTexel") : blend.index("layout(std430,binding=3)")
        ]
        .replace("binding = 1", "binding = 0")
        .replace("DDGI_FRAME_BINDING 2", "DDGI_FRAME_BINDING 1")
    )
    (shaders / "project-header.glsl").write_text(
        '#define TRACKED\n#include "grid.glsl"\n'
        + project
        + "layout(local_size_x=64) in;\n#define STATE_BINDING 2\n"
        + state
    )
    stages = {}
    for name, _, kind in PASSES:
        body = (
            (HERE / (name + ".comp")).read_text()
            if name not in ("smooth-x", "smooth-y", "guide")
            else (
                f"#define AXIS {('smooth-x','smooth-y','guide').index(name)}\n"
                + (HERE / "spatial.comp").read_text()
            )
        )
        stages[name] = (
            pre
            + ("#extension GL_EXT_ray_query : require\n" if kind != "simple" else "")
            + body,
            kind != "simple",
        )
    stages["prepare"] = (
        replace(
            (shaders / "prepare.comp").read_text(),
            "uint entry = plan[p];",
            "uint entry = frame.x == 0u ? 0x80000001u : 0u;",
        ),
        True,
    )
    for name, (body, ray_query) in stages.items():
        comp, spv = shaders / (name + ".comp"), shaders / (name + ".spv")
        comp.write_text(body)
        target = "vulkan1.2" if ray_query else "vulkan1.1"
        subprocess.run(
            [
                "glslangValidator",
                "-V",
                "--target-env",
                target,
                str(comp),
                "-o",
                str(spv),
            ],
            check=True,
        )
        subprocess.run(["spirv-val", "--target-env", "vulkan1.3", str(spv)], check=True)

    layouts = {
        "trace": (
            "(Read,world_bytes),(Read,full_frame),(Read,atlas_bytes),(Update,extra_bytes)",
            "world,frame,atlas,extra",
            "Some(scene.clone())",
        ),
        "simple": ("(Read,full_frame),(Update,extra_bytes)", "frame,extra", "None"),
        "project": (
            "(Update,atlas_bytes),(Read,full_frame),(Update,extra_bytes)",
            "atlas,frame,extra",
            "Some(scene.clone())",
        ),
    }
    host = src / "src/ddgi.rs"
    s = (
        host.read_text()
        .replace("u64::from(probes)*56*16", str(STATE_BYTES) + "u64")
        .replace("Some(scene),", "Some(scene.clone()),")
    )
    make, dispatch, reserve = [], [], []
    for idx, (name, groups, kind) in enumerate(PASSES, 6):
        layout, buffers, accel = layouts[kind]
        make.append(
            f'programs.push(make(include_bytes!("../shaders/ddgi/{name}.spv"),[64,1,1],DispatchWorkgroups::Fixed([{groups},1,1]),&[{layout}],{accel})?);'
        )
        sizes = dict(
            world="self.world_bytes",
            frame="bytes",
            atlas="self.atlas_bytes",
            extra=str(STATE_BYTES),
        )
        bindings = ",".join(
            f"slot({i},b.{b},{sizes[b]})" for i, b in enumerate(buffers.split(","))
        )
        dispatch.append(f'g.dispatch("{name}",&self.programs[{idx}],&[{bindings}])?;')
        reserve.append(f'({idx},"{name}"),')
    s = replace(
        s,
        "        Ok(Self {\n            volume,",
        "\n".join(make) + "\n        Ok(Self {\n            volume,",
    )
    a = s.index("        if (lighting.seed & 192)")
    s = s[:a] + s[s.index("        g.dispatch(\n", a) :]
    host.write_text(
        replace(s, "self.record(g, b, bytes)", "\n".join(dispatch) + "\nOk(())")
    )
    main = src / "main.rs"
    s = main.read_text().replace("u64::from(tracking.probes())*56*16", str(STATE_BYTES))
    s = replace(s, "    let grid = DdgiVolume::new(", """    if args[5] != "base" || args[8] != "2992" || bytes.len() % 36 != 0
        || world.len() / 32 != triangles.len() || world.len() % 32 != 0 {
        return Err("paper ADGI requires the fixed Sponza grid and matching triangle records".into());
    }
    let grid = DdgiVolume::new(""")
    s = replace(s, '(5,"select probe slots"),', "".join(reserve))
    s = (
        s.replace("accesses: 24", "accesses: 64")
        .replace("passes: 12", "passes: 24")
        .replace("name_bytes: 256", "name_bytes: 512")
    )
    s = s.replace(
        "settings.max_shader_bindings += 10", "settings.max_shader_bindings += 64"
    )
    a = s.index("        let plan_token=")
    s = s[:a] + s[s.index("        let published", a) :]
    a = s.index("        if let (Some(t),Some(pt))")
    s = (
        s[:a]
        + """        if let Some(t)=state_token{
            done.readback_into(t,&mut auditor.state)?;
            auditor.schedule(f,mask)?;
        }
"""
        + s[s.index("        if let Some(t)=token", a) :]
    )
    main.write_text(s)
    audit = src / "audit.rs"
    s = audit.read_text().replace(
        'Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/tasks/sashiko-pjs9")',
        'Path::new(env!("CAPTURE_MASK_DIR"))',
    )
    s = s.replace(
        "valid64,valid128,valid256,actual_rays,max_age,max_completed_gap",
        "pilot,static,dynamic,active_octants",
    )
    a = s.index("        let mut counts=[0u32;3]")
    s = (
        s[:a]
        + """        let mut counts=[0u32;4];
        for i in 0..N {for j in 0..4 {counts[j]+=word(&self.state,i*4+j);}}
        writeln!(self.telemetry,"{f},{},{},{},{}",counts[0],counts[1],counts[2],counts[3])?;
"""
        + s[s.index("        Ok(())", a) :]
    )
    audit.write_text(s)
    env = dict(os.environ, CAPTURE_MASK_DIR=str(out), CARGO_MANIFEST_DIR=str(src))
    exe = out / ("paper.exe" if os.name == "nt" else "paper")
    args = [
        "rustc",
        "--edition=2024",
        "-C",
        "opt-level=3",
        "-C",
        "panic=abort",
        "-A",
        "warnings",
        str(src / "main.rs"),
        "-o",
        str(exe),
        "-L",
        "dependency=" + str(deps),
    ]
    for lib in (
        "glam",
        "sashiko_renderer",
        "sashiko_lighting_bake",
        "sashiko_asset",
        "half",
    ):
        (path,) = deps.glob("lib" + lib + "-*.rlib")
        args += ["--extern", lib + "=" + str(path)]
    for path in (deps.parent / "build").glob("*/out"):
        args += ["-L", "native=" + str(path)]
    subprocess.run(args, env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DEFAULT)
    parser.add_argument("--deps", type=Path, default=ROOT / "target/q0nd/release/deps")
    args = parser.parse_args()
    build(args.out.resolve(), args.deps.resolve())
