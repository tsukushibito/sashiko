"""Compare O3DE's raw quarter-resolution probe irradiance with the matched receivers."""

import argparse
import json
from pathlib import Path
import struct

import numpy as np
from PIL import Image, ImageDraw

from sponza_report import display, errors, pair

UPDATE = {
    "DiffuseProbeGridPreparePass",
    "DiffuseProbeGridRayTracingPass",
    "DiffuseProbeGridBlendIrradiancePass",
    "DiffuseProbeGridBlendDistancePass",
    "DiffuseProbeGridBorderUpdatePass",
    "DiffuseProbeGridRelocationPass",
    "DiffuseProbeGridClassificationPass",
}


def dds(path, fmt, h, w, channels):
    b = path.read_bytes()
    if (
        b[:4],
        struct.unpack_from("<II", b, 12),
        b[84:88],
        struct.unpack_from("<I", b, 128)[0],
    ) != (b"DDS ", (h, w), b"DX10", fmt):
        raise ValueError(f"Unexpected native attachment: {path}")
    return (
        np.frombuffer(b[148:], "<f2" if fmt == 10 else "<f4")
        .reshape(h, w, channels)
        .astype(float)
    )


def probe(p, frame):
    values = dds(p / f"gi-{frame}.dds", 10, 111, 144, 4)
    if not np.isfinite(values).all():
        raise ValueError("Nonfinite native irradiance")
    # DiffuseComposite multiplies the probe irradiance term by albedo / pi and coverage.
    return values[:, :, :3] * values[:, :, 3:4] / np.pi


def clock_samples(p, low, high):
    gpu = []
    cpu = []
    for f in p.glob("time-*.json"):
        frame = int(f.stem.split("-")[1])
        if low <= frame < high:
            entries = json.loads(f.read_bytes())["ClassData"]["timestampEntries"]
            main = next(
                i for i, r in enumerate(entries) if r["passName"] == "MainPipeline_0"
            )
            duration = (
                sum(
                    r["timestampResultInNanoseconds"]
                    for r in entries[main:]
                    if r["passName"] in UPDATE
                )
                * 1e-6
            )
            if duration > 0:
                gpu.append(duration)
    for f in p.glob("cpu-*.json"):
        if low <= int(f.stem.split("-")[1]) < high:
            cpu.append(json.loads(f.read_bytes())["ClassData"]["frameTime"])
    if min(len(gpu), len(cpu)) < 3:
        raise ValueError("Insufficient native timing samples")
    return dict(
        update_gpu_ms=pair(gpu),
        editor_cpu_frame_ms=pair(cpu),
        gpu_samples=len(gpu),
        cpu_samples=len(cpu),
    )


def summarize(root, out, full, batched):
    out.mkdir(exist_ok=True, parents=True)
    fv = root / "fixture"
    spec = json.loads((fv / "fixture.json").read_text())
    h, w = spec["height"], spec["width"]
    points = (
        np.fromfile(fv / "receivers.bin", "<f4")
        .reshape(-1, 2, 4)[: 5 * h * w]
        .reshape(5, h, w, 2, 4)
    )
    valid = points[:, :, :, 1, :3].any(-1)
    runs = {
        "O3DE 288 rays / all": full,
        "O3DE 144 rays / 7 frames": batched,
    }
    rows = [
        ("Gallery", 119, 0, 1),
        ("Arrival", 179, 4, 1),
        ("Courtyard, settled", 299, 4, 1),
        ("Light off +240", 539, 4, 0),
        ("Light off +1200", 1499, 4, 0),
    ]
    result = {}
    im = Image.new("RGB", (5 * w * 2, len(rows) * (2 * h + 18) + 20), (20, 20, 20))
    pen = ImageDraw.Draw(im)
    for i, label in enumerate(["Cycles", "Sashiko / full", "Sashiko / budget", *runs]):
        pen.text((i * w * 2 + 5, 4), label, fill="white")
    for i, (label, frame, v, on) in enumerate(rows):
        y = 20 + i * (2 * h + 18)
        pen.text((5, y), f"{label}    frame {frame}", fill="white")
        ref = np.load(fv / f"reference-{v}-{on}.npy")
        array = [ref]
        for mode in ("full", "budget"):
            data = np.fromfile(root / mode / f"frame-{frame}.bin", "<f4").reshape(
                h, w, 2, 4
            )
            array.append(data[:, :, 0, :3])
        for title, p in runs.items():
            item = result.setdefault(title, {"views": {}, "camera": {}})
            rgb = probe(p, frame)
            array.append(rgb)
            item["views"][label] = errors(rgb, ref, valid[v])
            if frame in (119, 299):
                cp = spec["views"][v // 4]
                pos = np.array(cp["position"])
                d = np.array(cp["target"]) - pos
                expected = (points[v, :, :, 0, :3] - pos) @ (d / np.linalg.norm(d))
                # Mean the four central native pixel samples around the reference ray.
                depth = (
                    dds(p / f"depth-{frame}.dds", 41, 4 * h, 4 * w, 1)
                    .reshape(h, 4, w, 4)[:, 1:3, :, 1:3]
                    .mean((1, 3))
                )
                rel = abs(depth[valid[v]] - expected[valid[v]]) / expected[valid[v]]
                item["camera"][label] = {
                    "relative_depth_error_p50_p95": pair(rel),
                    "within_2_percent": float((rel < 0.02).mean()),
                }
                if np.median(rel) > 0.01:
                    raise ValueError(f"Camera misregistration: {label}")
        for j, rgb in enumerate(array):
            im.paste(
                display(np.where(valid[v, :, :, None], rgb * spec["albedo"], 0)).resize(
                    (2 * w, 2 * h), Image.Resampling.NEAREST
                ),
                (j * 2 * w, y + 16),
            )
    im.save(out / "sponza-ddgi-engines.png")
    mask = valid[4].ravel()[::17]
    lum = np.array([0.2126, 0.7152, 0.0722])
    for title, p in runs.items():
        item = result[title]

        def mean(frame):
            return float(probe(p, frame).reshape(-1, 3)[::17][mask].mean(axis=0) @ lum)

        frames = sorted(int(q.stem.split("-")[1]) for q in p.glob("gi-*.dds"))
        curves = {frame: mean(frame) for frame in frames if 273 <= frame <= 1499}
        before = np.mean([v for f, v in curves.items() if 273 <= f < 300])
        after = curves[1499]
        times = [f for f in curves if f >= 300]
        hits = [abs(curves[f] - after) <= abs(before - after) * 0.1 for f in times]
        reached = next((i for i in range(len(times) - 2) if all(hits[i : i + 3])), None)
        interval = (
            None
            if reached is None
            else [(times[reached - 1] - 299 if reached else 0), times[reached] - 299]
        )
        item.update(
            moving=clock_samples(p, 120, 180),
            stationary=clock_samples(p, 210, 296),
            pre=float(before),
            late=after,
            t90_interval_frames=interval,
            black_control_240=mean(1739),
            black_control_1200=mean(2699) if (p / "gi-2699.dds").exists() else None,
            response=curves,
        )
    (out / "sponza-ddgi-atom.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("runs", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("atom_full", type=Path)
    p.add_argument("atom_batched", type=Path)
    a = p.parse_args()
    summarize(a.runs, a.output, a.atom_full, a.atom_batched)
