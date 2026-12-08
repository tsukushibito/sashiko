"""Compare only the brightness clamp using the two endpoints of a completed gallery run."""

import argparse
import json
from pathlib import Path

import numpy as np

from run import DEFAULT_FIXTURE, digest, fixture_digest, write_json
from sun_hybrid import BASE, TARGET, Region, compare, diagnose, measure, score


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "baseline", type=Path, help="completed sun-hybrid gallery directory"
    )
    folder = parser.parse_args().baseline.resolve()
    inputs = json.loads((folder / "inputs.json").read_bytes())
    if inputs["fixture"] != fixture_digest(DEFAULT_FIXTURE):
        raise ValueError("scene changed since the reference run")
    if inputs["capture"] != digest(BASE / "capture.exe") or inputs[
        "receiver"
    ] != digest(BASE / "receiver/capture.exe"):
        raise ValueError("reference binaries differ from the checkpoint producer")
    variant = BASE.with_name("sun-hybrid-unclamped") / "capture.exe"
    dest = variant.parent / (folder.name + "-" + digest(variant)[:12])
    dest.mkdir(exist_ok=True)
    region = Region(np.load(folder / "geometry.npz")["mask"])
    dark, lit = [
        dict(np.load(folder / state / "reference.npz")) for state in ("dark", "lit")
    ]
    delta = lit["linear"] - dark["linear"]
    eligible = (
        region.keep & (abs(lit["display"] - dark["display"]) >= 3) & (abs(delta) > 1e-8)
    )
    if not eligible.any() or any(
        np.mean(ref["error"][eligible] <= 1) < 0.95 for ref in (dark, lit)
    ):
        raise ValueError("use endpoints meeting the scored-block stability gate")

    paths, results = [], {}
    series = {"block_yx": np.argwhere(eligible)}
    for name, exe in (("clamped", BASE / "capture.exe"), ("unclamped", variant)):
        path = measure(
            folder,
            inputs["seed"],
            "on",
            "uniform",
            TARGET,
            region,
            executable=exe,
            output=dest / name,
        )
        result = score(path, folder, "on", region)
        diagnose(path, inputs["seed"], region, int(dark["index"]))
        with np.load(path / "series.npz") as data:
            progress = (data["linear"][:, eligible] - dark["linear"][eligible]) / delta[
                eligible
            ]
            shown = data["shown"][:, eligible]
            tail = shown[180:]
            # A monotonic increase has zero drawdown, even if the full range is large.
            drops = (np.maximum.accumulate(tail, axis=0) - tail).max(axis=0)
            result.update(
                progress3_median=float(np.median(progress[179])),
                drop_p95=float(np.percentile(drops, 95)),
                drop_over_two_blocks=int(np.count_nonzero(drops > 2)),
            )
            for key, values in (
                ("progress", progress),
                ("display", shown),
                ("rays", data["rays"]),
            ):
                series[f"{name}_{key}"] = values
        results[name] = result
        paths.append(path)
    if not np.array_equal(series["clamped_rays"], series["unclamped_rays"]):
        raise ValueError("paired runs have different per-frame ray counts")
    with np.load(paths[0] / "series.npz") as a, np.load(paths[1] / "series.npz") as b:
        if not np.array_equal(a["observed"], b["observed"]):
            raise ValueError("per-probe counts differ between candidates")
    movie = dest / "gallery-on-clamp.mp4"
    compare(
        folder,
        "on",
        TARGET,
        paths,
        labels=("Standard (1/4)", "No brightness clamp"),
        movie=movie,
    )
    files = [
        "geometry.npz",
        "dark/before.mp4",
        "dark/reference.npz",
        "lit/reference.npz",
        "dark/state-1",
        "dark/state-3",
        "dark/state-4",
    ]
    write_json(
        dest / "comparison.json",
        dict(
            seed=inputs["seed"],
            baseline=folder.name,
            source_inputs=inputs,
            input_sha256={f: digest(folder / f) for f in files},
            variant_sha256=digest(variant),
            movie_sha256=digest(movie),
            per_frame_and_probe_counts_identical=True,
            results=results,
        ),
    )
    np.savez_compressed(dest / "block-series.npz", **series)
    print(dest, flush=True)


if __name__ == "__main__":
    main()
