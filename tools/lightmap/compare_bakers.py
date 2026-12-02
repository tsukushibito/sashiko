"""Run both pinned GPU bakers and compare their decoded lightmaps in world space."""
import argparse
import hashlib
import json
import math
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np
from setup_compare import PACKAGES, digest

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIXTURES = ROOT / "crates/sashiko-lightmap-bake/tests/fixtures/cycles"
TOOLS = ROOT / ".tools"
GODOT = TOOLS / "godot-4.6.3/Godot_v4.6.3-stable_win64.exe"
GLIM = TOOLS / "glim-binary-0.15.1/Editor/glim.dll"


def run(command, cwd, label, env=None):
    log = cwd / (label + ".log")
    with log.open("w", encoding="utf-8") as stream:
        start = time.perf_counter()
        result = subprocess.run(command, cwd=cwd, env=env, stdout=stream,
                                stderr=subprocess.STDOUT, timeout=600)
    if result.returncode:
        raise RuntimeError(f"{label} exited {result.returncode}, see {log}")
    return time.perf_counter() - start


def read_exr(path):
    import bpy
    image = bpy.data.images.load(str(path), check_existing=False)
    try:
        image.colorspace_settings.name = "Non-Color"
        w, h = image.size
        rgb = np.empty(w*h*4, dtype="f")
        image.pixels.foreach_get(rgb)
        return rgb.reshape(h, w, 4)[:, :, :3].copy()
    finally:
        bpy.data.images.remove(image)


def sample(image, uv, rect, top):
    h, w = image.shape[:2]
    xy = (rect[:2] + uv * rect[2:]) * (w, h) - 0.5
    if top:
        xy[..., 1] = h - 1 - xy[..., 1]
    xy = np.clip(xy, [0, 0], [w-1, h-1])
    base = np.floor(xy).astype(int)
    frac = xy - base
    x, y = base[..., 0], base[..., 1]
    u, v = frac[..., 0:1], frac[..., 1:2]
    x1, y1 = np.minimum(x+1, w-1), np.minimum(y+1, h-1)
    return ((image[y, x]*(1-u) + image[y, x1]*u)*(1-v) +
            (image[y1, x]*(1-u) + image[y1, x1]*u)*v)


def write_godot(out, samples):
    plugin = out / "addons/compare"
    plugin.mkdir(parents=True)
    shutil.copyfile(HERE / "godot_compare.gd", plugin / "compare.gd")
    (plugin / "plugin.cfg").write_text('[plugin]\nname="Sashiko benchmark"\ndescription="Lightmap bake"\nauthor="Sashiko"\nversion="1"\nscript="compare.gd"\n')
    (out / "scene.tscn").write_text('[gd_scene format=3]\n[node name="Benchmark" type="Node3D"]\n')
    (out / "project.godot").write_text(
        'config_version=5\n[application]\nconfig/name="Lightmap comparison"\n'
        '[editor_plugins]\nenabled=PackedStringArray("res://addons/compare/plugin.cfg")\n'
        '[rendering]\nrenderer/rendering_method="forward_plus"\n'
        f'lightmapping/bake_quality/low_quality_ray_count={samples}\n')


def run_pass(backend, out, job):
    out.mkdir(parents=True)
    (out / "job.json").write_text(json.dumps(job))
    if backend == "glim":
        cmd = [sys.executable, "-B", HERE / "glim_compare.py", GLIM, out]
        env = None
    else:
        write_godot(out, job["samples"])
        cmd = [GODOT, "--editor", "--rendering-driver", "vulkan", "--single-window",
               "--minimized", "--language", "en", "--audio-driver", "Dummy", "res://scene.tscn"]
        env = os.environ.copy()
        # Keep editor settings, logs and asset library state private to this run.
        for key in ["APPDATA", "LOCALAPPDATA"]:
            env[key] = str(out.parent.parent.parent / "godot-profile" / key)
            Path(env[key]).mkdir(parents=True, exist_ok=True)
    elapsed = run(cmd, out, backend, env)
    if backend == "godot" and any(line.startswith("ERROR:") for line in
                                  (out / "godot.log").read_text(encoding="utf-8", errors="replace").splitlines()):
        raise RuntimeError(f"Godot reported an error: {out / 'godot.log'}")
    result = json.loads((out / "measurement.json").read_text())
    result["process_seconds"] = elapsed
    return result


def store_atlas(out, meta):
    """Serialize the same sampleable RGBA16F format for every page and mip."""
    path = out / "atlas.rgba16f"
    layer = 0
    floor = None
    with path.open("wb") as stream:
        for filename, slices in meta["sources"]:
            stack = read_exr(out / filename)
            for image in np.split(stack, slices)[::-1]:  # bpy rows start at the bottom
                h, w = image.shape[:2]
                if [w, h] != meta["pages"][layer] or not np.isfinite(image).all():
                    raise ValueError(f"invalid atlas slice {layer}")
                rgba = np.ones((h, w, 4), dtype="<f2")
                rgba[:, :, :3] = image
                if not np.isfinite(rgba).all():
                    raise ValueError("nonfinite RGBA16F")
                if layer == meta["floor_layer"]:
                    floor = rgba[:, :, :3].astype("f")
                while True:
                    stream.write(rgba.tobytes())
                    h, w = rgba.shape[:2]
                    if (h, w) == (1, 1):
                        break
                    if (h > 1 and h % 2) or (w > 1 and w % 2):
                        raise ValueError("expected power-of-two atlas")
                    rgba = rgba.reshape(max(1, h//2), min(2, h), max(1, w//2), min(2, w), 4
                                        ).mean(axis=(1, 3), dtype="f").astype("<f2")
                layer += 1
    if floor is None or layer != len(meta["pages"]):
        raise ValueError("incomplete atlas")
    return floor, path.stat().st_size


def evaluate(folder, result, ref, probes):
    size = ref.shape[0]
    grid = (np.moveaxis(np.indices((size, size))[::-1], 0, -1) + 0.5) / size
    modes = {}
    for mode, meta in result.items():
        start = time.perf_counter()
        image, meta["rgba16f_mipchain_bytes"] = store_atlas(folder / mode, meta)
        meta["atlas_conversion_seconds"] = time.perf_counter() - start
        rect = np.array(meta["uv"])
        if not np.isfinite(image).all() or min(rect[2:]) <= 0:
            raise ValueError("invalid floor atlas")
        modes[mode] = (image, rect, meta["top_origin"])
    def at(mode, uv):
        image, rect, top = modes[mode]
        return sample(image, uv, rect, top)
    indirect = at("full", grid) - at("direct", grid)
    error = np.abs(indirect - ref)
    np.save(folder / "indirect-minus-cycles.npy", indirect - ref)
    readings = {}
    # Match the 16 world-space sample centers of each M0 2 mm patch.
    offsets = (np.moveaxis(np.indices((4, 4))[::-1], 0, -1) - 1.5) * 0.00025
    for name, (x, y) in probes.items():
        uv = (np.array([x, y])+1)/2 + offsets
        direct = at("direct", uv).mean(axis=(0, 1))
        full_patch = at("full", uv).mean(axis=(0, 1))
        readings[name] = {"direct": direct.tolist(), "indirect": (full_patch-direct).tolist()}
    full = result["full"]
    return dict(passes=result, patches=readings, floor_rgb_mae=float(error.mean()),
                floor_p95_max_channel=float(np.percentile(error.max(axis=2), 95)),
                atlas_rgba16f_full_mip_bytes=full["rgba16f_mipchain_bytes"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--samples", type=int, default=128)
    parser.add_argument("--density", type=int, default=32, help="requested floor texels per metre for Godot")
    parser.add_argument("--backend", choices=["both", "godot", "glim"], default="both")
    args = parser.parse_args()
    if not (16 <= args.samples <= 4096 and 8 <= args.density <= 256):
        parser.error("samples must be 16..4096, density 8..256")
    backends = ["glim", "godot"] if args.backend == "both" else [args.backend]
    for name, path, package in zip(["glim", "godot"], [GLIM, GODOT], PACKAGES):
        if name in backends and (not path.is_file() or digest(path) != package[4]):
            parser.error(f"run setup_compare.py to install the pinned {name} binary")
    args.output.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="comparison-", dir=args.output.resolve()))
    print(folder, flush=True)
    fixture = folder / "fixtures.json"
    run([sys.executable, "-B", HERE / "compare_fixture.py", fixture], folder, "export")
    scenes = json.loads(fixture.read_text())
    specs = json.loads((FIXTURES / "scenes.json").read_text())["scenes"]
    reference = json.loads((FIXTURES / "reference.json").read_text())
    scene_hash = hashlib.sha256((FIXTURES / "scenes.json").read_bytes().replace(b"\r\n", b"\n")).hexdigest()
    if scene_hash != reference["scene_sha256"]:
        raise ValueError("Cycles reference scene hash differs")
    report = dict(samples=args.samples, density=args.density, platform=platform.platform(),
                  scene_sha256=scene_hash,
                  versions={"godot": "4.6.3-stable", "glim": "0.15.1"}, backends={})
    devices = set()
    for backend in backends:
        rows = report["backends"][backend] = {}
        for scene, inputs in scenes.items():
            # Give Glim a power-of-two page budget scaled by total receiver area.
            area = sum(np.prod(c["extent"]) for c in inputs["charts"])
            size = 2**math.ceil(math.log2(math.sqrt(area)*args.density))
            subdir = folder / backend / scene
            result = {}
            for mode in ["full", "direct"]:
                job = dict(**inputs, direct=mode == "direct", density=args.density,
                           atlas_size=size, samples=args.samples)
                result[mode] = run_pass(backend, subdir / mode, job)
                devices.add(result[mode]["gpu"])
                if len(devices) != 1:
                    raise RuntimeError(f"GPU selection differs: {devices}")
            ref = read_exr(FIXTURES / f"{scene}-indirect.exr")
            row = evaluate(subdir, result, ref, specs[scene]["floor_probes_xy"])
            for patch, values in row["patches"].items():
                values["cycles"] = {mode: reference["scenes"][scene][patch][mode]["mean"]
                                    for mode in ["direct", "indirect"]}
            if scene == "uniform-plane":
                centre = row["patches"]["centre"]
                np.testing.assert_allclose(centre["direct"], inputs["sky"], atol=0.01, rtol=0.04)
                np.testing.assert_allclose(centre["indirect"], 0, atol=0.01)
            elif scene == "diffuse-room":
                # Detect swapped atlas origins or a wrong slice before accepting timing data.
                if max(row["patches"]["shadow"]["direct"]) > 0.02 or max(row["patches"]["front"]["direct"]) <= 0:
                    raise ValueError("room occlusion calibration failed")
            rows[scene] = row
            (folder / "report.json").write_text(json.dumps(report, indent=2, allow_nan=False))
            print(f"{backend} {scene}: full bake {result['full']['prepare_and_bake_seconds']:.3f} s, "
                  f"floor MAE {row['floor_rgb_mae']:.6f}, P95 {row['floor_p95_max_channel']:.6f}, "
                  f"RGBA16F {row['atlas_rgba16f_full_mip_bytes']/2**20:.3f} MiB", flush=True)


if __name__ == "__main__":
    main()
