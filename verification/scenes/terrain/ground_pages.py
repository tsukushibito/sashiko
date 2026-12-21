"""Pool matched Terrain Lab NDJSON captures, including offscreen VT work."""
import argparse
import json
from collections import Counter
from pathlib import Path
from statistics import mean, median


def samples(path, warmup):
    with path.open(encoding="utf-8") as stream:
        next(stream)  # Clock anchors.
        for index, line in enumerate(stream, 1):
            row = json.loads(line)
            if row["frame"] != index:
                raise ValueError(f"{path}: missing frame {index}")
            if index <= warmup:
                continue
            draws = row["submissions"]
            if len(draws) != 1 or draws[0]["outcome"] != "presented":
                raise ValueError(f"{path}: expected one presented graph at {index}")
            draw = draws[0]
            opaque = sum(t["ns"] for label, t in draw["passes"] if label == "scene_opaque")
            counters = {k.removeprefix("ground_vt."): v for k, v in row["counters"].items()
                        if k.startswith("ground_vt.")}
            # A missing timestamp for a submitted batch cannot be counted as zero.
            submitted = counters.get("submissions", 0)
            if (not opaque or submitted != int("gpu_ns" in counters)
                    or (not submitted and counters.get("transfer_bytes", 0))):
                raise ValueError(f"{path}: incomplete GPU timing at {index}")
            batch = counters.pop("gpu_ns", 0)
            graph = draw["gpu"]["ns"]
            display = draw["present"]["gpu"]["ns"]
            times = dict(scene_opaque=opaque, graph=graph, ground_vt=batch, present=display,
                         combined_gpu=graph + batch + display, interval=row["end"] - row["start"])
            for stage in ("graph_build", "compile", "ground_vt"):
                times[f"{stage}_cpu"] = row["spans"].get(stage, {}).get("ns", 0)
            for stage, ns in draw["cpu_ns"].items():
                times[f"draw_{stage}_cpu"] = ns
            yield times, counters


def summarize(paths, warmup):
    intervals, totals = {}, Counter()
    count = None
    for path in paths:
        n = 0
        for times, counters in samples(path, warmup):
            n += 1
            totals.update(counters)
            for name, ns in times.items():
                intervals.setdefault(name, []).append(ns / 1e6)
        if not n or count not in (None, n):
            raise ValueError(f"{path}: empty or mismatched frame count")
        count = n

    def report(values):
        p95 = sorted(values)[(95 * len(values) - 1) // 100]
        # Keep the half-nanosecond in even-sized samples until the final comparison.
        return dict(median=round(median(values), 7), p95=round(p95, 6), mean=round(mean(values), 7))

    return dict(frames=count * len(paths), counters=dict(totals),
                ms={key: report(values) for key, values in intervals.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", nargs="+", type=Path, help="same API, mode and camera route")
    parser.add_argument("--warmup", type=int, default=60, help="frames to discard per capture")
    args = parser.parse_args()
    if args.warmup < 0:
        parser.error("warmup must be non-negative")
    print(json.dumps(summarize(args.captures, args.warmup), indent=2))
