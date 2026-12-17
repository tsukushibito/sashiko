"""Bake and evaluate the budgeted RGBA16F product on shared surface positions."""

import argparse
import hashlib
import json
import ctypes
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

from compare_bakers import FIXTURES, HERE, ROOT, read_exr, sample
from lucy_surface import LucySurface

UNIT = np.array([0, 0, 1, 1])


def weights(positions, tri):
    a, b = tri[1:] - tri[0]
    det = a[0] * b[1] - a[1] * b[0]
    if abs(det) < 1e-14:
        return None
    q = positions - tri[0]
    u = (q[..., 0] * b[1] - q[..., 1] * b[0]) / det
    v = (a[0] * q[..., 1] - a[1] * q[..., 0]) / det
    return np.stack((1 - u - v, u, v), axis=-1)


def draw_samples(mesh_id, faces, uv, source_uv, shape, mask):
    """Sample at original UV texel centres through each emitted subtriangle."""
    height, width = shape
    coords = np.full((height, width, 2), np.nan)
    for idx, source, indices, bary in faces:
        if idx != mesh_id:
            continue
        tri = np.asarray(bary) @ source_uv[source]
        xy = tri * [width, height] - 0.5
        lo = np.maximum(np.ceil(xy.min(axis=0)).astype(int), 0)
        hi = np.minimum(np.floor(xy.max(axis=0)).astype(int), [width - 1, height - 1])
        if (hi < lo).any():
            continue
        y, x = np.mgrid[lo[1] : hi[1] + 1, lo[0] : hi[0] + 1]
        b = weights(np.stack((x, y), axis=-1), xy)
        if b is None:
            raise ValueError("degenerate projected drawing face")
        keep = b.min(axis=-1) >= -1e-7
        coords[y[keep], x[keep]] = b[keep] @ uv[indices]
    if not np.isfinite(coords[mask]).all():
        raise ValueError("drawing misses reference receivers")
    return coords[mask]


def patch_measurements(folder, scene, floor, faces, uv, floor_uv, page):
    """Map exact world receivers through the emitted drawing, including split charts."""
    h, w = page.shape[:2]
    direct = np.fromfile(folder / "direct.rgb32f", dtype="<f4").reshape(h, w, 3)
    readings = {}
    for name, positions in scene["patches"].items():
        xy = np.asarray(positions)[:, [0, 2]] * [0.5, -0.5] + 0.5
        at = np.full_like(xy, np.nan)
        for mesh, source, indices, bary in faces:
            if mesh == floor:
                b = weights(xy, np.asarray(bary) @ floor_uv[source])
                if b is None:
                    raise ValueError("degenerate floor triangle")
                keep = b.min(axis=-1) >= -1e-7
                at[keep] = b[keep] @ uv[indices]
        if not np.isfinite(at).all():
            raise ValueError(f"uncovered patch {name}")
        readings[name] = {
            key: sample(image, at, UNIT, False).mean(axis=0).tolist()
            for key, image in (("direct", direct), ("indirect", page))
        }
    return readings


def check_patches(row, reference, room):
    for name, patch in reference["scenes"][room].items():
        for signal in ("direct", "indirect"):
            for kind in ("patches", "transport_patches"):
                np.testing.assert_allclose(
                    row[kind][name][signal], patch[signal]["mean"],
                    atol=reference["absolute_tolerance"], rtol=reference["relative_tolerance"],
                    err_msg=f"{room} {kind} {name} {signal}",
                )
    if row["floor"]["mae"] > 0.004 or row["floor"]["p95"] > 0.012:
        raise ValueError("floor error exceeds acceptance limits")


def metrics(delta):
    return dict(
        mae=float(abs(delta).mean()),
        p95=float(np.percentile(abs(delta).max(axis=-1), 95)),
        receivers=len(delta),
    )


def camera_images(folder, page, world, uv, faces, scene, targets):
    # Same 640x480 horizontal sensor fit and world transform as the Cycles preview.
    width, height = 640, 480
    eye = np.array([0.0, 1.14, 3.6])
    forward = np.array([0.0, 0.98, 0.0]) - eye
    forward /= np.linalg.norm(forward)
    right = np.cross(forward, [0, 1, 0])
    right /= np.linalg.norm(right)
    up = np.cross(right, forward)
    p = world - eye
    depth = p @ forward
    focal = width * 42 / 36
    screen = (
        np.stack(
            (width / 2 + focal * (p @ right) / depth, height / 2 - focal * (p @ up) / depth), axis=1
        )
        - 0.5
    )
    zbuffer = np.full((height, width), np.inf)
    rgb = np.zeros((height, width, 3))
    error = np.zeros_like(rgb)
    for mesh, source, indices, corners in faces:
        xy = screen[indices]
        lo = np.maximum(0, np.ceil(xy.min(axis=0)).astype(int))
        hi = np.minimum([width - 1, height - 1], np.floor(xy.max(axis=0)).astype(int))
        if (hi < lo).any():
            continue
        y, x = np.mgrid[lo[1] : hi[1] + 1, lo[0] : hi[0] + 1]
        b = weights(np.stack((x, y), axis=-1), xy)
        if b is None:
            continue
        reciprocal = b / depth[indices]
        z = 1 / reciprocal.sum(axis=-1)
        valid = (b.min(axis=-1) >= 0) & (z > 0) & (z < zbuffer[y, x])
        if not valid.any():
            continue
        x, y = x[valid], y[valid]
        zbuffer[y, x] = z[valid]
        bary = reciprocal[valid] * z[valid, None]
        indirect = sample(page, bary @ uv[indices], UNIT, False)
        rgb[y, x] = indirect * scene["meshes"][mesh]["diffuse"]
        error[y, x] = 0
        if mesh in targets:
            ref_uv, ref = targets[mesh]
            at = bary @ corners @ ref_uv[source]
            rgba = sample(ref, at, UNIT, False)
            ok = rgba[:, 3] >= 0.999
            error[y[ok], x[ok]] = abs(indirect[ok] - rgba[ok, :3])
    # Identical exposure for both products. Error is linear x10, per channel.
    linear = np.maximum(0, rgb) * 2
    srgb = np.where(linear <= 0.0031308, linear * 12.92, 1.055 * linear ** (1 / 2.4) - 0.055)
    for name, image in [("indirect-camera", srgb), ("reference-error", error * 10)]:
        Image.fromarray((image.clip(0, 1) * 255).round().astype("uint8")).save(folder / (name + ".png"))


def evaluate(folder, scene, fixture, room, camera=True, *, meta=None, drawing=None, texture="indirect.rgba16f"):
    if meta is None:
        meta = json.loads((folder / "measurement.json").read_bytes())
    if drawing is None:
        drawing = json.loads((folder / "drawing.json").read_bytes())
    world = np.asarray([v[0] for v in drawing["vertices"]])
    uv = np.asarray([v[1] for v in drawing["vertices"]])
    faces = drawing["faces"]
    w, h = meta["page"]
    raw = np.fromfile(folder / texture, dtype="<f2")
    if raw.nbytes != meta["resident_bytes"]:
        raise ValueError("serialized texture size mismatch")
    page = raw[: w * h * 4].reshape(h, w, 4).astype(float)[:, :, :3]
    (floor,) = [
        i for i, m in enumerate(scene["meshes"]) if np.max(abs(np.array(m["triangles"])[:, :, 1])) < 1e-6
    ]
    floor_tris = np.asarray(scene["meshes"][floor]["triangles"])
    floor_uv = floor_tris[:, :, [0, 2]] * [0.5, -0.5] + 0.5
    ref = read_exr(fixture / (room + "-indirect.exr"), with_alpha=True)
    shape = ref.shape[:2]
    mask = np.ones(shape, dtype=bool)
    at = draw_samples(floor, faces, uv, floor_uv, shape, mask)
    delta = sample(page, at, UNIT, False) - ref[mask, :3]
    meta["floor"] = metrics(delta)
    if (folder / "patches.json").is_file():
        meta["patches"] = patch_measurements(folder, scene, floor, faces, uv, floor_uv, page)
        meta["transport_patches"] = json.loads((folder / "patches.json").read_bytes())
    input_vertices = sum(
        len(np.unique(np.asarray(m["triangles"]).reshape(-1, 3), axis=0)) for m in scene["meshes"]
    )
    input_triangles = sum(len(m["triangles"]) for m in scene["meshes"])
    meta["added_vertices"] = len(world) - input_vertices
    meta["added_indices"] = 3 * (len(faces) - input_triangles)
    meta["added_drawing_bytes"] = meta["drawing_bytes"] - (12 * input_vertices + 12 * input_triangles)
    np.save(folder / "floor-minus-cycles.npy", delta.reshape(*shape, 3))
    targets = {floor: (floor_uv, ref)}
    if room == "lucy-room":
        ref = read_exr(fixture / "lucy-surface-indirect.exr", with_alpha=True)
        reference = json.loads((fixture / "reference.json").read_bytes())
        surface = LucySurface(scene, ref, reference["lucy_surface_uv_sha256"])
        at = draw_samples(surface.mesh, faces, uv, surface.uv, ref.shape[:2], surface.mask)
        delta = sample(page, at, UNIT, False) - surface.reference
        meta["sculpture"] = metrics(delta)
        image = np.full((*surface.mask.shape, 3), np.nan, dtype="<f4")
        image[surface.mask] = delta
        np.save(folder / "sculpture-minus-cycles.npy", image)
        targets[surface.mesh] = (surface.uv, ref)
        if camera:
            camera_images(folder, page, world, uv, faces, scene, targets)
    return meta


def run_baker(command, folder):
    """Read the child's OS high-water mark, including GPU driver host memory."""
    if sys.platform != "win32":
        import os

        process = subprocess.Popen(command, cwd=folder)
        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        if process.returncode:
            raise subprocess.CalledProcessError(process.returncode, command)
        return int(usage.ru_maxrss) * (1 if sys.platform == "darwin" else 1024)

    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("faults", wintypes.DWORD),
            ("peak", ctypes.c_size_t),
            ("working", ctypes.c_size_t),
            ("quota", ctypes.c_size_t * 6),
        ]

    with subprocess.Popen(command, cwd=folder) as process:
        # Keep this OS handle alive after process exit to read its lifetime peak.
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.restype = wintypes.HANDLE
        handle = kernel.OpenProcess(0x0410, False, process.pid)
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            status = process.wait()
            if status:
                raise subprocess.CalledProcessError(status, command)
            counters = Counters()
            counters.cb = ctypes.sizeof(counters)
            psapi = ctypes.WinDLL("psapi", use_last_error=True)
            if not psapi.GetProcessMemoryInfo(
                wintypes.HANDLE(handle), ctypes.byref(counters), counters.cb
            ):
                raise ctypes.WinError(ctypes.get_last_error())
            return counters.peak
        finally:
            kernel.CloseHandle(wintypes.HANDLE(handle))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--budget", type=int, default=699048)
    parser.add_argument("--samples", type=int, default=4096)
    parser.add_argument("--room", choices=["lucy", "box", "plane"], default="lucy")
    parser.add_argument("--validation", action="store_true")
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    room = {"lucy": "lucy-room", "box": "diffuse-room", "plane": "uniform-plane"}[args.room]
    fixture = FIXTURES if args.room != "lucy" else FIXTURES / "lucy"
    subprocess.run(
        [
            sys.executable,
            "-B",
            HERE / "compare_fixture.py",
            root / "fixtures.json",
            "lucy" if args.room == "lucy" else "box",
        ],
        check=True,
    )
    scene = json.loads((root / "fixtures.json").read_bytes())[room]
    features = "vulkan,development-validation" if args.validation else "vulkan"
    output = subprocess.check_output(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "-p",
            "sashiko-lightmap-bake",
            "--example",
            "budget_atlas",
            "--features",
            features,
            "--message-format=json-render-diagnostics",
        ],
        cwd=ROOT,
        text=True,
    )
    (binary,) = [
        a["executable"]
        for a in map(json.loads, output.splitlines())
        if a.get("executable") and a["target"]["name"] == "budget_atlas"
    ]
    reference = json.loads((fixture / "reference.json").read_bytes())
    contents = (fixture / "scenes.json").read_bytes().replace(b"\r\n", b"\n")
    if hashlib.sha256(contents).hexdigest() != reference["scene_sha256"]:
        raise ValueError("Cycles reference scene hash differs")
    result = {"budget": args.budget, "samples": args.samples, "scene": room}
    for mode in ["area", "adaptive"]:
        folder = root / mode
        folder.mkdir()
        job = dict(
            meshes=[{k: m[k] for k in ("triangles", "diffuse", "emission")} for m in scene["meshes"]],
            sky=scene["sky"],
            budget=args.budget,
            samples=args.samples,
        )
        if args.room != "lucy":
            job["patches"] = scene["patches"]
        (folder / "job.json").write_text(json.dumps(job))
        peak_bytes = run_baker([binary] + (["--adaptive"] if mode == "adaptive" else []), folder)
        if "patches" in job:
            subprocess.run([binary, "--patches"], cwd=folder, check=True)
        result[mode] = evaluate(folder, scene, fixture, room)
        result[mode]["process_peak_bytes"] = peak_bytes
        if result[mode]["resident_bytes"] > args.budget:
            raise ValueError("output exceeded budget")
    (root / "report.json").write_text(json.dumps(result, indent=2, allow_nan=False))
    print(json.dumps(result, indent=2), flush=True)
    if room == "lucy-room" and (args.budget, args.samples) == (699048, 4096):
        check_quality(result)
    if args.room != "lucy" and (args.budget, args.samples) == (699048, 4096):
        for mode in ("area", "adaptive"):
            check_patches(result[mode], reference, room)


def check_quality(report):
    if report["area"]["resident_bytes"] != report["adaptive"]["resident_bytes"]:
        raise ValueError("compared textures have different sizes")
    ratios = {
        f: {k: report["adaptive"][f][k] / report["area"][f][k] for k in ("mae", "p95")}
        for f in ("floor", "sculpture")
    }
    if (
        min(r["mae"] for r in ratios.values()) > 0.95
        or max(v for r in ratios.values() for v in r.values()) > 1.05
    ):
        raise ValueError(f"same-budget quality gate failed: {ratios}")


if __name__ == "__main__":
    main()
