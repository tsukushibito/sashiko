"""Summarize matched rain profiles. Sum spans per frame before taking p95."""
import argparse
import json
from pathlib import Path

PRESETS = {
    "terrain-water": ["--scene", "terrain-water"],
    "terrain-ground": ["--scene", "terrain-rain", "--terrain-only"],
    "terrain-ground-gi": ["--scene", "terrain-rain-gi", "--terrain-only"],
    "terrain-close": ["--scene", "terrain-rain", "--bare-ground", "--camera", "7"],
    "terrain-close-gi": ["--scene", "terrain-rain-gi", "--bare-ground", "--camera", "7"],
    "terrain-rain": ["--scene", "terrain-rain"],
    "terrain-rain-gi": ["--scene", "terrain-rain-gi"],
    "terrain-rain-gi-fixed": ["--scene", "terrain-rain-gi-fixed"],
}


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def p95(intervals):
    return round(sorted(intervals)[(95 * len(intervals) - 1) // 100] / 1e6, 4)


def ground_times(passes):
    """Include the entire VSM sequence, even with a stationary camera.

    The indirect template upload also occurs outside this sequence for
    particles. Only charge the one between receiver depth and table packing.
    """
    labels = [key for key, _ in passes]
    shared = "shared receiver depth"
    coupled = shared in labels
    start = labels.index(shared if coupled else "virtual shadow receivers")
    stop = labels.index("pack virtual shadow table", start) + 1
    # Early foliage writes camera depth before VSM requests. Charge its
    # material pass once even when it runs after the shadow sequence.
    foliage = "meadow surfaces"
    marks = "mark virtual shadow receivers"
    atlas = "update virtual shadow atlas"
    if not {marks, atlas}.issubset(labels[start:stop]):
        raise ValueError("incomplete virtual shadow timing")
    result = {"shadow": sum(ns for key, ns in passes[start:stop] if key not in (shared, foliage)),
              "foliage": sum(ns for key, ns in passes if key == foliage)}
    if coupled and "virtual shadow receivers" in labels:
        raise ValueError("ambiguous receiver depth timing")
    if not coupled and "scene_depth" not in labels:
        raise ValueError("missing pass scene_depth")
    result["scene_depth"] = sum(ns for name, ns in passes if name in (shared, "scene_depth"))
    for key in ("scene_opaque", marks, atlas):
        if key not in labels:
            raise ValueError(f"missing pass {key}")
        result[key] = sum(ns for name, ns in passes if key == name)
    # Sum by frame before taking a percentile. This local sum excludes
    # indirect effects on the other passes, so keep the matched full-frame
    # comparison as a separate measurement.
    result["water_layer"] = sum(ns for name, ns in passes if name.startswith("water "))
    return result


def measure(root, job):
    name = job["preset"]
    if (job["mode"] != "frame" or job["memory"] or job["vsync"] or job["stall_at"] is not None
            or job["game_args"] != PRESETS[name] or job["frames"] - job["warmup"] != 241):
        raise ValueError(f"{root}: expected one unthrottled 241-frame cycle, no memory counters")
    cpu, raster = [], []
    stages_gpu = {}
    with (root / "frames.ndjson").open(encoding="utf-8") as stream:
        next(stream)  # clock anchors
        for index, line in enumerate(stream, 1):
            if index <= job["warmup"]:
                continue
            row = json.loads(line)
            if row["frame"] != index:
                raise ValueError(f"{root}: frame sequence at {index}")
            spans = row["spans"]
            # The dry reset at tick 1 has no terrain_water step.
            if (index - 1) % 241 and "terrain_water" not in spans:
                raise ValueError(f"{root}: missing hydrology at {index}")
            cpu.append(spans.get("terrain_water", {}).get("ns", 0)
                       + spans["terrain_water_maps"]["ns"] + spans["terrain_drops"]["ns"])
            passes = [(key, value["ns"]) for sub in row["submissions"] for key, value in sub["passes"]]
            if any(key == "reset virtual shadow history" for key, _ in passes):
                raise ValueError(f"{root}: unexpected VSM reset at fixed sun and bounds on frame {index}")
            try:
                times = ground_times(passes)
            except ValueError as e:
                raise ValueError(f"{root}: incomplete GPU trace at {index}") from e
            raster.append(times["shadow"] + times["scene_depth"] + times["foliage"] + times["scene_opaque"])
            for key, ns in times.items():
                stages_gpu.setdefault(key, []).append(ns)
    data = read(root / "summary.json")
    if len(cpu) != 241 or data["aligned"] != len(cpu):
        raise ValueError(f"{root}: incomplete profile")
    stages = ("graph_build", "compile", "native.prepare", "native.record",
              "native.submit", "native.retire")
    if any(data["cpu_ms"][key]["n"] != len(cpu) for key in stages):
        raise ValueError(f"{root}: missing CPU spans")
    return dict(terrain_only="--terrain-only" in job["game_args"], shadows="vsm", fps=data["fps"],
                interval_p95_ms=data["interval_ms"]["p95"], over_budget=data["over_budget"],
                gpu_p95_ms=data["gpu_ms"]["p95"], raster_p95_ms=p95(raster),
                passes_p95_ms={key: p95(values) for key, values in stages_gpu.items()},
                cpu_p95_ms={key: data["cpu_ms"][key]["p95"] for key in stages},
                terrain_water_cpu_p95_ms=p95(cpu), update_p95_ms=data["cpu_ms"]["update"]["p95"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+", type=Path)
    args = parser.parse_args()
    results, first = {}, None
    for root in args.runs:
        job = read(root / "manifest.json")
        key = job["preset"]
        if key not in PRESETS or key in results:
            raise ValueError(f"unexpected or duplicate preset {key}")
        context = {k: job[k] for k in ("api", "exe_sha256", "adapters", "assets", "frame_thread", "warmup")}
        if first and context != first:
            raise ValueError(f"{root}: incompatible profiles")
        results[key] = measure(root, job)
        first = context
    print(json.dumps(dict(context=first, results=results), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
