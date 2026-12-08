"""Paired fixed/adaptive DDGI blend on global and local light steps."""

import argparse
import json
import os
import shutil
from pathlib import Path

import av
import numpy as np

from run import DEFAULT_FIXTURE, digest, fixture_digest, write_json
from sun_hybrid import BASE, TARGET, Region, compare, measure, reference, score
from sun_hybrid_gpu import PROBES, quotas, renderer


def prepare_stats(before, dest, seed, exe, flags):
    """Warm only the estimator with pre-event observations at the target budget."""
    dest.mkdir(exist_ok=True)
    ref = dict(np.load(before / "reference.npz"))
    end = int(ref["index"])
    debt, cost = 0.0, 1.4
    overhead = 32 * PROBES
    with renderer(seed, before, dest, executable=exe) as frame:
        for phase in range(96):
            q = quotas(
                ref["valid"],
                ref["guide"],
                (TARGET + debt - overhead) / cost,
                False,
                phase,
            )
            counts, _, _ = frame(end - 95 + phase, flags | (4 if phase == 95 else 0), q)
            total = counts[:, :7].sum(axis=0).astype("i8")
            overhead = total[[0, 1, 3, 4, 6]].sum()
            cost = 1 + total[5] / max(1, total[2])
            debt += TARGET - total.sum()
    # Both candidates start from the agreed high-budget irradiance, distance
    # and placement fields. Only the tail carries the pre-event statistics.
    prefix = PROBES * 321 * 16
    with (dest / "state-3").open("r+b") as target, (before / "state-3").open(
        "rb"
    ) as src:
        original = src.read(prefix)
        if len(original) != prefix or target.seek(0, 2) != prefix + PROBES * 48:
            raise ValueError("unexpected history checkpoint layout")
        target.seek(0)
        target.write(original)
    for name in ("state-1", "state-4"):
        shutil.copyfile(before / name, dest / name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("--light", choices=("Sun", "Spot"))
    args = parser.parse_args()
    baseline = args.baseline.resolve()
    manifest = json.loads((baseline / "inputs.json").read_bytes())
    if manifest["fixture"] != fixture_digest(DEFAULT_FIXTURE) or manifest[
        "capture"
    ] != digest(BASE / "capture.exe"):
        raise ValueError("baseline inputs have changed")
    seed = manifest["seed"]
    exe = BASE.with_name("adaptive-history") / "capture.exe"
    out = exe.parent / (baseline.name + "-" + digest(exe)[:12])
    out.mkdir(exist_ok=True)
    region = Region(np.load(baseline / "geometry.npz")["mask"])
    os.environ["STATIC180_VALIDATE"] = "1"
    for light, flag in (("Sun", 0), ("Spot", 512)):
        if args.light and light != args.light:
            continue
        folder = out if flag else baseline
        if flag:
            for dark in (True, False):
                reference(
                    folder,
                    seed,
                    dark,
                    region,
                    executable=exe,
                    flags=flag,
                    initial=baseline / "geometry",
                    window=480,
                )
        for step in ("on", "off"):
            start, goal = ("dark", "lit") if step == "on" else ("lit", "dark")
            a, b = (dict(np.load(folder / p / "reference.npz")) for p in (start, goal))
            delta = b["linear"] - a["linear"]
            span = abs(b["display"] - a["display"])
            mask = region.keep & (span >= 3) & (abs(delta) > 1e-8)
            quiet = region.keep & (span <= 1) & (a["error"] <= 1) & (b["error"] <= 1)
            if (
                not mask.any()
                or min(np.mean(r["error"][mask] <= 1) for r in (a, b)) < 0.95
            ):
                raise ValueError("unstable scored endpoint")
            dest = out / f"{light.lower()}-{step}"
            dest.mkdir(exist_ok=True)
            checkpoint = dest / "initial"
            prepare_stats(
                folder / start, checkpoint, seed, exe, flag | int(step == "on")
            )
            results, paths = {}, []
            for name, gain_flag in (("fixed", 0), ("adaptive", 256)):
                path = measure(
                    folder,
                    seed,
                    step,
                    "uniform",
                    TARGET,
                    region,
                    executable=exe,
                    flags=flag | gain_flag,
                    checkpoint=checkpoint,
                    post_only=True,
                    output=dest / name,
                )
                result = score(path, folder, step, region)
                with np.load(path / "series.npz") as data:
                    progress = (data["linear"][179, mask] - a["linear"][mask]) / delta[
                        mask
                    ]
                    tail = data["shown"][180:, mask] * np.sign(delta[mask])
                    drop = (np.maximum.accumulate(tail, axis=0) - tail).max(axis=0)
                    result.update(
                        progress_3s_median=float(np.median(progress)),
                        reverse_over_two=int((drop > 2).sum()),
                        quiet_blocks=int(quiet.sum()),
                    )
                    if quiet.any():
                        result["quiet_swing_p95"] = float(
                            np.percentile(np.ptp(data["shown"][:, quiet], axis=0), 95)
                        )
                results[name] = result
                paths.append(path)
            with np.load(paths[0] / "series.npz") as fixed, np.load(
                paths[1] / "series.npz"
            ) as adaptive:
                if not all(
                    np.array_equal(fixed[k], adaptive[k]) for k in ("rays", "observed")
                ):
                    raise ValueError("unmatched ray sequences or quotas")
            movie = dest / "comparison.mp4"
            compare(
                folder,
                step,
                TARGET,
                paths,
                labels=("Fixed history", "Adaptive history"),
                light=light,
                movie=movie,
                before_frames=0,
            )
            with av.open(str(movie)) as video:
                times = [float(frame.time) for frame in video.decode(video=0)]
            if len(times) != 240 or not np.allclose(times, np.arange(240) / 60):
                raise ValueError("invalid comparison video timeline")
            write_json(
                dest / "comparison.json",
                dict(
                    results=results,
                    seed=seed,
                    exe=digest(exe),
                    fixture=manifest["fixture"],
                    equal_counts=True,
                    checkpoint=digest(checkpoint / "state-3"),
                    movie=digest(movie),
                ),
            )
            print(dest, flush=True)


if __name__ == "__main__":
    main()
