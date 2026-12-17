"""Build the Windows Sponza experiment against this checkout (offline Cargo)."""

from pathlib import Path
import os
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ISSUE = os.environ.get("SASHIKO_ISSUE", "")
if not re.fullmatch(r"sashiko-[a-z0-9]+(?:\.[0-9]+)*", ISSUE):
    raise SystemExit("Set SASHIKO_ISSUE to the current Beads ID before running static180")
MAIN = Path(subprocess.check_output(
    ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
    cwd=ROOT, encoding="utf-8",
).strip()).parent
OUT = MAIN / "task-runs" / ISSUE / "short"
EVIDENCE = ROOT / "docs/verification/lighting/ddgi"


def replace(path, old, new):
    text = path.read_text(encoding="utf-8")
    if text.count(old) != 1:
        raise ValueError(f"{path}: unexpected shader ABI")
    path.write_text(text.replace(old, new), encoding="utf-8")


def compile_shader(folder, source, name, *flags, target="vulkan1.2"):
    subprocess.run(
        ["glslangValidator", "-V", "--target-env", target, *flags, source, "-o", name],
        cwd=folder,
        check=True,
    )
    subprocess.run(["spirv-val", "--target-env", target, name], cwd=folder, check=True)


def stage_driver(src):
    # Build the driver and both consumers against the same instrumented renderer.
    driver = src / "capture"
    (driver / "src").mkdir(parents=True, exist_ok=True)
    crates = (src / "crates").as_posix()
    (driver / "Cargo.toml").write_text(
        f"""[workspace]
[package]
name = "ddgi-capture"
version = "0.1.0"
edition = "2024"

[dependencies]
sashiko-renderer = {{ path = "{crates}/sashiko-renderer", features = ["vulkan"] }}
sashiko-lighting = {{ path = "{crates}/sashiko-lighting", features = ["vulkan"] }}
sashiko-asset = {{ path = "{crates}/sashiko-asset", features = ["renderer"] }}

[features]
diagnostics = ["sashiko-renderer/development-validation"]
memory = ["sashiko-renderer/memory-profiling"]
counters = ["sashiko-renderer/vulkan-diagnostics"]
""",
        encoding="utf-8",
    )
    shutil.copyfile(ROOT / "Cargo.lock", driver / "Cargo.lock")
    return driver


def main():
    mode = sys.argv[1:]
    local = mode == ["--local-curves"]
    allocation = mode == ["--sun-allocation"]
    unclamped = mode == ["--sun-hybrid-unclamped"]
    spatial = {"--ea-spatial-mild": (0.5, 0.5), "--ea-spatial-strong": (1.0, 1.0),
               "--ea-spatial-screen": (1.0, 0.0), "--ea-spatial-feedback": (0.0, 1.0)}
    hold_modes = {
        "--ea-hold": "EA_HOLD",
        "--ea-ratio": "EA_RATIO",
        "--ea-short": "EA_SHORT",
        "--ea-short-relaxed": "EA_SHORT_RELAXED",
        "--ea-persistent": "EA_PERSISTENT",
        "--ea-persistent-audit": "EA_PERSISTENT_AUDIT",
        "--ea-normalization": "EA_NORMALIZATION",
        "--ea-history-cause": "EA_HISTORY_CAUSE",
        **dict.fromkeys(spatial, "EA_PERSISTENT"),
    }
    hold_define = hold_modes.get(mode[0]) if len(mode) == 1 else None
    ea = hold_define is not None or mode in (["--ea-history"], ["--ea-direction-history"])
    adaptive_history = ea or mode == ["--adaptive-history"]
    hybrid = unclamped or adaptive_history or mode == ["--sun-hybrid"]
    natural = local or allocation or mode == ["--natural-curves"]
    curves = natural or mode == ["--curves"]
    out = OUT.parent / "sleep180" if mode == ["--sleep"] else OUT
    if hybrid:
        out = OUT.parent / mode[0][2:]
    elif mode == ["--sun-receiver"]:
        out = OUT.parent / "sun-allocation/tap-build"
        mode = ["--flicker"]
    elif mode == ["--flicker"]:
        out = OUT.parent / "flicker180"
    elif mode == ["--history"]:
        out = OUT.parent / "history180"
    elif mode == ["--frame-history"]:
        out = OUT.parent / "frame-history"
    elif mode == ["--initial-alpha"]:
        out = OUT.parent / "initial-alpha"
        mode = ["--frame-history"]
    elif curves:
        out = OUT.parent / ("local-response" if local else "natural-curves" if natural else "curves")
        if allocation:
            out = OUT.parent / "sun-allocation"
        mode = ["--frame-history"]
    elif mode == ["--decay"]:
        out = OUT.parent / "decay"
    elif mode not in ([], ["--sleep"]):
        raise SystemExit("usage: build.py [--sleep|--flicker|--history|--frame-history|--initial-alpha|--curves|--natural-curves|--sun-allocation|--sun-receiver|--sun-hybrid|--sun-hybrid-unclamped|--adaptive-history|--ea-history|--ea-direction-history|--ea-hold|--ea-ratio|--ea-short|--ea-short-relaxed|--ea-persistent|--ea-persistent-audit|--ea-normalization|--ea-history-cause|--ea-spatial-mild|--ea-spatial-strong|--ea-spatial-screen|--ea-spatial-feedback|--local-curves|--decay]")
    src = out / "src"
    packages = ("sashiko-renderer", "sashiko-lighting", "sashiko-asset")
    (src / "tools/shaders").mkdir(parents=True, exist_ok=True)
    inventory = "tools/shaders/ddgi-reviewed.json"
    shutil.copyfile(ROOT / inventory, src / inventory)
    workspace = (
        (ROOT / "Cargo.toml")
        .read_text()
        .split('resolver = "3"', 1)[1]
        .split("# Retain release")[0]
    )
    for name in packages:
        dest = src / "crates" / name
        shutil.copytree(ROOT / "crates" / name, dest, dirs_exist_ok=True)
        manifest = dest / "Cargo.toml"

        def dependency(match):
            path = (ROOT / "crates" / name / match[1]).resolve()
            if path.parent == ROOT / "crates" and path.name in packages:
                return match[0]
            return f'path = "{path.as_posix()}"'

        text = re.sub(r'path = "(\.\./[^"]+)"', dependency, manifest.read_text())
        manifest.write_text(
            text
            + "\n[workspace]\n"
            + workspace.replace(
                'path = "crates/sashiko-heap"',
                'path = "' + (ROOT / "crates/sashiko-heap").as_posix() + '"',
            )
        )
    # A private experiment slot changes only static post-burn-in samples.
    # Keep scene invalidation and the dynamic chain at the production value.
    renderer = src / "crates/sashiko-renderer"
    layout = renderer / "src/ddgi/layout.rs"
    replace(
        layout,
        "key[CHAIN_SAMPLES] = config.chain_samples.to_le_bytes();",
        "key[CHAIN_SAMPLES] = 16u32.to_le_bytes();\n                key[165] = config.chain_samples.to_le_bytes();",
    )
    shaders = renderer / "shaders/ddgi"
    replace(shaders / "paper-walk.comp", "plan[key + DDGI_CHAIN_SAMPLES]", "plan[key + 165u]")
    # Extend only the private copy. Preserve the native cache and chain
    # offsets so checkpoints can be restored across these experiments.
    extra = {"--sleep": 1, "--flicker": 216, "--decay": 64 * 5 + 32 * 5}
    if mode == ["--frame-history"]:
        extra[mode[0]] = 64 * (7 if allocation else 5 if curves else 4)
    if mode and mode[0] in extra:
        prefix = "4 + " if allocation else ""
        replace(layout, "ADGI_WORDS * n", f"{prefix}(ADGI_WORDS + {extra[mode[0]]}) * n")
    if mode == ["--sleep"]:
        replace(
            shaders / "paper-walk.comp",
            "for (uint i = 0u; i < samples",
            """
  if (state[level * controlWords + 180u] == 1u) samples = 8u;
  for (uint i = 0u; i < samples""",
        )
        replace(
            shaders / "paper-walk.comp",
            "    paperSample(p, ray,",
            """
    if (state[level * controlWords + 183u] != 0u)
      atomicMax(state[paperChain(probeCount(), laneCount()) + p], frame.x + 1u);
    paperSample(p, ray,""",
        )
        replace(
            shaders / "variability.comp",
            "state[header + 2u] = 0u;",
            """state[header + 2u] = 0u;
            state[header + 180u] = 0u;
            state[header + 181u] = 0u;
            state[header + 182u] = frame.x;
            state[header + 191u] = 0u;""",
        )
    if mode == ["--flicker"]:
        from flicker_shader import instrument

        instrument(renderer, shaders)
    if mode == ["--frame-history"]:
        from frame_shader import instrument

        instrument(renderer, shaders, curves=curves, natural=natural, local=local)
        if allocation:
            from sun_allocation_build import shaders_for_allocation

            shaders_for_allocation(renderer, shaders)
    if mode == ["--decay"]:
        from decay_shader import instrument

        instrument(renderer, shaders)
    if mode == ["--history"]:
        # Private header word outside the variability key. Native=0, freeze=UINT_MAX.
        replace(
            shaders / "adgi-accumulate.glsl",
            "  adgiObserve(address, light,",
            "  if (state[183] == 0xffffffffu) return;\n  adgiObserve(address, light,",
        )
        replace(
            shaders / "adgi-accumulate.glsl",
            "      for (uint c =",
            "      if (channels == 3u && state[183] != 0u && count != 0u)\n"
            "        weight = 1. / float(state[183]);\n      for (uint c =",
        )
        for stage in ("pilot", "dynamic"):
            compile_shader(
                shaders,
                f"paper-{stage}.comp",
                f"metrics-paper-{stage}.spv",
                "-DDDGI_METRICS=1",
            )
    replace(
        shaders / "variability.comp",
        "if (i != DDGI_DELTA_SECONDS &&",
        "if (i != DDGI_DELTA_SECONDS && i != 165u &&",
    )
    compile_shader(shaders, "variability.comp", "variability.spv", target="vulkan1.1")
    for name, flags in (
        ("paper-walk", []),
        ("metrics-paper-walk", ["-DDDGI_METRICS=1"]),
    ):
        compile_shader(shaders, "paper-walk.comp", name + ".spv", *flags)
    driver = stage_driver(src)
    for name in ("pixels", "totals"):
        shutil.copyfile(HERE / (name + ".comp"), driver / "src" / (name + ".comp"))
        extended_counts = name == "totals" and mode in (["--frame-history"], ["--decay"])
        flags = ["-DFRAME_HISTORY"] if extended_counts else []
        compile_shader(
            driver / "src", name + ".comp", name + ".spv", *flags, target="vulkan1.1"
        )
    for name, flags in (
        ("snapshot", ["-DSNAPSHOT"]),
        ("observe", []),
        ("decide", ["-DDECIDE"]),
        ("decide-log", ["-DDECIDE", "-DLOG"]),
    ):
        compile_shader(
            driver / "src",
            HERE / "sleep.comp",
            name + ".spv",
            "-I" + str(shaders),
            *flags,
            target="vulkan1.1",
        )
    for name in ("main.rs", "camera.rs", "reduce.rs", "decision_test.rs", "flicker.rs", "decay.rs"):
        shutil.copyfile(HERE / name, driver / "src" / name)
    if mode == ["--frame-history"]:
        replace(
            driver / "src/main.rs",
            "if i == 5 && flicker {",
            "if i == 5 && file.len() + reduce::PROBES as usize * 64 * 16 == init[i].len() {\n"
            "                file.len()\n            } else if i == 5 && flicker {",
        )
    if mode in (["--history"], ["--frame-history"]):
        replace(
            driver / "src/main.rs",
            "copy_from_slice(&policy.to_le_bytes());",
            'copy_from_slice(&std::env::var("STATIC180_HISTORY_DENOM")?.parse::<u32>()?.to_le_bytes());',
        )
    if curves:
        from curve_build import configure_driver

        configure_driver(driver / "src/main.rs", natural=natural)
        if allocation:
            from sun_allocation_build import driver_for_allocation

            driver_for_allocation(driver / "src/main.rs")
    if local:
        from local_build import configure_driver as local_driver

        local_driver(driver)
    if hybrid:
        from sun_hybrid_build import configure

        if mode[0] in spatial:
            from spatial_weights import configure_weights

            configure_weights(out, renderer, *spatial[mode[0]])
        configure(renderer, driver, unclamped=unclamped or adaptive_history, adaptive_history=adaptive_history,
                  ea_bins=(36 if hold_define or mode == ["--ea-direction-history"] else 1) if ea else 0,
                  hold_define=hold_define)
        if mode in (["--ea-spatial-screen"], ["--ea-spatial-feedback"]):
            # A frozen indirect draw publishes the restored buffers without writing any tap selector.
            replace(driver / "src/main.rs", "} else {\n            let camera = DdgiCamera {",
                    "} else if flags & 4096 == 0 {\n            let camera = DdgiCamera {")
    for name, flags in (("capture", ["--features", "counters"]), ("timing", [])):
        if hybrid and name == "timing":
            continue
        if mode in (["--flicker"], ["--history"], ["--frame-history"], ["--decay"]) and name == "timing":
            continue
        subprocess.run(
            [
                "cargo",
                "build",
                "--offline",
                "--release",
                *flags,
                "--manifest-path",
                driver / "Cargo.toml",
                "--target-dir",
                ROOT / "target",
            ],
            check=True,
        )
        shutil.copyfile(ROOT / "target/release/ddgi-capture.exe", out / (name + ".exe"))
    if mode == ["--sun-hybrid"] or sys.argv[1:] == ["--sun-receiver"]:
        from flicker_receiver import build as build_receiver

        build_receiver(out)


if __name__ == "__main__":
    main()
