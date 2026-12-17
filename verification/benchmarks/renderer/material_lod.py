"""Check the cooked gallery on a physical GPU and compare co-located linear captures."""

import argparse
import json
from pathlib import Path
import subprocess

import numpy as np

TECHNIQUES = ("forward", "forward-plus", "deferred", "visibility-buffer")
MODES = ("full", "distant", "auto")
VIEWS = {"materials": "full", "transition": "transitioning", "distant": "distant"}
SHAPE = (len(MODES), 1080, 1920, 4)
DECISIONS = {
    "copper": "disabled",
    "paint": "manual",
    "fabric": "automatic",
    "coat": "error_limit",
    "soil": "automatic",
    "leaf": "automatic",
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def decisions(package):
    rows = json.loads((package / "material-report.json").read_bytes())
    require(
        {r["name"]: r["lod"]["decision"] for r in rows if "name" in r} == DECISIONS,
        f"{package}: unexpected gallery decisions",
    )
    for row in rows:
        report = row["lod"]
        use = report["decision"] in ("manual", "automatic")
        require(len(row["programs"]) == 1 + use, "incorrect number of levels")
        require(len({p["coverage"] for p in row["programs"]}) == 1, "coverage changed")
        if use:
            require(
                report["candidate"]["samples"] < report["full"]["samples"],
                f"no sample savings in {row['name']}",
            )
        if report["decision"] in ("automatic", "error_limit"):
            e = report["error"]
            passed = e["observations"] > 0 and 0 <= e["p95"] <= 2 and e["p95"] <= e["max"] <= 8
            require(passed == use, f"unexpected fit decision for {row['name']}")
    return rows


def pixels(path):
    return np.memmap(path, mode="r", dtype="<f2", shape=SHAPE)


def display(linear):
    x = np.maximum(linear[:, :, :3].astype("f4"), 0)
    x /= 1 + x
    return 255 * np.where(x < 0.0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - 0.055)


def difference(a, b):
    delta = np.abs(display(a) - display(b)).max(axis=2)
    return {
        "max": float(delta.max()),
        "p99": float(np.percentile(delta, 99)),
        "pixels_above_two": int(np.count_nonzero(delta > 2)),
    }


def surface_errors(full, distant, view):
    # These splits lie in the gaps between the gallery's rows and between
    # its center and right plinth. The locked left column must not change.
    # Report only actually changed pixels, so the background and identical
    # highlights cannot dilute p95. The manual replacement is reported apart.
    y, left, right = {
        "materials": (480, 680, 1240),
        "transition": (530, 913, 1007),
        "distant": (535, 936, 984),
    }[view]
    require(np.array_equal(full[:, :left], distant[:, :left]), "locked surface changed")
    delta = np.abs(display(full[:, left:]) - display(distant[:, left:])).max(axis=2)
    x = right - left
    result = {}
    for name, region in (
        ("paint", delta[:y, :x]),
        ("fabric", delta[:y, x:]),
        ("soil", delta[y:, :x]),
        ("leaf", delta[y:, x:]),
    ):
        changed = region[region > 0]
        require(changed.size > 0, f"{view}: missing control signal for {name}")
        # A separate regression bound for these two fixed views. Close-up
        # forced Distant is a control, outside the intended operating range.
        if view != "materials":
            require(
                np.percentile(changed, 95) <= 2 and changed.max() <= 8,
                f"{view}: excessive distant error for {name}",
            )
        result[name] = {
            "changed": int(changed.size),
            "p95": float(np.percentile(changed, 95)),
            "max": float(changed.max()),
        }
    return result


def coverage(path, view):
    # Every channel of each automatic pixel must come from one of these two
    # actual draws. Test linear half-floats, including the alpha channel. An
    # image-wide percentile alone could miss a small coverage hole entirely.
    planes = pixels(path)
    require(np.isfinite(planes).all(), f"{path}: nonfinite radiance")
    full, distant, auto = planes
    near = np.all(full == auto, axis=2)
    far = np.all(distant == auto, axis=2)
    require(
        (near | far).all(), f"{path}: {np.count_nonzero(~(near | far))} uncovered or mixed pixels"
    )
    counts = {
        "only_full": int(np.count_nonzero(~far)),
        "only_distant": int(np.count_nonzero(~near)),
    }
    require(counts["only_full"] + counts["only_distant"] > 0, f"{path}: no visible control change")
    if view == "transition":
        require(min(counts.values()) > 0, f"{path}: transition did not show both levels")
    else:
        require((near if view == "materials" else far).all(), f"{path}: wrong level")
    return dict(
        **counts,
        auto_vs_full=difference(auto, full),
        surface_errors=surface_errors(full, distant, view),
    )


def measurements(run, view, samples, technique):
    require(run["linear_planes"] == 3 and len(run["samples"]) == samples, "incorrect sample count")
    require(
        run["memory"] and run["memory"]["allocation_free"],
        "expected --features memory-profiling and zero churn",
    )
    require(run["device"]["raster_pipelines"] > 0, "missing prepared PSOs")
    gpu = run["graph_gpu_us"]
    require(len(gpu) == samples and min(gpu) > 0, "GPU timing unavailable")
    result = {}
    for i, mode in enumerate(MODES):
        states = run["samples"][i::3]
        level = VIEWS[view] if mode == "auto" else mode
        for row in states:
            require(
                row["mode"] == mode
                and row[level] == 4
                and sum(row[key] for key in ("full", "distant", "transitioning")) == 4,
                f"{view}: unexpected material LODs in {row}",
            )
        draws = {row["draws"] for row in states}
        require(len(draws) == 1, f"{view}: unstable draw count")
        result[mode] = {
            "draws": draws.pop(),
            "gpu_us": [float(v) for v in np.percentile(gpu[i::3], [50, 95, 99])],
            "cpu_prepare_us_p95": float(np.percentile([s["cpu_prepare_us"] for s in states], 95)),
        }
    # Every frame changes materials. A missed coverage alias forces a new
    # shadow pass, even though neither geometry nor coverage has changed.
    base = result["full"]["draws"]
    expected_draws = {"forward": 19, "forward-plus": 19, "deferred": 11, "visibility-buffer": 10}
    require(base == expected_draws[technique], f"{technique}: unexpected steady-state draws {base}")
    extra = 8 if technique in ("forward", "forward-plus") else 4
    require(result["distant"]["draws"] == base, "shadows redrawn on material change")
    expected = base + (extra if view == "transition" else 0)
    require(result["auto"]["draws"] == expected, f"{view}: unexpected transition work")
    return result


def run(args):
    output = args.output
    output.mkdir(parents=True)
    rows = None
    results = {}
    controls = {}
    cross = {}
    for api, package in (("d3d12", args.d3d12), ("vulkan", args.vulkan)):
        if not package:
            continue
        plan = decisions(package)
        require(rows is None or rows == plan, "different cook decisions across APIs")
        rows = plan
        for view in args.views:
            for technique in args.techniques:
                name = f"{api}-{view}-{technique}"
                raw = output / f"{name}.rgba16f"
                print(name, flush=True)
                data = subprocess.check_output(
                    [
                        args.viewer,
                        "--api",
                        api,
                        package,
                        view,
                        "--meter",
                        "1920",
                        "1080",
                        raw,
                        technique,
                        str(args.samples),
                        "--lod-cycle",
                    ]
                )
                (output / f"{name}.json").write_bytes(data)
                reading = json.loads(data)
                results[name] = {
                    "device": reading["device"],
                    "memory": reading["memory"],
                    "modes": measurements(reading, view, args.samples, technique),
                    "coverage": coverage(raw, view),
                }
                # Cross-API and cross-technique errors are observations. They
                # are distinct from the controlled fit used to cook one surface.
                for key in ((api, view), (view, technique)):
                    reference = controls.setdefault(key, raw)
                    if reference != raw:
                        cross[f"{name} vs {reference.stem}"] = difference(
                            pixels(raw)[2], pixels(reference)[2]
                        )
    summary = {"samples": args.samples, "runs": results, "differences": cross}
    (output / "summary.json").write_text(
        json.dumps(summary, indent=2, allow_nan=False) + "\n", encoding="utf-8"
    )
    print(f"{len(results)} material LOD checks passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--viewer", required=True, type=Path)
    parser.add_argument("--vulkan", type=Path)
    parser.add_argument("--d3d12", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--samples", type=int, default=90)
    parser.add_argument("--views", nargs="+", choices=VIEWS, default=tuple(VIEWS))
    parser.add_argument("--techniques", nargs="+", choices=TECHNIQUES, default=TECHNIQUES)
    args = parser.parse_args()
    if not (args.vulkan or args.d3d12) or args.samples <= 0 or args.samples % 3:
        parser.error("provide at least one package and a positive multiple of three samples")
    run(args)
