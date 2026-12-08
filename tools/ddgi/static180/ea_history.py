"""Measure the published MSME on the existing matched sun and spot sequences."""

import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path

import numpy as np

from run import DEFAULT_FIXTURE, digest, fixture_digest, write_json
from sun_hybrid import BASE, TARGET, Region, compare, measure, score
from sun_hybrid_gpu import PROBES, quotas, renderer

PREFIX = PROBES * 321 * 16


def read_stats(folder, bins):
    with (folder / "state-3").open("rb") as f:
        f.seek(PREFIX)
        return np.fromfile(f, "<f4").reshape(PROBES, bins, 4, 4)


def check_update(previous, current, index):
    # Independent float64 evaluation on the actual pre-filter GPU observations.
    updated = current[:, :, 3, 3] == index + 1
    if not updated.any():
        raise ValueError("no updated states for the reference comparison")
    old = previous[updated].astype("f8")
    new = current[updated].astype("f8")
    mean, short, var = (old[:, i, :3] for i in range(3))
    y = np.minimum(new[:, 3, :3], 0.1 + short + 8 * np.sqrt(np.maximum(1e-5, var)))
    recent = 0.92 * short + 0.08 * y
    variance = 0.96 * var + 0.04 * (y - short) * (y - recent)
    std = np.sqrt(np.maximum(1e-5, variance))
    weights = [0.299, 0.587, 0.114]
    rel = (abs(mean - recent) / std) @ weights
    inconsistency = 0.92 * old[:, 1, 3] + 0.08 * rel
    k = np.clip(rel * np.maximum(0.02, inconsistency - 0.2), 0, 1)
    gain = np.clip(k * k * (3 - 2 * k), 1 / 256, 1) * old[:, 2, 3]
    reduced = 0.9 * old[:, 2, 3] + 0.1 * np.clip(
        (0.5 * recent / std) @ weights, 1 / 32, 1
    )
    expected = np.column_stack(
        (
            mean + (y - mean) * gain[:, None],
            gain,
            recent,
            inconsistency,
            variance,
            reduced,
        )
    )
    actual = new[:, :3].reshape(-1, 12)
    np.testing.assert_allclose(actual, expected, rtol=5e-5, atol=2e-6)
    return dict(
        updates=int(updated.sum()),
        clipped=int(np.any(y < new[:, 3, :3], axis=1).sum()),
        max_error=float(np.max(abs(actual - expected))),
    )


def initialize(before, dest, bins, exe, seed, flags):
    dest.mkdir(exist_ok=True)
    ref = dict(np.load(before / "reference.npz"))
    for name in ("state-1", "state-4"):
        shutil.copyfile(before / name, dest / name)
    with (before / "state-3").open("rb") as f:
        atlas = f.read(PREFIX)
    values = np.frombuffer(atlas, "<f4").reshape(PROBES, 321, 4)
    interior = np.arange(36)
    means = values[:, (interior // 6 + 1) * 8 + interior % 6 + 1, :3] ** 5
    if bins == 1:
        means = means.mean(axis=1, keepdims=True)
    state = np.zeros((PROBES, bins, 4, 4), "<f4")
    state[:, :, 0, :3] = means
    state[:, :, 1, :3] = means
    with (dest / "state-3").open("wb") as f:
        f.write(atlas)
        state.tofile(f)
    debt, overhead, cost = 0.0, 32 * PROBES, 1.4
    end = int(ref["index"])
    with renderer(seed, dest, dest, executable=exe, validate=True) as frame:
        for phase in range(96):
            index = end - 95 + phase
            q = quotas(
                ref["valid"],
                ref["guide"],
                (TARGET + debt - overhead) / cost,
                False,
                phase,
            )
            counts, _, _ = frame(index, flags | (4 if phase >= 94 else 0), q)
            total = counts[:, :7].sum(axis=0).astype("i8")
            overhead = total[[0, 1, 3, 4, 6]].sum()
            cost = 1 + total[5] / max(1, total[2])
            debt += TARGET - total.sum()
            if phase == 94:
                prior = read_stats(dest, bins)
    state = read_stats(dest, bins)
    check = check_update(prior, state, end)
    # Start both methods with exactly the published common irradiance. Rebase
    # the long mean and retain the pre-event short mean, variance, VBBR and drift.
    state[:, :, 0, :3] = means
    with (dest / "state-3").open("wb") as f:
        f.write(atlas)
        state.tofile(f)
    for name in ("state-1", "state-4"):
        shutil.copyfile(before / name, dest / name)
    return check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sun", type=Path)
    parser.add_argument(
        "paired", type=Path, help="completed simplified sun/spot comparison"
    )
    args = parser.parse_args()
    sun, paired = args.sun.resolve(), args.paired.resolve()
    manifest = json.loads((sun / "inputs.json").read_bytes())
    old_exe = paired.parent / "capture.exe"
    seed = manifest["seed"]
    if fixture_digest(DEFAULT_FIXTURE) != manifest["fixture"]:
        raise ValueError("fixture differs from baseline")
    os.environ["STATIC180_VALIDATE"] = "1"
    region = Region(np.load(sun / "geometry.npz")["mask"])
    for bins, build in ((1, "ea-history"), (36, "ea-direction-history")):
        exe = BASE.with_name(build) / "capture.exe"
        inputs = dict(
            exe=digest(exe),
            analysis=digest(Path(__file__)),
            seed=seed,
            measure=digest(Path(__file__).with_name("sun_hybrid.py")),
            fixture=manifest["fixture"],
        )
        stamp = hashlib.sha256(json.dumps(inputs, sort_keys=True).encode()).hexdigest()[
            :12
        ]
        out = exe.parent / f"gallery-{seed}-{stamp}"
        out.mkdir(exist_ok=True)
        write_json(out / "inputs.json", inputs)
        for light, folder, light_flag in (("Sun", sun, 0), ("Spot", paired, 512)):
            for step in ("off", "steady", "on") if light == "Sun" else ("on", "off"):
                start = "dark" if step == "on" else "lit"
                event = light.lower() + "-" + ("off" if step == "steady" else step)
                original = paired / event
                previous = json.loads((original / "comparison.json").read_bytes())
                if (
                    previous["exe"] != digest(old_exe)
                    or previous["fixture"] != manifest["fixture"]
                ):
                    raise ValueError("unmatched control")
                dest = out / (light.lower() + "-" + step)
                dest.mkdir(exist_ok=True)
                if (dest / "comparison.json").exists():
                    continue
                before = folder / start
                checkpoint = out / (light.lower() + "-" + start)
                if not (checkpoint / "conformance.json").exists():
                    checked = initialize(
                        before,
                        checkpoint,
                        bins,
                        exe,
                        seed,
                        light_flag | int(start == "dark"),
                    )
                    write_json(checkpoint / "conformance.json", checked)
                    print(checkpoint, checked, flush=True)
                steady = step == "steady"
                control = original / "adaptive"
                if steady:
                    control = measure(
                        folder,
                        seed,
                        step,
                        "uniform",
                        TARGET,
                        region,
                        executable=old_exe,
                        flags=256,
                        checkpoint=original / "initial",
                        post_only=True,
                        warmup=360,
                        output=dest / "simplified",
                    )
                path = measure(
                    folder,
                    seed,
                    step,
                    "uniform",
                    TARGET,
                    region,
                    executable=exe,
                    flags=light_flag,
                    checkpoint=checkpoint,
                    post_only=True,
                    warmup=360 if steady else 0,
                    output=dest / "published",
                )
                a, b = (
                    dict(np.load(folder / s / "reference.npz")) for s in ("dark", "lit")
                )
                mask = (
                    region.keep
                    & (abs(b["display"] - a["display"]) >= 3)
                    & (abs(b["linear"] - a["linear"]) > 1e-8)
                )
                quiet = (
                    region.keep
                    & (abs(b["display"] - a["display"]) <= 1)
                    & (a["error"] <= 1)
                    & (b["error"] <= 1)
                )
                result = {} if steady else score(path, folder, step, region)
                with np.load(control / "series.npz") as x, np.load(
                    path / "series.npz"
                ) as y:
                    for key in ("rays", "observed"):
                        np.testing.assert_array_equal(x[key], y[key])
                    for label, data in (("simplified", x), ("published", y)):
                        tail = data["shown"][-60:, mask]
                        rise = (tail - np.minimum.accumulate(tail, axis=0)).max(axis=0)
                        fall = (np.maximum.accumulate(tail, axis=0) - tail).max(axis=0)
                        result[label + "_tail"] = dict(
                            reversals=int((np.minimum(rise, fall) > 2).sum()),
                            swing_p95=float(np.percentile(np.ptp(tail, axis=0), 95)),
                            stable=int((np.ptp(tail, axis=0) <= 2).sum()),
                            quiet_blocks=int(quiet.sum()),
                            quiet_swing_p95=(
                                float(
                                    np.percentile(
                                        np.ptp(data["shown"][:, quiet], axis=0), 95
                                    )
                                )
                                if quiet.any()
                                else None
                            ),
                        )
                movie = dest / "comparison.mp4"
                compare(
                    folder,
                    step,
                    TARGET,
                    [control, path],
                    labels=("Simplified", f"Published MSME ({bins} / probe)"),
                    light=light,
                    movie=movie,
                    before_frames=-360 if steady else 0,
                )
                result.update(
                    movie=digest(movie), equal_counts=True, blocks=int(mask.sum())
                )
                write_json(dest / "comparison.json", result)
                print(dest, result, flush=True)


if __name__ == "__main__":
    main()
