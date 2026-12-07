"""Seed-paired, 180-frame static ADGI screen. Run build.py first."""

import argparse
import csv
import hashlib
from functools import cache
import json
import os
from pathlib import Path
import subprocess
import time
import zipfile

os.environ["OPENCV_IO_ENABLE_OPENEXR"] = "1"
import cv2
import numpy as np
from PIL import Image
from build import EVIDENCE, OUT, ROOT

VIEWS = ("gallery", "renderer")
Y = np.array([0.2126, 0.7152, 0.0722])
KINDS = ("classify", "pilot", "static", "dynamic", "reverse", "shadow", "placement")
SHAPE = (444, 576)
DEFAULT_FIXTURE = ROOT / "task-runs/sashiko-xc2n/sponza"


def write_json(path, data):
    temp = path.with_suffix(".tmp")
    temp.write_text(
        json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8"
    )
    temp.replace(path)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


@cache
def fixture_digest(fixture):
    files = [
        fixture / "tri.bin",
        fixture / "world.bin",
        fixture / "scene/scene.json",
        *sorted((fixture / "scene/objects").rglob("*")),
    ]
    key = hashlib.sha256()
    for path in files:
        if path.is_file():
            key.update(path.relative_to(fixture).as_posix().encode())
            key.update(bytes.fromhex(digest(path)))
    return key.hexdigest()


def inputs(view):
    with zipfile.ZipFile(EVIDENCE / "sponza-settled-evidence.zip") as z:
        frames = [
            cv2.imdecode(np.frombuffer(z.read(f"cycles-{view}-{i}.exr"), "u1"), -1)[
                :, :, 2::-1
            ]
            for i in (1, 2)
        ]
    ref = np.mean(frames, axis=0, dtype=np.float64)
    with zipfile.ZipFile(EVIDENCE / "ddgi-adaptive-sampling-evidence.zip") as z:
        ceiling = (
            np.frombuffer(z.read("capture/src/masks.bin"), "u1").reshape(SHAPE) & 64
        ) != 0
    y, x = np.indices(SHAPE)
    r, g, b = ref.transpose(2, 0, 1)
    blue = (x >= 350) & (y >= 180) & (b > 1.2 * r) & (b > 1.2 * g) & (b > 1e-5)
    pillar = (x >= 478) & (x < 510) & (y >= 75) & (y < 155)
    masks = (
        ceiling.astype("uint32")
        | (blue.astype("uint32") << 1)
        | (pillar.astype("uint32") << 2)
    )
    masks.tofile(OUT / f"masks-{view}.bin")
    return ref, masks


def capture(fixture, view, seed, samples, mode, label):
    dest = OUT / f"{view}-{seed}-{label}"
    dest.mkdir(exist_ok=True)
    checkpoint = OUT / f"{view}-{seed}-checkpoint"
    checkpoint.mkdir(exist_ok=True)
    exe = OUT / ("timing.exe" if mode == "timing" else "capture.exe")
    stamp = dest / "complete.json"
    sign = dict(
        binary=digest(exe),
        view=view,
        seed=seed,
        samples=samples,
        mode=mode,
        fixture=fixture_digest(fixture),
        mask=digest(OUT / f"masks-{view}.bin"),
    )
    if mode != "continuous":
        sign["checkpoint"] = {
            name: digest(checkpoint / name)
            for name in ("previous.hdr", "state-3", "state-4", "state-5", "state-7")
        }
        sign["parent"] = digest(OUT / f"{view}-{seed}-continuous" / "complete.json")
    if stamp.exists() and json.loads(stamp.read_bytes())["signature"] == sign:
        return dest
    stamp.unlink(missing_ok=True)
    print(dest.name, flush=True)
    start = time.perf_counter()
    with (dest / "run.log").open("w") as log:
        result = subprocess.run(
            [
                exe,
                fixture,
                view,
                str(seed),
                str(samples),
                mode,
                dest,
                checkpoint,
                OUT / f"masks-{view}.bin",
            ],
            cwd=ROOT,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
    if result.returncode:
        raise RuntimeError((dest / "run.log").read_text(errors="replace")[-2000:])
    if mode != "timing":
        assert (dest / "rows.bin").stat().st_size == 180 * 16 * 4
        assert (dest / "pixels.bin").stat().st_size == np.prod(SHAPE) * 16
    write_json(stamp, dict(signature=sign, wall_seconds=time.perf_counter() - start))
    return dest


def display(rgb):
    v = np.clip(rgb * 32 / (1 + 32 * np.maximum(rgb @ Y, 0)[..., None]), 0, 1)
    return np.floor(
        255 * np.where(v <= 0.0031308, 12.92 * v, 1.055 * v ** (1 / 2.4) - 0.055) + 0.5
    ).astype("uint8")


def read_run(dest, view, ref, mask):
    raw = np.fromfile(dest / "rows.bin", "<u4").reshape(180, 16)
    floats = raw[:, :9].view("<f4").astype(float)
    rays = raw[:, 9:]
    assert (
        np.isfinite(floats).all() and (rays[:, 0] > 0).all() and (rays[:, 2] > 0).all()
    )
    rgb = np.fromfile(dest / "pixels.bin", "<f4").reshape(*SHAPE, 4)[:, :, :3] / 60
    assert np.isfinite(rgb).all()
    ceiling = (mask & 1) != 0
    data = {"screen_mad": floats[:, 0] / mask.size}
    if view == "gallery":
        data.update(
            ceiling_mad=floats[:, 1] / ceiling.sum(),
            ceiling_ratio=floats[:, 2] / (ref[ceiling] @ Y).sum(),
        )
    else:
        for name, start in (("fabric_blue", 3), ("pillar_blue", 6)):
            colors = floats[:, start : start + 3]
            data[name] = colors[:, 2] / colors.sum(1)
    rgb_error = np.abs(rgb - ref).mean() / ref.mean()
    blocks = [
        {k: float(np.mean(v[i : i + 60])) for k, v in data.items()}
        for i in (0, 60, 120)
    ]
    blocks[-1]["rgb_error"] = float(rgb_error)
    timing = np.genfromtxt(dest / "elapsed.csv", delimiter=",", names=True)
    with (dest / "series.csv").open("w", newline="") as stream:
        w = csv.writer(stream)
        w.writerow(["frame", *data, *KINDS])
        for i in range(180):
            w.writerow([181 + i, *[v[i] for v in data.values()], *rays[i]])
    Image.fromarray(display(rgb)).save(dest / "mean.png")
    return dict(
        blocks=blocks,
        rays={k: float(v) for k, v in zip(KINDS, rays.mean(0))},
        total=float(rays.sum(1).mean()),
        event_seconds=float(timing["event_seconds"]),
        warm_seconds=float(timing["warm_seconds"]),
        wall_seconds=json.loads((dest / "complete.json").read_bytes())["wall_seconds"],
    )


def audit(dest, checkpoint, masks):
    """Compare batch reductions to CPU reductions of the same two frames."""
    raw = np.fromfile(dest / "rows.bin", "<u4").reshape(180, 16)
    previous = (
        display(
            np.fromfile(checkpoint / "previous.hdr", "<f2")
            .reshape(*SHAPE, 4)[:, :, :3]
            .astype(float)
        )
        @ Y
    )
    errors = []
    for i in range(2):
        rgb = (
            np.fromfile(dest / f"audit-{180+i}.hdr", "<f2")
            .reshape(*SHAPE, 4)[:, :, :3]
            .astype(float)
        )
        current = display(rgb) @ Y
        delta = np.abs(current - previous)
        ceil = (masks & 1) != 0
        totals = [
            delta.sum(),
            delta[ceil].sum(),
            (rgb[ceil] @ Y).sum(),
            *rgb[(masks & 2) != 0].sum(axis=0),
            *rgb[(masks & 4) != 0].sum(axis=0),
        ]
        actual = raw[i, :9].view("<f4")
        # Floating-point display encoding can differ at rounding boundaries.
        diff = np.abs(actual - totals)
        assert diff[0] / masks.size < 0.002 and diff[1] / ceil.sum() < 0.002
        np.testing.assert_allclose(actual[2:], totals[2:], rtol=3e-5, atol=1e-7)
        cpu = np.fromfile(dest / f"audit-{180+i}.rays", "<u4").reshape(11968, 8).sum(0)
        np.testing.assert_array_equal(cpu[:7], raw[i, 9:])
        errors.append(
            dict(
                scene_mad=float(diff[0] / masks.size),
                ceiling_mad=float(diff[1] / ceil.sum()),
            )
        )
        previous = current
    return errors


def old_spread(view, ref, masks):
    ceiling = (masks & 1) != 0
    data = []
    for seed in (73, 91, 113, 74, 92, 114):
        file = OUT.parent / f"A-w2048-{view}-{seed}-r0" / "series.csv"
        if not file.is_file():
            with zipfile.ZipFile(EVIDENCE / "static180-evidence.zip") as archive:
                return json.loads(archive.read("frozen.json"))["historical"][view]
        rows = np.loadtxt(file, delimiter=",", skiprows=1).reshape(4096, 7, 6)[180:360]
        values = {"screen_mad": rows[:, 0, 4]}
        if view == "gallery":
            values.update(
                ceiling_ratio=rows[:, 6, 2] / (ref[ceiling] @ Y).mean(),
                ceiling_mad=rows[:, 6, 4],
            )
        data.append(
            [{k: v[i : i + 60].mean() for k, v in values.items()} for i in (0, 60, 120)]
        )
    return [
        {
            k: abs(
                np.mean([r[i][k] for r in data[:3]])
                - np.mean([r[i][k] for r in data[3:]])
            )
            for k in data[0][i]
        }
        for i in range(3)
    ]


def assess(baseline, candidate, widths):
    fails = []
    for i, (a, b) in enumerate(zip(baseline["blocks"], candidate["blocks"])):
        for k in a:
            difference = b[k] - a[k]
            if k.endswith(("_ratio", "_blue")):
                difference = abs(difference)
            if difference > widths[i][k]:
                fails.append(
                    dict(block=i + 1, metric=k, delta=difference, width=widths[i][k])
                )
    return dict(
        passed=not fails and candidate["total"] < baseline["total"], failures=fails
    )


def restore_check(view):
    rows = [
        np.genfromtxt(
            OUT / f"{view}-73-{name}" / "series.csv", delimiter=",", names=True
        )
        for name in ("continuous", "A", "repeat")
    ]
    spreads = {
        k: float(np.ptp([r[k][0] for r in rows]))
        for k in rows[0].dtype.names
        if k != "frame"
    }
    # Lighting/shadow queries are issued from the same initial probe state.
    # Parallel radiance accumulation can change the resulting image slightly.
    for k, d in spreads.items():
        limit = 0 if k in KINDS else 0.002 if k.endswith("_mad") else 0.001
        if d > limit:
            raise ValueError(f"{view}: frame 181 restore mismatch: {k}, {d} > {limit}")
    return spreads


def bench(fixture):
    inputs_by_view = {v: inputs(v) for v in VIEWS}
    report = {
        "seed": 73,
        "runs": {},
        "audit": {},
        "restore": {},
        "historical": {},
        "widths": {},
        "judgments": {},
        "timings": {},
    }

    def run(v, s, n, mode, label):
        dest = capture(fixture, v, s, n, mode, label)
        entry = read_run(dest, v, *inputs_by_view[v])
        report["runs"][dest.name] = entry
        return entry

    for v in VIEWS:
        ref, mask = inputs_by_view[v]
        direct = run(v, 73, 16, "continuous", "continuous")
        a = run(v, 73, 16, "restore", "A")
        repeat = run(v, 73, 16, "audit", "repeat")
        report["audit"][v] = audit(
            OUT / f"{v}-73-repeat", OUT / f"{v}-73-checkpoint", mask
        )
        # Initial GPU history and the deterministic classification count must agree.
        for control in (a, repeat):
            assert direct["rays"]["classify"] == control["rays"]["classify"]
        historical = old_spread(v, ref, mask)
        report["historical"][v] = historical
        report["restore"][v] = restore_check(v)
        report["widths"][v] = [
            {k: max(abs(x[k] - y[k]), h.get(k, 0.0)) for k in x}
            for x, y, h in zip(a["blocks"], repeat["blocks"], historical)
        ]
    write_json(
        OUT / "frozen.json",
        {k: report[k] for k in ("audit", "restore", "historical", "widths", "runs")},
    )
    for n in (8, 12):
        failed = []
        for v in VIEWS:
            a = report["runs"][f"{v}-73-A"]
            b = run(v, 73, n, "restore", f"B{n}")
            decision = assess(a, b, report["widths"][v])
            report["judgments"][f"{v}-73-B{n}"] = decision
            if not decision["passed"]:
                failed.append(v)
            write_json(OUT / "summary.json", report)
        if not failed:
            for s in (91, 113):
                for v in VIEWS:
                    run(v, s, 16, "continuous", "continuous")
                    a = run(v, s, 16, "restore", "A")
                    b = run(v, s, n, "restore", f"B{n}")
                    verdict = assess(a, b, report["widths"][v])
                    report["judgments"][f"{v}-{s}-B{n}"] = verdict
                    if not verdict["passed"]:
                        failed.append(v)
            if not failed:
                for v in VIEWS:
                    for i, size in enumerate((16, n, n, 16)):
                        dest = capture(fixture, v, 73, size, "timing", f"T{i}-{size}")
                        t = np.loadtxt(dest / "gpu-ms.csv", delimiter=",")
                        assert np.array_equal(t[:, 0], np.arange(181, 361))
                        report["timings"][dest.name] = np.percentile(
                            t[:, 1], [50, 95]
                        ).tolist()
                break
        if n == 8 and len(set(failed)) == 1:
            # Try the failed view first. Only confirm the other view if 12 rescues it.
            v = failed[0]
            b = run(v, 73, 12, "restore", "B12")
            result = assess(report["runs"][f"{v}-73-A"], b, report["widths"][v])
            report["judgments"][f"{v}-73-B12"] = result
            if not result["passed"]:
                break
    write_json(OUT / "summary.json", report)
    print("Finished", OUT / "summary.json", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=DEFAULT_FIXTURE)
    bench(parser.parse_args().fixture.resolve())
