"""Evaluate Vulkan Ray Query DDGI against Lucy Cycles and dynamic scene controls."""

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


# Camera (x, y), dominant color channel, material-shaded linear Cycles value.
# References come from the 2048-spp indirect camera, averaged in linear space.
SPOTS = {
    "ceiling": (65, 14, 0, 0.05915),
    "left_wall": (33, 42, 0, 0.03222),
    "floor": (219, 210, 0, 0.03021),
    "right_wall": (259, 54, 1, 0.05120),
    "back_wall": (129, 37, 0, 0.04769),
}


def spot_indices(camera):
    mask = camera["mask"]
    if not all(mask[y, x] for x, y, _, _ in SPOTS.values()):
        raise ValueError("a regression pixel no longer hits the room")
    indices = mask.cumsum().reshape(mask.shape) - 1
    return [indices[y, x] for x, y, _, _ in SPOTS.values()]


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
    panels, static_triangles, surfaces = [], [], []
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
            if extent[1] > 1e-6 or len(tri) != 2:
                raise ValueError("expected horizontal rectangular fixture emitter")
            panels.append(np.array([(flat.min(axis=0) + flat.max(axis=0)) / 2,
                                    [extent[0]/2, 0, 0], [0, 0, extent[2]/2], mesh["emission"]]))
        else:
            static_triangles.append(tri)
            surfaces.append(records[:, :2])
    if not all(np.isfinite(r).all() for r in materials):
        raise ValueError("invalid surface material or geometric normal")
    np.concatenate(static_triangles).astype("<f4").tofile(directory / "triangles.bin")
    np.concatenate(surfaces).tofile(directory / "world.bin")
    (directory / "volume.txt").write_text("-1 0 -1 1 2 1 8 8 8")
    with (directory / "lights.txt").open("w") as stream:
        for frame in range(240):
            values = list(scene["sky"])
            for panel in panels:
                light = panel.copy()
                light[3] *= 1.0 if frame < 120 else 0.25
                values.extend(light.ravel())
            print(*values, file=stream)
    patches = np.concatenate(list(scene["patches"].values()))
    floor_v, floor_u = (np.indices((64, 64)).reshape(2, -1) + 0.5) / 64
    floor = np.stack((2 * floor_u - 1, np.zeros(4096), 1 - 2 * floor_v), axis=-1)
    points = patches
    normals = np.broadcast_to([0, 1, 0], patches.shape)
    if camera is not None:
        spots = spot_indices(camera)
        points = np.concatenate((points, camera["positions"][spots]))
        normals = np.concatenate((normals, camera["normals"][spots]))
    prefix = len(points)
    points = np.concatenate((points, floor))
    normals = np.concatenate((normals, np.broadcast_to([0, 1, 0], floor.shape)))
    if surface is not None:
        tri = triangles[surface.mesh][surface.ids]
        points = np.concatenate((points, (surface.weights * tri).sum(axis=1)))
        normals = np.concatenate((normals, materials[surface.mesh][surface.ids, 0, :3]))
    if camera is not None:
        # Ceiling hit of frame 101, probe 232, ray 62, 1 cm above the emitter.
        points = np.concatenate((points, camera["positions"], [[-0.23987895, 2, -0.08983849]]))
        normals = np.concatenate((normals, camera["normals"], [[0, -1, 0]]))
    data = np.zeros(((len(points) + 63) // 64 * 64, 2, 4), dtype="<f4")
    data[: len(points), 0, :3], data[: len(points), 1, :3] = points, normals
    data.tofile(directory / "receivers.bin")
    (directory / "patch-count.txt").write_text(str(prefix))
    return prefix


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
    from reference import verify_directions, verify_probe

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
        spacing_m=1.95 / 7,
        boundary_inset_m=0.025,
        rays_per_probe=256,
        fixed_rays=32,
        warmup=args.warmup,
        irradiance_units="linear RGB E/pi",
        frames=240,
        dim_at_frame=120,
        dim_scale=0.25,
        seed=args.seed,
        reference_scene_sha256=scene_hash,
        quality_failures=[],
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
        subprocess.run([binary, directory, str(args.seed), str(args.warmup)], check=True, env=environment)
        oracle_error = verify_probe(directory, args.seed)
        samples = np.fromfile(directory / "frame-119.bin", "<f4").reshape(-1, 2, 4)[:, :, :3]
        prefix = np.fromfile(directory / "patches.bin", "<f4").reshape(240, count, 2, 4)
        patch_count = 16 * len(scene["patches"])
        series = prefix[:, :patch_count].reshape(240, len(scene["patches"]), 16, 2, 4)
        dim = np.fromfile(directory / "frame-239.bin", "<f4").reshape(-1, 2, 4)
        if not all(np.isfinite(x).all() for x in (samples, prefix, dim)):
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
                direct=signal[1].tolist(),
                full=(signal[0] + signal[1]).tolist(),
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
            # Static receivers and geometry: only the authored light intensity changes.
            direct_series = series[:, :, :, 1, :3]
            for block, scale in ((direct_series[:120], 1), (direct_series[120:], 0.25)):
                expected = np.broadcast_to(direct_series[0] * scale, block.shape)
                np.testing.assert_array_equal(block, expected)
            # Linear red-channel E/pi, before multiplying by the wall material.
            # The two Cycles 2048-spp seeds gave 0.06312 and 0.06402 indirect.
            pixel = first + np.count_nonzero(camera["mask"].ravel()[: 73 * 320 + 57])
            np.testing.assert_allclose(
                camera["positions"][pixel - first], [-1, 1.431492, -0.058827], atol=1e-5
            )
            indirect, direct = samples[pixel, :, 0]
            np.testing.assert_allclose(direct, 0.20863, atol=0.003)
            if not np.isclose(indirect, 0.06357, atol=0.02, rtol=1e-7):
                report["quality_failures"].append(f"wall indirect red at frame 119: {indirect}")
            ceiling = samples[first + len(camera["positions"]), 1, 0]
            # Independent area integral (240 x 240 Gauss-Legendre quadrature).
            np.testing.assert_allclose(ceiling, 6.8401, atol=0.005)
            rays = np.fromfile(directory / "probe-232-frame-101-rays.bin", "<f4").reshape(256, 2, 4)
            verify_directions(rays, 101 + args.warmup, args.seed)
            if not np.all((rays[:, 1, :3] >= 0) & (rays[:, 1, :3] < 8)):
                raise ValueError("unbounded reflected radiance")
            np.testing.assert_allclose(rays[:, 1, 3].sum(), 224, atol=1e-5)
            result["camera_spots"] = {}
            indices = spot_indices(camera)
            for j, (spot_name, (x, y, channel, truth)) in enumerate(SPOTS.items()):
                idx = indices[j]
                albedo = camera["diffuse"][idx, channel]
                steady = prefix[80:120, patch_count + j, 0, channel] * albedo
                np.testing.assert_allclose(samples[first + idx, 0, channel] * albedo, steady[-1], atol=1e-7)
                result["camera_spots"][spot_name] = dict(
                    xy=[x, y], cycles=truth, frame_119=float(steady[-1]),
                    mean=float(steady.mean()), temporal_std=float(steady.std()),
                    peak_to_peak=float(np.ptp(steady)),
                )
                if abs(steady.mean() - truth) > 0.012 or np.ptp(steady) > 0.018:
                    report["quality_failures"].append(
                        f"steady-state indirect lighting at {spot_name}: {steady.min()}..{steady.max()}"
                    )
            result["lighting_regression"] = dict(
                wall_pixel_xy=[57, 73],
                direct_red=float(direct),
                indirect_red=float(indirect),
                ceiling_direct=float(ceiling),
                probe_peak_reflected=float(rays[:, 1, :3].max()),
            )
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
    from scene_changes import check_scenes

    changes = check_scenes(out, binary, args.seed, args.validation, scenes["lucy-room"], args.warmup)
    report["scene_changes"] = changes
    for key in ("red_after_40", "green_after_40"):
        if changes[key] <= 0.001:
            report["quality_failures"].append(f"indirect lighting did not follow {key}: {changes[key]}")
    if changes["final_indirect_max_delta"] > 0.001:
        report["quality_failures"].append(f"removed emitter history persists: {changes['final_indirect_max_delta']}")
    (out / "report.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(out / "report.json", flush=True)
    if report["quality_failures"]:
        raise ValueError("\n".join(report["quality_failures"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--validation", action="store_true", help="require Vulkan Core and SyncVal")
    parser.add_argument("--warmup", type=int, default=768, help="initial-lighting updates after the frame-zero oracle")
    parser.add_argument("--seed", type=int, default=0, help="32-bit probe sampling seed")
    args = parser.parse_args()
    if args.warmup < 0:
        parser.error("--warmup must be nonnegative")
    if not 0 <= args.seed <= 0xffffffff:
        parser.error("--seed must fit in a u32")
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
