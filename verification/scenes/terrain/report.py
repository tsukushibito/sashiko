"""Summarize matched rain profiles. Sum spans per frame before taking p95."""
import argparse
import json
from pathlib import Path

PRESETS = {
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


def measure(root, job):
    name = job["preset"]
    if (job["mode"] != "frame" or job["memory"] or job["vsync"] or job["stall_at"] is not None
            or job["game_args"] != PRESETS[name] or job["frames"] - job["warmup"] != 241):
        raise ValueError(f"{root}: expected one unthrottled 241-frame cycle, no memory counters")
    cpu, raster = [], []
    stages_gpu = {key: [] for key in ("shadow", "scene_depth", "scene_opaque")}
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
            if not {"scene_depth", "scene_opaque"}.issubset(key for key, _ in passes):
                raise ValueError(f"{root}: incomplete GPU trace at {index}")
            raster.append(sum(ns for key, ns in passes
                              if key.startswith("shadow_") or key in ("scene_depth", "scene_opaque")))
            for stage, values in stages_gpu.items():
                values.append(sum(ns for key, ns in passes if key == stage or
                                  (stage == "shadow" and key.startswith("shadow_"))))
    data = read(root / "summary.json")
    if len(cpu) != 241 or data["aligned"] != len(cpu):
        raise ValueError(f"{root}: incomplete profile")
    stages = ("graph_build", "compile", "native.prepare", "native.record",
              "native.submit", "native.retire")
    if any(data["cpu_ms"][key]["n"] != len(cpu) for key in stages):
        raise ValueError(f"{root}: missing CPU spans")
    return dict(terrain_only="--terrain-only" in job["game_args"], fps=data["fps"],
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
