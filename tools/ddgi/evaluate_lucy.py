"""Evaluate the fixed Vulkan Ray Query DDGI volume against the Lucy Cycles fixtures."""

import argparse
import csv
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
LIGHTMAP = ROOT / "tools/lightmap"
FIXTURE = ROOT / "crates/sashiko-lightmap-bake/tests/fixtures/cycles/lucy"


def build(validation):
    features = "vulkan,development-validation" if validation else "vulkan"
    command = [
        "cargo",
        "build",
        "--release",
        "--locked",
        "-p",
        "sashiko-lighting-bake",
        "--features",
        features,
        "--example",
        "lucy_ddgi",
        "--message-format=json-render-diagnostics",
    ]
    lines = subprocess.check_output(command, cwd=ROOT, text=True).splitlines()
    return next(
        row["executable"]
        for row in map(json.loads, lines)
        if row.get("target", {}).get("name") == "lucy_ddgi" and row.get("executable")
    )


def prepare(directory, scene, surface, camera):
    triangles, materials = [], []
    header = np.zeros((4, 4), dtype="<f4")
    header[0, :3] = scene["sky"]
    for mesh in scene["meshes"]:
        tri = np.array(mesh["triangles"])
        triangles.append(tri)
        n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        normals = n / np.linalg.norm(n, axis=1, keepdims=True)
        records = np.zeros((len(tri), 3, 4), dtype="<f4")
        records[:, 0, :3], records[:, 1, :3], records[:, 2, :3] = (
            normals,
            mesh["diffuse"],
            mesh["emission"],
        )
        materials.append(records)
        if any(mesh["emission"]):
            flat = tri.reshape(-1, 3)
            extent = np.ptp(flat, axis=0)
            if header[2, 0] or extent[1] > 1e-6 or len(tri) != 2:
                raise ValueError("expected a single horizontal rectangular panel")
            header[1, :3] = (flat.min(axis=0) + flat.max(axis=0)) / 2
            header[2, :2], header[3, :3] = extent[[0, 2]], mesh["emission"]
    if not all(np.isfinite(r).all() for r in materials):
        raise ValueError("invalid surface material or geometric normal")
    np.concatenate(triangles).astype("<f4").tofile(directory / "triangles.bin")
    with (directory / "world.bin").open("wb") as stream:
        header.tofile(stream)
        np.concatenate(materials).tofile(stream)
    patches = np.concatenate(list(scene["patches"].values()))
    floor_v, floor_u = (np.indices((64, 64)).reshape(2, -1) + 0.5) / 64
    floor = np.stack((2 * floor_u - 1, np.zeros(4096), 1 - 2 * floor_v), axis=-1)
    points = np.concatenate((patches, floor))
    normals = np.broadcast_to([0, 1, 0], points.shape)
    if surface is not None:
        tri = triangles[surface.mesh][surface.ids]
        points = np.concatenate((points, (surface.weights * tri).sum(axis=1)))
        normals = np.concatenate((normals, materials[surface.mesh][surface.ids, 0, :3]))
    if camera is not None:
        points = np.concatenate((points, camera["positions"]))
        normals = np.concatenate((normals, camera["normals"]))
    data = np.zeros(((len(points) + 63) // 64 * 64, 2, 4), dtype="<f4")
    data[: len(points), 0, :3], data[: len(points), 1, :3] = points, normals
    data.tofile(directory / "receivers.bin")
    (directory / "patch-count.txt").write_text(str(len(patches)))
    return len(patches)


def errors(values, reference):
    delta = abs(values - reference)
    return dict(
        samples=len(delta.reshape(-1, 3)),
        rgb_mae=float(delta.mean()),
        p95_max_channel=float(np.percentile(delta.max(axis=-1), 95)),
    )


def save_image(path, linear, scale=1):
    from PIL import Image

    srgb = np.maximum(0, linear * scale)
    srgb = np.where(srgb <= 0.0031308, 12.92 * srgb, 1.055 * srgb ** (1 / 2.4) - 0.055)
    Image.fromarray(np.uint8(np.clip(srgb, 0, 1) * 255 + 0.5)).save(path)


def response(series):
    # The only emitter scales by 1/4, so the stationary transport scales exactly.
    luma = series @ np.array([0.2126, 0.7152, 0.0722])
    before = luma[104:120].mean()
    target = before * 0.25
    reached = luma[120:] <= target + (before - target) * 0.1
    hits = np.flatnonzero(reached[:-2] & reached[1:-1] & reached[2:])
    frames = int(hits[0]) + 1 if before > 1e-8 and hits.size else None
    return dict(
        initial_luminance=float(before),
        target_luminance=float(target),
        final_luminance=float(luma[-16:].mean()),
        frames_to_90_percent=frames,
        seconds_at_60_hz=frames / 60 if frames is not None else None,
    )


def evaluate(args):
    from compare_bakers import read_exr
    from lucy_surface import LucySurface
    from camera import camera_receivers, camera_images
    from reference import verify_probe

    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [sys.executable, "-B", LIGHTMAP / "compare_fixture.py", out / "fixture.json", "lucy"],
        check=True,
    )
    scenes = json.loads((out / "fixture.json").read_bytes())
    ref = json.loads((FIXTURE / "reference.json").read_bytes())
    scene_hash = hashlib.sha256(
        (FIXTURE / "scenes.json").read_bytes().replace(b"\r\n", b"\n")
    ).hexdigest()
    if scene_hash != ref["scene_sha256"]:
        raise ValueError("room scene differs from Cycles reference")
    binary = build(args.validation)
    report = dict(
        backend="Vulkan Ray Query",
        validation=args.validation,
        grid=[8] * 3,
        spacing_m=0.25,
        rays_per_probe=64,
        irradiance_units="linear RGB E/pi",
        frames=240,
        dim_at_frame=120,
        dim_scale=0.25,
        seed=0,
        reference_scene_sha256=scene_hash,
        scenes={},
    )
    report["binary_sha256"] = hashlib.sha256(Path(binary).read_bytes()).hexdigest()
    report["shader_sha256"] = {
        p.name: hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted((ROOT / "crates/sashiko-renderer/shaders/ddgi").glob("*.spv"))
    }
    report["build"] = {
        "profile": "release",
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
    }
    for name, scene in scenes.items():
        directory = out / name
        directory.mkdir(exist_ok=True)
        floor_ref = read_exr(FIXTURE / (name + "-indirect.exr"))
        surface = None
        if name == "lucy-room":
            lucy_ref = read_exr(FIXTURE / "lucy-surface-indirect.exr", with_alpha=True)
            surface = LucySurface(scene, lucy_ref, ref["lucy_surface_uv_sha256"])
            if len(surface.ids) != 5014:
                raise ValueError("Lucy receiver mask changed")
        camera = camera_receivers(scene, surface) if surface is not None else None
        count = prepare(directory, scene, surface, camera)
        environment = os.environ.copy()
        if args.validation:
            settings = directory / "vk_layer_settings.txt"
            settings.write_text("khronos_validation.syncval_shader_accesses_heuristic = true\n")
            environment["VK_LAYER_SETTINGS_PATH"] = str(directory)
        subprocess.run([binary, directory], check=True, env=environment)
        oracle_error = verify_probe(directory)
        samples = np.fromfile(directory / "frame-119.bin", "<f4").reshape(-1, 2, 4)[:, :, :3]
        series = np.fromfile(directory / "patches.bin", "<f4").reshape(
            240, len(scene["patches"]), 16, 2, 4
        )
        dim = np.fromfile(directory / "frame-239.bin", "<f4").reshape(-1, 2, 4)
        if not all(np.isfinite(x).all() for x in (samples, series, dim)):
            raise ValueError("nonfinite GPU result")
        floor = samples[count : count + 4096, 0].reshape(64, 64, 3)
        floor_dim = dim[count : count + 4096, 0, :3].reshape(64, 64, 3)
        np.save(directory / "floor-minus-cycles.npy", floor - floor_ref)
        patches = {}
        for i, patch in enumerate(scene["patches"]):
            mean = series[:, i, :, :, :3].mean(axis=1)
            signal = mean[119]
            patches[patch] = dict(
                indirect=signal[0].tolist(),
                full=signal[1].tolist(),
                cycles_indirect=ref["scenes"][name][patch]["indirect"]["mean"],
                cycles_direct=ref["scenes"][name][patch]["direct"]["mean"],
            )
            if surface:
                patches[patch]["response"] = response(mean[:, 0])
        with (directory / "response.csv").open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["frame", *scene["patches"]])
            for frame, sample in enumerate(series):
                writer.writerow(
                    [frame, *(sample[:, :, 0, :3].mean(axis=1) @ [0.2126, 0.7152, 0.0722])]
                )
        rows = list(csv.DictReader((directory / "frames.csv").read_text().splitlines()))
        warm = rows[16:120] + rows[136:]
        timing = {
            key: dict(
                zip(("p50", "p95"), np.percentile([float(row[key]) for row in warm], [50, 95]))
            )
            for key in rows[0]
            if key != "frame"
        }
        device, driver, driver_raw, logical, allocated, blocks, acceleration, validation = (
            (directory / "device.txt").read_text().splitlines()
        )
        result = dict(
            first_update_probe_max_error=oracle_error,
            device=device,
            driver=driver,
            driver_raw=driver_raw,
            validation=validation,
            gpu_buffer_bytes=int(logical),
            renderer_vma_allocation_bytes=int(allocated),
            renderer_vma_block_bytes=int(blocks),
            as_vma_allocation_bytes=int(acceleration),
            timing=timing,
            patches=patches,
            floor=errors(floor, floor_ref),
            dim_floor=errors(floor_dim, floor_ref * (0.25 if surface else 1)),
        )
        save_image(
            directory / "floor-comparison.png",
            np.concatenate((floor_ref, floor, abs(floor - floor_ref) * 4), axis=1)[::-1],
        )
        if surface:
            values = samples[count + 4096 : count + 4096 + len(surface.ids), 0]
            result["lucy"] = errors(values, surface.reference)
            result["dim_lucy"] = errors(
                dim[count + 4096 : count + 4096 + len(surface.ids), 0, :3], surface.reference * 0.25
            )
            atlas = np.zeros_like(lucy_ref[:, :, :3])
            atlas[surface.mask] = values
            np.save(
                directory / "lucy-minus-cycles.npy",
                np.where(surface.mask[:, :, None], atlas - lucy_ref[:, :, :3], np.nan),
            )
            first = count + 4096 + len(surface.ids)
            result["camera_receivers"] = len(camera["positions"])
            camera_images(
                camera,
                samples[first : first + len(camera["positions"])],
                floor,
                floor_ref,
                atlas,
                lucy_ref,
                surface,
                directory,
                save_image,
            )
        else:
            sky = np.array(scene["sky"])
            if (
                np.max(abs(floor)) > 0.01
                or np.max(abs(samples[count : count + 4096, 1] - sky)) > 0.01
            ):
                raise ValueError("uniform-plane full sky or reflected-only control failed")
        report["scenes"][name] = result
    (out / "report.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(out / "report.json", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--validation", action="store_true", help="require Vulkan Core and SyncVal")
    args = parser.parse_args()
    if importlib.util.find_spec("bpy") is None:
        common = subprocess.check_output(
            ["git", "-C", str(ROOT), "rev-parse", "--path-format=absolute", "--git-common-dir"],
            text=True,
        ).strip()
        venv = Path(common).parent / ".tools/namaqualand-blender"
        python = venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
        if not python.exists():
            parser.error("run with Blender 4.2 bpy, numpy and Pillow installed")
        sys.exit(subprocess.call([python, "-B", __file__, *sys.argv[1:]]))
    sys.path.insert(0, str(LIGHTMAP))
    import numpy as np

    evaluate(args)
    if sys.platform == "win32":
        os._exit(0)  # bpy 4.2 Windows teardown, as in the reference exporter.
